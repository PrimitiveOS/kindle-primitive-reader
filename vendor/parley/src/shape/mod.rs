// Copyright 2021 the Parley Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Text shaping implementation using `harfrust`for shaping
//! and `icu` for text analysis.

mod font_metrics;
mod tab_probe;

use alloc::{vec, vec::Vec};
use parley_engine::shape::{CharCluster, Coverage};
use parley_engine::{
    Analysis, AnalysisDataSources, FontInstance, FontInstanceRef, ShapeOptions, Shaper,
};
use smallvec::SmallVec;

use super::layout::Layout;
use super::resolve::{ResolveContext, ResolvedStyle};
use super::style::{Brush, FontFeature};
use crate::inline_box::LayoutInlineBox;
use crate::util::{nearly_eq, nearly_zero};
use crate::{FontContext, FontData, FontSizeAdjustments, InlineBoxKind, Spacing};
use font_metrics::{FONT_METRIC_EM_SIZE, adjusted_font_x_height, lowercase_x_glyph_height};

use fontique::{self, Query, QueryFamily, QueryFont};
use parlance::{BidiLevel, GenericFamily, Tag};

/// If these font features are passed to the shaper, optional ligatures are not applied.
///
/// Required ligation such as is common in cursive scripts' fonts is still applied.
///
/// Following [CSS Text 3 § 7.2][css-letter-spacing], pass these features if you are going to apply
/// something like `letter-spacing`. Unfortunately, that specification doesn't say which font
/// features specifically should be disabled. Here, we disable the OpenType features for "common",
/// "discretionary" and "historic" ligatures as given by [CSS Fonts 4 § 6.4][css-fonts-ligatures].
///
/// As of writing, this list matches Gecko. Blink additionally disables contextual alternates
/// (`calt`), but that's perhaps not desirable: disabling contextual alternates potentially makes
/// text render wrong.
///
/// [css-letter-spacing]: https://www.w3.org/TR/css-text-3/#letter-spacing-property
/// [css-fonts-ligatures]: https://www.w3.org/TR/css-fonts-4/#font-variant-ligatures-prop
const OPTIONAL_LIGATURES_OFF: [FontFeature; 4] = [
    FontFeature::new(Tag::new(b"liga"), 0),
    FontFeature::new(Tag::new(b"clig"), 0),
    FontFeature::new(Tag::new(b"dlig"), 0),
    FontFeature::new(Tag::new(b"hlig"), 0),
];

const MAX_NUMERIC_TAB_STOPS: usize = 256;

pub(crate) fn shape_text<'a, B: Brush>(
    rcx: &'a ResolveContext,
    fcx: &'a mut FontContext,
    styles: &'a [ResolvedStyle<B>],
    inline_boxes: &[LayoutInlineBox],
    analysis: &Analysis,
    char_style_indices: &[u16],
    scx: &mut Shaper,
    mut text: &str,
    layout: &mut Layout<B>,
    analysis_data_sources: &AnalysisDataSources,
    size_adjustments: FontSizeAdjustments,
) {
    // If we have both empty text and no inline boxes, shape with a fake space
    // to generate metrics that can be used to size a cursor.
    if text.is_empty() && inline_boxes.is_empty() {
        text = " ";
    }

    // Do nothing if there is no text or styles (there should always be a default style)
    if text.is_empty() || styles.is_empty() {
        // Process any remaining inline boxes whose index is greater than the length of the text
        for box_idx in 0..inline_boxes.len() {
            // Push the box to the list of items
            layout.data.push_inline_box(box_idx, BidiLevel::new(0));
        }
        return;
    }

    let mut fq = fcx.collection.query(&mut fcx.source_cache);

    let mut inline_box_iter = inline_boxes.iter().map(|b| &b.inline_box).peekable();

    // Merge font features with letter-spacing ligature suppression.
    //
    // TODO: This allocation is slightly unfortunate (though solvable). It's required currently,
    // because the iterator providing `ShapeOptions` has to provide a borrowed `&'a [FontFeature]`,
    // which cannot be tied to the lifetime of the call to `Iterator::next`. What we'd need is a
    // lending iterator (i.e., we probably just need to let `parley_engine` take some trait
    // providing the items).
    let style_features: &'_ Vec<SmallVec<[FontFeature; 8]>> = &styles
        .iter()
        .map(|style| {
            let style_features = rcx.features(style.font_features).unwrap_or(&[]);
            if !nearly_zero(style.letter_spacing) {
                // Later values override earlier values.
                OPTIONAL_LIGATURES_OFF
                    .into_iter()
                    .chain(style_features.iter().copied())
                    .collect()
            } else {
                style_features.iter().copied().collect()
            }
        })
        .collect();

    // Split when shaping-relevant style properties change and at inline boxes.
    let items = {
        // TODO: we currently walk characters here, but we could instead just walk boundaries of
        // styles and inline boxes.
        let char_count = char_style_indices.len();

        // The first character of the item currently being built.
        let mut item_start_char = 0_usize;

        // Positioned at `item_start_char`, i.e., the first character not yet covered by an item.
        let mut chars = text.char_indices().enumerate().peekable();
        core::iter::from_fn(move || {
            if item_start_char == char_count {
                return None;
            }

            let item_style_index = char_style_indices[item_start_char];
            let item_style = &styles[usize::from(item_style_index)];

            // Items are at least one character long, therefore the item's own first character is
            // never a split point.
            chars.next();

            let char_end = loop {
                let Some(&(char_index, (byte_index, _))) = chars.peek() else {
                    // End of text.
                    break char_count;
                };

                // Split at inlines boxes, so each box falls on a shaping boundary.
                //
                // We loop because there may be multiple boxes at this index.
                let mut split = false;
                while let Some(inline_box) = inline_box_iter.peek() {
                    if inline_box.index < byte_index {
                        // Inline boxes *before* this index are popped (this occurs if the itemizer
                        // split a run and we were not called, such as at a bidi boundary).
                        inline_box_iter.next();
                    } else if inline_box.index == byte_index {
                        inline_box_iter.next();
                        split = true;
                    } else {
                        break;
                    }
                }

                if split {
                    break char_index;
                }

                let style_index = char_style_indices[char_index];
                if style_index != item_style_index {
                    let style = &styles[usize::from(style_index)];
                    split = !nearly_eq(style.font_size, item_style.font_size)
                        || style.locale != item_style.locale
                        || style.font_variations != item_style.font_variations
                        || style.font_features != item_style.font_features
                        || !nearly_eq(style.letter_spacing, item_style.letter_spacing)
                        || !nearly_eq(style.word_spacing, item_style.word_spacing);
                }

                if split {
                    break char_index;
                }

                chars.next();
            };

            item_start_char = char_end;
            Some(parley_engine::itemize::Item {
                char_end: char_end as u32,
                options: ShapeOptions {
                    language: item_style.locale,
                    font_size: item_style.font_size,
                    features: &style_features[item_style_index as usize],
                    variations: rcx.variations(item_style.font_variations).unwrap_or(&[]),
                },
            })
        })
    };

    let font_selector = FontSelector::new(
        &mut fq,
        rcx,
        styles,
        analysis_data_sources,
        size_adjustments,
    );

    scx.shape_text(
        text,
        analysis,
        char_style_indices,
        items,
        font_selector,
        &mut layout.data.shaped_text,
    );

    if text.len() <= 16 * 1024
        && text.contains('\t')
        && text.bytes().filter(|byte| *byte == b'\t').count() <= MAX_NUMERIC_TAB_STOPS
        && inline_boxes.is_empty()
    {
        let shaped = &layout.data.shaped_text;
        if text
            .bytes()
            .all(|byte| matches!(byte, b'\n' | b'\t' | 0x20..=0x7e))
            && let Some(&style_index) = char_style_indices.first()
        {
            let base = &styles[usize::from(style_index)];
            let same_shape_style = char_style_indices.iter().all(|&candidate_index| {
                let candidate = &styles[usize::from(candidate_index)];
                nearly_eq(candidate.font_size, base.font_size)
                    && candidate.font_family == base.font_family
                    && candidate.font_width == base.font_width
                    && candidate.font_style == base.font_style
                    && candidate.font_weight == base.font_weight
                    && candidate.font_variations == base.font_variations
                    && candidate.font_features == base.font_features
                    && candidate.locale == base.locale
                    && nearly_eq(candidate.letter_spacing, base.letter_spacing)
                    && nearly_eq(candidate.word_spacing, base.word_spacing)
                    && style_features[usize::from(candidate_index)]
                        == style_features[usize::from(style_index)]
                    && rcx.variations(candidate.font_variations).unwrap_or(&[])
                        == rcx.variations(base.font_variations).unwrap_or(&[])
            });
            let same_shaped_font = shaped.runs().first().is_some_and(|first| {
                first.font_size.is_finite()
                    && shaped.runs().iter().all(|run| {
                        run.font_index == first.font_index
                            && nearly_eq(run.font_size, first.font_size)
                    })
            });
            if same_shape_style
                && same_shaped_font
                && let Some(run) = shaped.runs().first()
                && let Some(font) = shaped.fonts().get(run.font_index).cloned()
            {
                let options = || ShapeOptions {
                    language: base.locale,
                    font_size: base.font_size,
                    features: &style_features[usize::from(style_index)],
                    variations: rcx.variations(base.font_variations).unwrap_or(&[]),
                };
                layout.data.shaped_zero_advance = tab_probe::standalone_glyph(
                    scx,
                    &font,
                    FontSelector::new(
                        &mut fq,
                        rcx,
                        styles,
                        analysis_data_sources,
                        size_adjustments,
                    ),
                    options(),
                    style_index,
                    '0',
                );
                if !text.contains(' ') {
                    layout.data.shaped_space_advance = tab_probe::standalone_glyph(
                        scx,
                        &font,
                        FontSelector::new(
                            &mut fq,
                            rcx,
                            styles,
                            analysis_data_sources,
                            size_adjustments,
                        ),
                        options(),
                        style_index,
                        ' ',
                    );
                }
            }
        }

        // CSS may select a different numeric tab-size for a tab inside any
        // shaped run. Probe the run's own face so mixed-font and Unicode
        // paragraphs do not have to fall back to one paragraph-wide metric.
        let mut tab_metrics = vec![(None, None); layout.data.shaped_text.runs().len()];
        for (run_index, run) in layout.data.shaped_text.runs().iter().enumerate() {
            let Some(run_text) = text.get(run.range.byte_range.clone()) else {
                continue;
            };
            if !run_text.contains('\t') {
                continue;
            }
            let style_index = char_style_indices[run.range.char_range.start];
            let style = &styles[usize::from(style_index)];
            let Some(font) = layout.data.shaped_text.fonts().get(run.font_index).cloned() else {
                continue;
            };
            let options = || ShapeOptions {
                language: style.locale,
                font_size: style.font_size,
                features: &style_features[usize::from(style_index)],
                variations: rcx.variations(style.font_variations).unwrap_or(&[]),
            };
            let zero = tab_probe::standalone_glyph(
                scx,
                &font,
                FontSelector::new(
                    &mut fq,
                    rcx,
                    styles,
                    analysis_data_sources,
                    size_adjustments,
                ),
                options(),
                style_index,
                '0',
            );
            let space = tab_probe::standalone_glyph(
                scx,
                &font,
                FontSelector::new(
                    &mut fq,
                    rcx,
                    styles,
                    analysis_data_sources,
                    size_adjustments,
                ),
                options(),
                style_index,
                ' ',
            );
            tab_metrics[run_index] = (zero, space);
        }
        layout.data.shaped_tab_metrics = tab_metrics;
    }

    let mut inline_box_iter = inline_boxes
        .iter()
        .map(|b| &b.inline_box)
        .enumerate()
        .peekable();
    for shaped_run_idx in 0..layout.data.shaped_text.runs().len() {
        let shaped_run = &layout.data.shaped_text.runs()[shaped_run_idx];
        let run_text_byte_start = shaped_run.range.byte_range.start;
        let current_bidi_level = shaped_run.bidi_level;
        let run_style_index = char_style_indices[shaped_run.range.char_range.start];
        let run_style = &styles[usize::from(run_style_index)];

        // Push inline boxes positioned before the start of this item.
        //
        // TODO: this lets the inline box take the bidi level of the previous run, but in principle
        // inline boxes should be included in bidi analysis as an object replacement character
        // (U+FFFC). The box should then take the bidi level of that character.
        let prev_bidi_level = if shaped_run_idx > 0 {
            layout.data.shaped_text.runs()[&shaped_run_idx - 1].bidi_level
        } else {
            BidiLevel::new(0)
        };
        while let Some((box_idx, inline_box)) = inline_box_iter.peek() {
            if inline_box.index <= run_text_byte_start {
                // A leading wrapper spacer belongs with the run it opens. Reusing the
                // preceding run's level places logical-start padding on the wrong side
                // when an inline span switches direction (and at the start of an RTL
                // paragraph, where there is no preceding run yet).
                let bidi_level = if inline_box.kind == InlineBoxKind::InFlowStart {
                    current_bidi_level
                } else {
                    prev_bidi_level
                };
                layout.data.push_inline_box(*box_idx, bidi_level);
                inline_box_iter.next();
            } else {
                break;
            }
        }

        layout.data.process_shaped_run(
            shaped_run_idx,
            // TODO: should we get the *item's* style here?
            //
            // Using the run's style for word and letter spacing is probably correct (and in fact,
            // we probably shouldn't itemize on them; we should just ensure we don't ligate if
            // they're non-zero).
            run_style,
            Spacing::new(run_style.word_spacing, run_style.letter_spacing),
            char_style_indices,
        );
    }

    // Process any remaining inline boxes whose index is greater than the length of the text
    //
    // Give the box the same bidi level as the last text run (or else default to 0 if there is no
    // text run).
    let bidi_level = layout
        .data
        .shaped_text
        .runs()
        .last()
        .map(|r| r.bidi_level)
        .unwrap_or(BidiLevel::new(0));
    for (box_idx, _inline_box) in inline_box_iter {
        layout.data.push_inline_box(box_idx, bidi_level);
    }
}

/// The font to use if a font query doesn't return any font candidates at all.
#[derive(Debug)]
enum LastResortFont {
    Unresolved,
    Resolved(FontInstance),
    Unavailable,
}

struct FontSelector<'a, 'b, B: Brush> {
    query: &'b mut Query<'a>,
    fonts_id: Option<usize>,
    rcx: &'a ResolveContext,
    styles: &'a [ResolvedStyle<B>],
    style_index: u16,
    attrs: fontique::Attributes,

    /// Whether [`Self::query`] yields any font, cached.
    query_yields_font: Option<bool>,

    /// The font to use if [`Self::query`] doesn't return any font.
    last_resort_font: LastResortFont,

    analysis_data_sources: &'a AnalysisDataSources,
    size_adjustments: FontSizeAdjustments,
    /// The first face for each style, cached for fallback x-height comparisons.
    primary_metrics: Vec<Option<Option<VisualFontMetrics>>>,
    /// Metrics of each face a cluster selected, keyed by blob id and face index.
    /// `select_font` runs once per character cluster, and reading these metrics
    /// parses several font tables, so each face is read once per paragraph.
    selected_metrics: Vec<(u64, u32, Option<VisualFontMetrics>)>,
}

#[derive(Clone, Copy)]
struct VisualFontMetrics {
    blob_id: u64,
    index: u32,
    x_height: f32,
    monospace: bool,
}

fn visual_font_metrics(blob: &fontique::Blob<u8>, index: u32) -> Option<VisualFontMetrics> {
    use skrifa::{MetadataProvider, instance::Size};

    let face = skrifa::FontRef::from_index(blob.as_ref(), index).ok()?;
    let location = face.axes().location(std::iter::empty::<(&str, f32)>());
    let metrics = skrifa::metrics::Metrics::new(&face, Size::new(FONT_METRIC_EM_SIZE), &location);
    Some(VisualFontMetrics {
        blob_id: blob.id(),
        index,
        x_height: adjusted_font_x_height(
            lowercase_x_glyph_height(&face, &location),
            metrics.x_height,
        ),
        monospace: metrics.is_monospace,
    })
}

impl<'a, 'b, B: Brush> FontSelector<'a, 'b, B> {
    /// Construct a new `FontSelector`.
    ///
    /// If `query` ends up not returning a font for a query, the `last_resort_font` is returned
    /// instead.
    fn new(
        query: &'b mut Query<'a>,
        rcx: &'a ResolveContext,
        styles: &'a [ResolvedStyle<B>],
        analysis_data_sources: &'a AnalysisDataSources,
        size_adjustments: FontSizeAdjustments,
    ) -> Self {
        let attrs = fontique::Attributes::default();
        // The query is shared between selectors: one made for an earlier text
        // can leave its attributes (italic, bold) set. Start from the defaults
        // this selector assumes, or a regular style would find the old face.
        query.set_attributes(attrs);

        Self {
            query,
            fonts_id: None,
            rcx,
            styles,
            style_index: 0,
            attrs,
            query_yields_font: None,
            last_resort_font: LastResortFont::Unresolved,

            analysis_data_sources,
            size_adjustments,
            primary_metrics: vec![None; styles.len()],
            selected_metrics: Vec::new(),
        }
    }

    fn primary_metrics(&mut self, style_index: usize) -> Option<VisualFontMetrics> {
        if self.primary_metrics[style_index].is_none() {
            let primary = self
                .query
                .first_available_font()
                .and_then(|font| visual_font_metrics(&font.blob, font.index));
            self.primary_metrics[style_index] = Some(primary);
        }
        self.primary_metrics[style_index].flatten()
    }

    fn run_scale(
        adjustments: FontSizeAdjustments,
        primary: Option<VisualFontMetrics>,
        selected: &QueryFont,
        cache: &mut Vec<(u64, u32, Option<VisualFontMetrics>)>,
    ) -> f32 {
        let key = (selected.blob.id(), selected.index);
        let selected_metrics = match cache
            .iter()
            .find(|(blob_id, index, _)| (*blob_id, *index) == key)
        {
            Some(&(_, _, metrics)) => metrics,
            None => {
                let metrics = visual_font_metrics(&selected.blob, selected.index);
                cache.push((key.0, key.1, metrics));
                metrics
            }
        };
        let fallback_scale = if adjustments.adjust_fallback_sizes {
            primary
                .filter(|primary| {
                    selected.blob.id() != primary.blob_id || selected.index != primary.index
                })
                .and_then(|primary| {
                    selected_metrics.map(|selected| primary.x_height / selected.x_height)
                })
                .unwrap_or(1.0)
        } else {
            1.0
        };
        let monospace_scale = selected_metrics
            .filter(|metrics| metrics.monospace)
            .map_or(1.0, |_| {
                f32::from(adjustments.monospace_scaling_percent) / 100.0
            });
        let scale = fallback_scale * monospace_scale;
        if scale.is_finite() {
            scale.clamp(0.1, 10.0)
        } else {
            1.0
        }
    }
}

impl<'a, 'b, B: Brush> parley_engine::FontSelector for FontSelector<'a, 'b, B> {
    fn begin_segment(
        &mut self,
        segment: &parley_engine::itemize::Segment,
        options: &ShapeOptions<'_>,
    ) {
        self.query.set_fallbacks(fontique::FallbackKey::new(
            segment.script,
            options.language.as_ref(),
        ));
        self.query_yields_font = None;
    }

    fn select_font(
        &mut self,
        _segment: &parley_engine::itemize::Segment,
        _options: &ShapeOptions<'_>,
        cluster: &mut CharCluster,
    ) -> Option<FontInstanceRef<'_>> {
        let style_index = cluster.style_index();
        let is_emoji = cluster.is_emoji();

        if style_index != self.style_index || is_emoji || self.fonts_id.is_none() {
            self.style_index = style_index;
            let style = &self.styles[style_index as usize];

            let fonts_id = style.font_family.id();
            let fonts = self.rcx.stack(style.font_family).unwrap_or(&[]);
            let fonts = fonts.iter().copied().map(QueryFamily::Id);
            if is_emoji {
                use core::iter::once;
                let emoji_family = QueryFamily::Generic(GenericFamily::Emoji);
                let serif_fallback = QueryFamily::Generic(GenericFamily::Serif);
                self.query
                    .set_families(fonts.chain(once(emoji_family)).chain(once(serif_fallback)));
                self.fonts_id = None;
                self.query_yields_font = None;
            } else if self.fonts_id != Some(fonts_id) {
                self.query.set_families(
                    fonts.chain(core::iter::once(QueryFamily::Generic(GenericFamily::Serif))),
                );
                self.fonts_id = Some(fonts_id);
                self.query_yields_font = None;
            }

            let attrs = fontique::Attributes {
                width: style.font_width,
                weight: style.font_weight,
                style: style.font_style,
            };
            if self.attrs != attrs {
                self.query.set_attributes(attrs);
                self.attrs = attrs;
                self.query_yields_font = None;
            }
        }

        // Fall back to the last-resort font if the query doesn't yield a font (with a charmap) at
        // all. This is checked before the actual query below due to lifetime issues. While this is
        // not *too* expensive, once the new borrow checker (Polonius) is stable, we could remove
        // this check and do the last-resort scan after the failed query:
        // <https://blog.rust-lang.org/2026/08/04/enabling-polonius-alpha-on-nightly/>.
        let query = &mut *self.query;
        let query_yields_font = *self.query_yields_font.get_or_insert_with(|| {
            let mut yields_font = false;
            query.matches_with(|font| {
                if font.charmap().is_some() {
                    yields_font = true;
                    fontique::QueryStatus::Stop
                } else {
                    fontique::QueryStatus::Continue
                }
            });
            yields_font
        });
        if !query_yields_font {
            if matches!(self.last_resort_font, LastResortFont::Unresolved) {
                if let Some(font) = any_font(self.query) {
                    self.last_resort_font = LastResortFont::Resolved(FontInstance {
                        font: FontData {
                            data: font.blob,
                            index: font.index,
                        },
                        synthesis: font.synthesis,
                        font_size_scale: 1.0,
                    });
                } else {
                    self.last_resort_font = LastResortFont::Unavailable;
                }

                self.fonts_id = None;
            }

            return if let LastResortFont::Resolved(ref font) = self.last_resort_font {
                Some(font.as_ref())
            } else {
                None
            };
        }

        let primary = self
            .size_adjustments
            .adjust_fallback_sizes
            .then(|| self.primary_metrics(style_index as usize))
            .flatten();
        let size_adjustments = self.size_adjustments;
        let mut selected_font = None;
        let mut selected_scale = 1.0;
        let mut best_coverage = Coverage::NONE;
        let metrics_cache = &mut self.selected_metrics;

        self.query.matches_with(|font| {
            let Some(charmap) = font.charmap() else {
                return fontique::QueryStatus::Continue;
            };

            let coverage = cluster.calculate_coverage(
                |ch| {
                    charmap
                        .map(ch)
                        .map(|g| {
                            // Any non-zero value indicates the existence of a glyph.
                            g != 0
                        })
                        .unwrap_or_default()
                },
                self.analysis_data_sources,
            );
            if coverage > best_coverage {
                selected_font = Some(font);
                selected_scale = Self::run_scale(size_adjustments, primary, font, metrics_cache);
                best_coverage = coverage;

                if coverage.is_complete() {
                    fontique::QueryStatus::Stop
                } else {
                    fontique::QueryStatus::Continue
                }
            } else {
                if selected_font.is_none() {
                    selected_font = Some(font);
                    selected_scale = Self::run_scale(size_adjustments, primary, font, metrics_cache);
                }
                fontique::QueryStatus::Continue
            }
        });

        selected_font.map(|font| FontInstanceRef {
            data: &font.blob,
            index: font.index,
            synthesis: &font.synthesis,
            font_size_scale: selected_scale,
        })
    }
}

/// Just query for any generic family's font from the font collection.
///
/// This sets generic families on `query`, so callers need to make sure to set families back again.
/// This returns `None` if it doesn't find any fonts, but note this only checks generic families.
///
/// This can be used to have a font at hand for shaping, in case more sophisticated font querying
/// returns no fonts.
fn any_font(query: &mut Query<'_>) -> Option<QueryFont> {
    let mut found = None;

    // Try the system's generic text families.
    //
    // At this point, the font itself doesn't really matter: we mostly just need any font to work
    // with. This has a cost, as it extends our query's candidate font families with all the generic
    // families registered on the system. A better future may be to allow users to register some
    // last resort in `fontique`, or pass it directly to `parley`.
    query.set_families([
        QueryFamily::Generic(GenericFamily::SansSerif),
        QueryFamily::Generic(GenericFamily::Serif),
        QueryFamily::Generic(GenericFamily::Monospace),
    ]);
    query.matches_with(
        #[inline]
        |font: &QueryFont| {
            found = Some(font.clone());
            fontique::QueryStatus::Stop
        },
    );

    found
}

/// Shape alternatives against the original run face. Restrict this extension
/// to existing standalone, zero-advance source clusters.
pub(crate) fn collect_soft_hyphens<B: Brush>(
    text: &str,
    layout: &mut Layout<B>,
    policy: &dyn Fn(usize) -> crate::SoftHyphenAction,
    trusted_words: &[core::ops::Range<usize>],
) {
    use crate::{SoftHyphenAction, layout::data::SoftHyphenOpportunity};

    const MAX_OPPORTUNITIES: usize = 4096;
    let count = text
        .match_indices('\u{ad}')
        .take(MAX_OPPORTUNITIES + 1)
        .count();
    if count == 0 || count > MAX_OPPORTUNITIES {
        return;
    }

    let data = &mut layout.data;
    let shaped = &data.shaped_text;
    for (run_index, run) in shaped.runs().iter().enumerate() {
        if !text
            .get(run.range.byte_range.clone())
            .is_some_and(|text| text.contains('\u{ad}'))
        {
            continue;
        }
        let mut glyph = None;
        let mut measured = false;
        let slice = shaped.run_slice(run_index as u32);
        for atom in slice.atoms_start() {
            let clusters = atom.shaped_clusters_range();
            let bytes = slice.text_byte_range(atom.char_range());
            if clusters.len() != 1
                || atom.advance() != 0.0
                || text.get(bytes.clone()) != Some("\u{ad}")
            {
                continue;
            }
            let alternative = match policy(bytes.start) {
                SoftHyphenAction::LeaveBoundary => continue,
                SoftHyphenAction::Suppress => None,
                SoftHyphenAction::Draw => {
                    if !measured {
                        glyph = hyphen_glyph(shaped, run);
                        measured = true;
                    }
                    glyph
                }
            };
            data.soft_hyphens.push(SoftHyphenOpportunity {
                append: false,
                cluster: clusters.start,
                glyph: alternative,
                trusted_word_end: trusted_word_end(trusted_words, bytes.start),
            });
        }
    }
    data.soft_hyphens
        .sort_unstable_by_key(|hyphen| hyphen.cluster);
}

/// Attach dictionary boundaries to shaped text without inserting source bytes.
pub(crate) fn collect_automatic_hyphens<B: Brush>(
    layout: &mut Layout<B>,
    offsets: &[usize],
    trusted_words: &[core::ops::Range<usize>],
) {
    use crate::layout::data::SoftHyphenOpportunity;
    if offsets.len() > 4096 || !offsets.windows(2).all(|pair| pair[0] < pair[1]) {
        return;
    }
    let data = &mut layout.data;
    let shaped = &data.shaped_text;
    for (index, run) in shaped.runs().iter().enumerate() {
        let first = offsets.partition_point(|&offset| offset <= run.range.byte_range.start);
        let last = offsets.partition_point(|&offset| offset <= run.range.byte_range.end);
        if first == last || run.bidi_level.is_rtl() {
            continue;
        }
        let Some(glyph) = hyphen_glyph(shaped, run) else {
            continue;
        };
        let slice = shaped.run_slice(index as u32);
        let mut wanted = offsets[first..last].iter().copied().peekable();
        for atom in slice.atoms_start() {
            let end = slice.text_byte_range(atom.char_range()).end;
            while wanted.next_if(|&offset| offset < end).is_some() {}
            if wanted.peek().is_none() {
                break;
            }
            if wanted.next_if_eq(&end).is_some()
                && atom.char_range().len() == 1
                && atom.shaped_clusters_range().len() == 1
                && atom.advance() > 0.0
            {
                data.soft_hyphens.push(SoftHyphenOpportunity {
                    append: true,
                    cluster: atom.shaped_clusters_range().start,
                    glyph: Some(glyph),
                    trusted_word_end: trusted_word_end(trusted_words, end - 1),
                });
            }
        }
    }
    data.soft_hyphens
        .sort_unstable_by_key(|hyphen| hyphen.cluster);
}

fn trusted_word_end(words: &[core::ops::Range<usize>], offset: usize) -> Option<usize> {
    let candidate = words.get(words.partition_point(|word| word.end <= offset))?;
    candidate.contains(&offset).then_some(candidate.end)
}

fn hyphen_glyph(
    shaped: &parley_engine::ShapedText,
    run: &parley_engine::ShapedRun,
) -> Option<parley_engine::Glyph> {
    use skrifa::{
        FontRef, MetadataProvider,
        instance::{LocationRef, NormalizedCoord, Size},
    };

    let font = &shaped.fonts()[run.font_index].font;
    let face = FontRef::from_index(font.data.as_ref(), font.index).ok()?;
    let cmap = face.charmap();
    let glyph_id = cmap.map('\u{2010}').or_else(|| cmap.map('-'))?;
    let coords: SmallVec<[NormalizedCoord; 8]> = shaped.normalized_coords()
        [run.normalized_coords_range.clone()]
    .iter()
    .map(|coord| NormalizedCoord::from_bits(coord.to_bits()))
    .collect();
    let advance = face
        .glyph_metrics(Size::new(run.font_size), LocationRef::new(&coords))
        .advance_width(glyph_id)
        .filter(|width| width.is_finite() && *width > 0.0)?;
    Some(parley_engine::Glyph {
        id: glyph_id.to_u32(),
        x: 0.,
        y: 0.,
        advance,
    })
}
