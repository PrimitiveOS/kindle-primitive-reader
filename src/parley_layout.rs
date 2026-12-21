mod cjk_width;
mod cre_loose_breaks;
mod first_line;
#[cfg(test)]
mod hanging_punctuation_tests;
#[cfg(test)]
mod hyphenation_options_tests;
mod inline_blocks;
#[cfg(test)]
mod inline_blocks_tests;
pub(crate) mod long_chapter;
pub(crate) mod note_inline;
mod short_words;
#[cfg(test)]
mod special_glyph_tests;
#[cfg(test)]
mod table_caption_tests;
mod table_vertical;

const MAX_INLINE_TABLE_ROWS: usize = 64;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

use crate::book_style::{
    CssLength, ImageLength, LigatureExtras, RubyPosition, Style, TextDecoration, TextTransform,
    VariantCaps, VariantEastAsian, VariantNumeric, VariantPosition, WhiteSpace,
};
use crate::comic::ImagePage;
use crate::epub::Book;
use crate::flow_projection::OwnedProjection;
use crate::flow_view::{ChapterFlow, LayoutBlock};
use crate::gray_glyph::GlyphCache;
use crate::publisher_padding::{BoxArea, TextBoxCandidate, text_box_candidates};
use crate::source::{Block, EmbeddedImage, Source};
use crate::svg_image;
use crate::{Line, Result, Settings, image_reader};
use image::{DynamicImage, GrayImage, ImageDecoder, Luma, imageops::FilterType};
use parley::{
    Affinity, Alignment, AlignmentOptions, AlignmentRange, BoundingBox, Cursor, FontContext,
    FontFamily, FontWeight, GenericFamily, IndentRange, Language, Layout, LayoutContext, LineBreak,
    LineHeight, OverflowWrap, PositionedLayoutItem, Selection, SoftHyphenAction, StyleProperty,
    TextWrapMode, WordBreak,
    setting::{FontFeature, FontVariation, Tag},
};

pub(crate) const MAX_TEXT_BYTES: usize = 512 * 1024;
const MAX_LINES: usize = 30_000;
const MAX_IMAGE_BOXES: usize = 2_048;
const MAX_DISTINCT_IMAGE_READS: usize = 512;
pub(crate) const MAX_IMAGE_PIXELS: usize = 8 * 1024 * 1024;
const MAX_RUBY_BASE_BYTES: usize = 192;
const INLINE_LIST_MARKER_ID: u64 = u64::MAX;
// The bounded source-verified preformatted path is enabled locally. Unsupported
// projections retain the canonical layout; device validation remains pending.
pub(crate) const RAW_LAYOUT_ENABLED: bool = true;

// Whitespace-only EPUB candidates use virtual, source-verified raw positions.
// Unsupported placement or style retains the prior canonical layout.
const RAW_ONLY_RENDER_ENABLED: bool = true;

fn declared_box_height(style: &Style, width: u32, settings: Settings) -> Option<f32> {
    let length = match style.image_height? {
        ImageLength::Pixels(px) => CssLength::Pixels(px),
        ImageLength::Physical(px) => CssLength::Physical(px),
        _ => return None,
    };
    let pixels = length.box_pixels(width, settings.font_size);
    (pixels.is_finite()
        && pixels > 0.0
        && style.borders.is_none()
        && matches!(style.image_max_height, None | Some(ImageLength::Auto))
        && style.page_breaks == Default::default()
        && style
            .padding
            .iter()
            .chain(&style.vertical_padding)
            .all(|edge| edge.box_pixels_with_settings(width, &settings) == 0.0))
    .then_some(pixels)
}

fn keep_fitted_edges(lines: &mut [Line], outer: Range<f32>, settings: Settings) {
    let page_height = settings.text_height() as f32;
    match lines {
        [only] => only.keep_page_extension(
            [
                (only.top - outer.start).max(0.0),
                (outer.end - only.bottom).max(0.0),
            ],
            page_height,
        ),
        [first, .., last] => {
            first.keep_page_extension([(first.top - outer.start).max(0.0), 0.0], page_height);
            last.keep_page_extension([0.0, (outer.end - last.bottom).max(0.0)], page_height);
        }
        [] => {}
    }
}

/// Carries a block's painted frame edges (borders and padding above its first
/// line, below its last) with those lines, keeping any larger extension.
fn keep_box_edges(
    lines: &mut [Line],
    frame: Range<f32>,
    [has_before, has_after]: [bool; 2],
    settings: Settings,
) {
    let page_height = settings.text_height() as f32;
    let Some(last) = lines.len().checked_sub(1) else {
        return;
    };
    // Whole pixels outward: the painter rounds a fractional frame edge out.
    let before = lines[0].top - frame.start.floor();
    let after = frame.end.ceil() - lines[last].bottom;
    // Only edges with box space (border or padding) travel with a line;
    // ordinary paragraphs keep their plain line extents.
    if has_before && before > 0.0 {
        let line = &mut lines[0];
        let extension = [line.page_extension[0].max(before), line.page_extension[1]];
        line.keep_page_extension(extension, page_height);
    }
    if has_after && after > 0.0 {
        let line = &mut lines[last];
        let extension = [line.page_extension[0], line.page_extension[1].max(after)];
        line.keep_page_extension(extension, page_height);
    }
}

#[derive(Clone, Copy)]
struct EmptyHostGeometry {
    element: usize,
    before: u32,
    after: u32,
    margin_before: f32,
    margin_after: f32,
    borders: [u32; 4],
    starts: bool,
    ends: bool,
}

#[derive(Clone, Copy)]
struct EmptyBoxHost {
    element: usize,
    starts: bool,
    ends: bool,
}

#[derive(Clone, Copy)]
struct EmptyHostPaint {
    left: u32,
    right: u32,
    top: f32,
    bottom: f32,
}

/// Preserve source-block boundaries for nested empty visible block boxes whose
/// canonical children were all removed by computed CSS. Shared ancestors are
/// carried across sibling blocks, with their leading and trailing edges owned
/// by the first and last block. Anchors remain canonical source keys.
fn empty_box_hosts(
    source: &Source,
    styles: &[Style],
    flow: &ChapterFlow,
    settings: Settings,
) -> Result<HashMap<usize, Vec<EmptyBoxHost>>> {
    let mut retained = vec![false; source.elements.len()];
    let mut empty_blocks = Vec::new();
    for block in &source.blocks {
        let input = flow.layout_block(source, block)?;
        if !input.text.is_empty() || !input.images.is_empty() || !input.ruby.is_empty() {
            let mut element = Some(block.element);
            while let Some(index) = element {
                retained[index] = true;
                element = source.elements[index].parent;
            }
        } else {
            empty_blocks.push(block);
        }
    }

    let width = settings.text_width();
    let mut candidates = Vec::new();
    for block in empty_blocks {
        let mut element = Some(block.element);
        let mut chain = Vec::new();
        while let Some(index) = element {
            let node = &source.elements[index];
            let style = &styles[index];
            let list_item_host = block.list_item.is_some_and(|item| item.element == index);
            let has_margin = settings.block_margins != crate::BlockMarginMode::Ignore
                && style
                    .vertical_margin
                    .iter()
                    .any(|edge| edge.box_pixels_with_settings(width, &settings) != 0.0);
            let has_box_geometry = style.background.is_some()
                || style.generated.is_some()
                || style
                    .padding
                    .iter()
                    .chain(&style.vertical_padding)
                    .any(|edge| edge.box_pixels_with_settings(width, &settings) > 0.0)
                || style.borders.as_ref().is_some_and(|borders| {
                    borders.iter().any(|border| {
                        border.pattern != crate::book_style::borders::Pattern::None
                            && border.pattern != crate::book_style::borders::Pattern::Hidden
                            && border.width.box_pixels_with_settings(width, &settings) > 0.0
                    })
                })
                || style.image_height.is_some()
                || style.min_height.is_some()
                || node.is_reader_fb2_empty_line()
                || has_margin
                || list_item_host;
            if !retained[index]
                && !style.flow.suppressed
                && !node.selector_only
                && !node.anonymous
                && style.display == crate::book_style::flow::Display::native(&node.tag)
                && matches!(
                    style.display,
                    crate::book_style::flow::Display::Block
                        | crate::book_style::flow::Display::ListItem
                        | crate::book_style::flow::Display::TableCell
                )
                && has_box_geometry
            {
                chain.push(index);
            }
            element = node.parent;
        }
        if !chain.is_empty() {
            chain.reverse();
            candidates.push((block.key, chain));
        }
    }

    let mut first = HashMap::new();
    let mut last = HashMap::new();
    for (key, chain) in &candidates {
        for &element in chain {
            first.entry(element).or_insert(*key);
            last.insert(element, *key);
        }
    }
    let hosts = candidates
        .into_iter()
        .map(|(key, chain)| {
            let chain = chain
                .into_iter()
                .map(|element| EmptyBoxHost {
                    element,
                    starts: first.get(&element) == Some(&key),
                    ends: last.get(&element) == Some(&key),
                })
                .collect();
            (key, chain)
        })
        .collect();
    Ok(hosts)
}

const KERNING_OFF: [FontFeature; 2] = [
    FontFeature::new(Tag::new(b"kern"), 0),
    FontFeature::new(Tag::new(b"vkrn"), 0),
];
const NO_COMMON_LIGATURES: [FontFeature; 2] = [
    FontFeature::new(Tag::new(b"liga"), 0),
    FontFeature::new(Tag::new(b"clig"), 0),
];
const KERNING_OFF_NO_COMMON_LIGATURES: [FontFeature; 4] = [
    FontFeature::new(Tag::new(b"kern"), 0),
    FontFeature::new(Tag::new(b"vkrn"), 0),
    FontFeature::new(Tag::new(b"liga"), 0),
    FontFeature::new(Tag::new(b"clig"), 0),
];
const KERNING_FAST: [FontFeature; 23] = [
    FontFeature::new(Tag::new(b"kern"), 0),
    FontFeature::new(Tag::new(b"vkrn"), 0),
    FontFeature::new(Tag::new(b"mark"), 0),
    FontFeature::new(Tag::new(b"mkmk"), 0),
    FontFeature::new(Tag::new(b"curs"), 0),
    FontFeature::new(Tag::new(b"locl"), 0),
    FontFeature::new(Tag::new(b"liga"), 0),
    FontFeature::new(Tag::new(b"rlig"), 0),
    FontFeature::new(Tag::new(b"clig"), 0),
    FontFeature::new(Tag::new(b"ccmp"), 0),
    FontFeature::new(Tag::new(b"calt"), 0),
    FontFeature::new(Tag::new(b"rclt"), 0),
    FontFeature::new(Tag::new(b"rvrn"), 0),
    FontFeature::new(Tag::new(b"ltra"), 0),
    FontFeature::new(Tag::new(b"ltrm"), 0),
    FontFeature::new(Tag::new(b"rtla"), 0),
    FontFeature::new(Tag::new(b"rtlm"), 0),
    FontFeature::new(Tag::new(b"frac"), 0),
    FontFeature::new(Tag::new(b"numr"), 0),
    FontFeature::new(Tag::new(b"dnom"), 0),
    FontFeature::new(Tag::new(b"rand"), 0),
    FontFeature::new(Tag::new(b"trak"), 0),
    FontFeature::new(Tag::new(b"vert"), 0),
];
const KERNING_GOOD: [FontFeature; 22] = [
    FontFeature::new(Tag::new(b"kern"), 1),
    FontFeature::new(Tag::new(b"mark"), 1),
    FontFeature::new(Tag::new(b"mkmk"), 1),
    FontFeature::new(Tag::new(b"curs"), 1),
    FontFeature::new(Tag::new(b"locl"), 1),
    FontFeature::new(Tag::new(b"liga"), 0),
    FontFeature::new(Tag::new(b"rlig"), 0),
    FontFeature::new(Tag::new(b"clig"), 0),
    FontFeature::new(Tag::new(b"ccmp"), 0),
    FontFeature::new(Tag::new(b"calt"), 0),
    FontFeature::new(Tag::new(b"rclt"), 0),
    FontFeature::new(Tag::new(b"rvrn"), 0),
    FontFeature::new(Tag::new(b"ltra"), 0),
    FontFeature::new(Tag::new(b"ltrm"), 0),
    FontFeature::new(Tag::new(b"rtla"), 0),
    FontFeature::new(Tag::new(b"rtlm"), 0),
    FontFeature::new(Tag::new(b"frac"), 0),
    FontFeature::new(Tag::new(b"numr"), 0),
    FontFeature::new(Tag::new(b"dnom"), 0),
    FontFeature::new(Tag::new(b"rand"), 0),
    FontFeature::new(Tag::new(b"trak"), 0),
    FontFeature::new(Tag::new(b"vert"), 0),
];

fn kerning_features(mode: crate::FontKerningMode) -> Option<&'static [FontFeature]> {
    match mode {
        crate::FontKerningMode::Off => Some(&KERNING_OFF),
        crate::FontKerningMode::Fast => Some(&KERNING_FAST),
        crate::FontKerningMode::Good => Some(&KERNING_GOOD),
        crate::FontKerningMode::Best => None,
    }
}

fn shaping_features(
    mode: crate::FontKerningMode,
    common_ligatures: bool,
) -> &'static [FontFeature] {
    if common_ligatures {
        return kerning_features(mode).unwrap_or(&[]);
    }
    match mode {
        crate::FontKerningMode::Best => &NO_COMMON_LIGATURES,
        crate::FontKerningMode::Off => &KERNING_OFF_NO_COMMON_LIGATURES,
        // These modes already disable common ligatures; do not reenable any
        // of the other features their kerning policy has deliberately disabled.
        crate::FontKerningMode::Fast => &KERNING_FAST,
        crate::FontKerningMode::Good => &KERNING_GOOD,
    }
}

fn shaping_with_variants(
    mode: crate::FontKerningMode,
    common_ligatures: bool,
    ligature_extras: LigatureExtras,
    caps: VariantCaps,
    numeric: VariantNumeric,
    east_asian: VariantEastAsian,
    position: VariantPosition,
    historical: bool,
) -> Vec<FontFeature> {
    let mut features = shaping_features(mode, common_ligatures).to_vec();
    if let Some(enabled) = ligature_extras.contextual {
        if !matches!(
            mode,
            crate::FontKerningMode::Fast | crate::FontKerningMode::Good
        ) {
            features.push(FontFeature::new(Tag::new(b"calt"), u16::from(enabled)));
        }
    }
    for (enabled, tag) in [
        (ligature_extras.discretionary, b"dlig"),
        (ligature_extras.historical, b"hlig"),
    ] {
        if let Some(enabled) = enabled {
            features.push(FontFeature::new(Tag::new(tag), u16::from(enabled)));
        }
    }
    let tags: &[&[u8; 4]] = match caps {
        VariantCaps::Normal => &[],
        VariantCaps::Small => &[b"smcp"],
        VariantCaps::AllSmall => &[b"smcp", b"c2sc"],
        VariantCaps::Petite => &[b"pcap"],
        VariantCaps::AllPetite => &[b"pcap", b"c2pc"],
        VariantCaps::Unicase => &[b"unic"],
        VariantCaps::Titling => &[b"titl"],
    };
    features.extend(tags.iter().map(|tag| FontFeature::new(Tag::new(*tag), 1)));
    for (flag, tag) in [
        (1, b"lnum"),
        (2, b"onum"),
        (4, b"pnum"),
        (8, b"tnum"),
        (16, b"zero"),
        (32, b"ordn"),
        (64, b"frac"),
        (128, b"afrc"),
    ] {
        // Fast and Good explicitly disable `frac` as part of their existing
        // shaping policy; do not undo that choice with a duplicate feature.
        if numeric.0 & flag != 0
            && !(flag == 64
                && matches!(
                    mode,
                    crate::FontKerningMode::Fast | crate::FontKerningMode::Good
                ))
        {
            features.push(FontFeature::new(Tag::new(tag), 1));
        }
    }
    for (flag, tag) in [
        (1, b"jp78"),
        (2, b"jp83"),
        (4, b"jp04"),
        (8, b"smpl"),
        (16, b"trad"),
        (32, b"fwid"),
        (64, b"pwid"),
        (128, b"ruby"),
    ] {
        if east_asian.0 & flag != 0 {
            features.push(FontFeature::new(Tag::new(tag), 1));
        }
    }
    match position {
        VariantPosition::Normal => {}
        VariantPosition::Super => features.push(FontFeature::new(Tag::new(b"sups"), 1)),
        VariantPosition::Sub => features.push(FontFeature::new(Tag::new(b"subs"), 1)),
    }
    if historical {
        features.push(FontFeature::new(Tag::new(b"hist"), 1));
    }
    features
}

fn apply_kerning<B: parley::Brush>(
    builder: &mut parley::RangedBuilder<'_, B>,
    mode: crate::FontKerningMode,
) {
    builder.set_fast_kerning(mode == crate::FontKerningMode::Fast);
    if let Some(features) = kerning_features(mode) {
        builder.push_default(StyleProperty::FontFeatures(features.into()));
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PaintBrush {
    pub(crate) decoration: TextDecoration,
    pub(crate) link_ink: Option<u8>,
    pub(crate) text_ink: Option<u8>,
    pub(crate) background: Option<u8>,
    pub(crate) painted: bool,
}

impl Default for PaintBrush {
    fn default() -> Self {
        Self {
            decoration: Default::default(),
            link_ink: None,
            text_ink: None,
            background: None,
            painted: true,
        }
    }
}

pub(crate) struct Paragraph {
    pub(crate) column: Range<f32>,
    pub(crate) signed_margin: bool,
    max_bottom: f32,
    pub(crate) key: usize,
    pub(crate) x: f32,
    pub(crate) y: f32,
    text_bottom: f32,
    bottom: f32,
    background: Option<u8>,
    fitted: Option<crate::publisher_padding::fit_content::Placed>,
    pub(crate) layout: Layout<PaintBrush>,
    ruby: Vec<RubyOverlay>,
    flow: Option<Arc<OwnedProjection>>,
    pub(crate) inline_text: Option<inline_blocks::InlineText>,
    /// Present only for an explicitly installed, source-bound raw layout.
    pub(crate) raw_binding: Option<crate::flow_projection::SourceBinding>,
    pub(crate) raw_pre_line: Option<Arc<crate::source::pre_line_projection::PreLineProjection>>,
    pub(crate) joined_note: Option<Arc<note_inline::JoinedNote>>,
}

impl Paragraph {
    pub(crate) fn is_verified_raw(&self, block: &crate::source::Block) -> bool {
        let Some(binding) = &self.raw_binding else {
            return false;
        };
        let Some(text) = &self.inline_text else {
            return false;
        };
        let Some(raw) = block
            .raw_whitespace
            .as_ref()
            .and_then(|snapshot| snapshot.bind(&block.text))
        else {
            return false;
        };
        let expected = match &self.raw_pre_line {
            Some(projection) => {
                if projection.rebuild(raw.raw(), raw.hard_breaks()).as_ref()
                    != Some(projection.as_ref())
                {
                    return false;
                }
                projection.text()
            }
            None => raw.raw(),
        };
        self.key == block.key
            && binding.matches(block)
            && text.text == expected
            && self.layout.text_len() == expected.len()
    }

    pub(crate) fn raw_visible_to_source(
        &self,
        offset: usize,
        affinity: crate::flow_projection::Affinity,
    ) -> Option<usize> {
        self.raw_pre_line
            .as_ref()
            .map_or(Some(offset), |projection| {
                projection.visible_to_raw(offset, affinity)
            })
    }

    pub(crate) fn raw_source_to_visible(
        &self,
        offset: usize,
        affinity: crate::flow_projection::Affinity,
    ) -> Option<usize> {
        self.raw_pre_line
            .as_ref()
            .map_or(Some(offset), |projection| {
                projection.raw_to_visible(offset, affinity)
            })
    }

    pub(crate) fn raw_display<'a>(&'a self, raw: &'a str) -> &'a str {
        self.raw_pre_line
            .as_ref()
            .map_or(raw, |projection| projection.text())
    }

    pub(crate) fn source_offset(
        &self,
        offset: usize,
        affinity: crate::flow_projection::Affinity,
    ) -> Option<usize> {
        match &self.flow {
            Some(flow) => flow.source_offset(offset, affinity),
            None => Some(offset),
        }
    }

    pub(crate) fn source_location(
        &self,
        offset: usize,
        affinity: crate::flow_projection::Affinity,
    ) -> Option<(usize, usize)> {
        match &self.joined_note {
            Some(note) => note.source_location(offset, affinity),
            None => Some((self.key, self.source_offset(offset, affinity)?)),
        }
    }

    pub(crate) fn visible_text_offset(
        &self,
        offset: usize,
        affinity: crate::flow_projection::Affinity,
    ) -> Option<usize> {
        match &self.inline_text {
            Some(boxed) => boxed.visible_offset(offset, affinity),
            None => Some(offset),
        }
    }

    pub(crate) fn text_box_at(
        &self,
        x: f32,
        y: f32,
    ) -> Option<(&inline_blocks::TextBox, [f32; 2])> {
        fn deepest<'a>(
            child: &'a inline_blocks::TextBox,
            x: f32,
            y: f32,
            origin: [f32; 2],
        ) -> (&'a inline_blocks::TextBox, [f32; 2]) {
            let local_x = x - child.x;
            let local_y = y - child.y;
            let child_origin = [origin[0] + child.x, origin[1] + child.y];
            child
                .inner_boxes()
                .iter()
                .find(|nested| nested.hit(local_x, local_y))
                .map_or((child, child_origin), |nested| {
                    deepest(nested, local_x, local_y, child_origin)
                })
        }
        self.inline_text
            .as_ref()?
            .boxes
            .iter()
            .find(|child| child.hit(x, y))
            .map(|child| deepest(child, x, y, [0.0, 0.0]))
    }

    fn clip_columns(settings: Settings, columns: Range<f32>) -> Range<usize> {
        let clip =
            |x: f32| (settings.left_margin() as f32 + x).clamp(0.0, settings.width as f32) as usize;
        clip(columns.start)..clip(columns.end)
    }

    fn background_columns(&self, settings: Settings) -> Range<usize> {
        let margin = settings.left_margin() as usize;
        if self.signed_margin {
            Self::clip_columns(settings, self.column.clone())
        } else {
            margin + self.column.start as usize..margin + self.column.end as usize
        }
    }

    pub(crate) fn paint_columns(&self, settings: Settings) -> Range<usize> {
        if self.fitted.is_some() || self.signed_margin {
            Self::clip_columns(settings, self.hit_columns())
        } else {
            let columns = settings.text_columns();
            let [left, right] = self.layout.hanging_punctuation_overflow();
            columns.start.saturating_sub(left.ceil() as usize)
                ..(columns.end + right.ceil() as usize).min(settings.width as usize)
        }
    }

    pub(crate) fn hit_columns(&self) -> Range<f32> {
        self.fitted.map_or_else(
            || {
                let [left, right] = self.layout.hanging_punctuation_overflow();
                (self.column.start - left)..(self.column.end + right)
            },
            |fitted| fitted.text_left as f32..fitted.text_left as f32 + fitted.text_width as f32,
        )
    }

    pub(crate) fn allows_margin_hits(&self) -> bool {
        self.signed_margin || self.layout.hanging_punctuation_overflow() != [0.0; 2]
    }

    fn text_top(&self) -> f32 {
        let initial_top = self
            .inline_text
            .as_ref()
            .and_then(inline_blocks::InlineText::initial_bounds)
            .map_or(0.0, |bounds| bounds.start.min(0.0));
        let inline_box_top = self
            .inline_text
            .as_ref()
            .and_then(inline_blocks::InlineText::hit_bounds)
            .map_or(0.0, |bounds| bounds.start.min(0.0));
        self.y + initial_top.min(inline_box_top)
    }

    fn hit_bottom(&self) -> f32 {
        self.inline_text
            .as_ref()
            .and_then(inline_blocks::InlineText::hit_bounds)
            .map_or(self.text_bottom, |bounds| {
                self.text_bottom.max(self.y + bounds.end)
            })
    }

    fn painted_top(&self) -> f32 {
        self.text_top().min(
            self.y
                - self
                    .fitted
                    .map_or(0.0, |fit| fit.vertical_insets()[0] as f32),
        )
    }

    fn paint_fitted_border(&self, page: &mut [u8], settings: Settings, range: &Range<f32>) {
        let Some(boxed) = self.fitted else {
            return;
        };
        let [top, right, bottom, left] = boxed.strokes;
        let column = self.column.clone();
        let y = (self.painted_top() - range.start).floor();
        let end = (self.bottom - range.start).ceil();
        let leading = column.start + left.width as f32;
        let trailing = column.end - right.width as f32;
        let stride = settings.width as usize;
        let height = page.len() / stride;
        let rows = |at: f32| (at.max(0.0) as usize).min(height);
        for (x, vertical, stroke) in [
            (column.clone(), y..y + top.width as f32, top),
            (column.clone(), end - bottom.width as f32..end, bottom),
            (
                column.start..leading,
                y + top.width as f32..end - bottom.width as f32,
                left,
            ),
            (
                trailing..column.end,
                y + top.width as f32..end - bottom.width as f32,
                right,
            ),
        ] {
            if let Some((gray, _)) = stroke.gray
                && stroke.width != 0
            {
                let x = Self::clip_columns(settings, x);
                for row in rows(vertical.start)..rows(vertical.end) {
                    page[row * stride + x.start..row * stride + x.end].fill(gray);
                }
            }
        }
    }
}

struct PaintedMarker {
    x: f32,
    top: f32,
    bottom: f32,
    paint: MarkerPaint,
    painted: bool,
}

enum MarkerPaint {
    Text { y: f32, layout: Layout<PaintBrush> },
    Shape(crate::list_marker::MarkerKind),
}
pub(crate) struct RubyOverlay {
    pub(crate) line: usize,
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) top: f32,
    pub(crate) bottom: f32,
    pub(crate) layout: Layout<PaintBrush>,
    pub(crate) painted: bool,
    pub(crate) background: Option<u8>,
}

struct RubyCandidate {
    bytes: Range<usize>,
    layout: Layout<PaintBrush>,
    line_height: f32,
    painted: bool,
    background: Option<u8>,
    under: bool,
}

/// Find the nearest non-overlapping placement that remains in the column.
/// If shifting is needed, the annotation's center must stay over its base.
fn ruby_position(
    base: BoundingBox,
    annotation_width: f32,
    column_width: f32,
    line: usize,
    painted: bool,
    top: f32,
    bottom: f32,
    overlays: &[RubyOverlay],
) -> Option<f32> {
    let (left, right) = (base.x0 as f32, base.x1 as f32);
    if !left.is_finite()
        || !right.is_finite()
        || !annotation_width.is_finite()
        || annotation_width < 0.0
        || annotation_width > column_width
        || right <= left
    {
        return None;
    }
    let preferred =
        ((left + right - annotation_width) * 0.5).clamp(0.0, column_width - annotation_width);
    if !painted {
        return Some(preferred);
    }
    let mut occupied: Vec<_> = overlays
        .iter()
        .filter(|other| {
            other.painted
                && other.line == line
                && other.top < bottom + 1.0
                && other.bottom + 1.0 > top
        })
        .map(|other| (other.x, other.x + other.layout.width()))
        .collect();
    if occupied
        .iter()
        .all(|&(start, end)| preferred >= end + 1.0 || preferred + annotation_width + 1.0 <= start)
    {
        return Some(preferred);
    }
    occupied.sort_by(|a, b| a.0.total_cmp(&b.0));
    let minimum = (left - annotation_width * 0.5).max(0.0);
    let maximum = (right - annotation_width * 0.5).min(column_width - annotation_width);
    if minimum > maximum {
        return None;
    }
    let mut cursor = minimum;
    let mut best: Option<f32> = None;
    for (start, end) in occupied {
        let upper = maximum.min(start - annotation_width - 1.0);
        if cursor <= upper {
            let x = preferred.clamp(cursor, upper);
            if best.is_none_or(|old| (x - preferred).abs() < (old - preferred).abs()) {
                best = Some(x);
            }
        }
        cursor = cursor.max(end + 1.0);
        if cursor > maximum {
            break;
        }
    }
    if cursor <= maximum {
        let x = preferred.clamp(cursor, maximum);
        if best.is_none_or(|old| (x - preferred).abs() < (old - preferred).abs()) {
            best = Some(x);
        }
    }
    best
}

pub(crate) struct Illustration {
    block: usize,
    source_index: usize,
    mathml: bool,
    /// A `display="block"` formula, centred on its own line as in CREngine.
    display_math: bool,
    painted: bool,
    full_line: bool,
    path: Option<String>,
    link: Option<String>,
    pub(crate) label: String,
    // Inline boxes provide a signed x once line breaks and float placement are known.
    // Negative values let a publisher-sized nested image be clipped at the page edge.
    pub(crate) x: Option<i32>,
    y: f32,
    // Layout row ownership can differ from the canonical owner of the image
    // when a footnote joins artwork and text from different source blocks.
    pub(crate) render_line: Option<(usize, f32)>,
    pixels: Arc<GrayImage>,
    display: (u32, u32),
}

/// A bounded chapter layout with a limited publisher style cascade and direct
/// grayscale glyph drawing. Source positions are shared with the Blitz probe.
pub(crate) struct ParleyChapter {
    paragraphs: Vec<Paragraph>,
    window_index: Option<Box<crate::long_chapter_plan::index::PageIndex>>,
    window_batches: Option<Range<usize>>,
    pub(crate) illustrations: Vec<Illustration>,
    markers: Vec<PaintedMarker>,
    table_frames: Vec<crate::table_borders::Frame>,
    pub(crate) in_page_table_extents:
        HashMap<crate::table_layout::TableKey, crate::footnotes::in_page::TableCopy>,
    note_table_fit_failed: bool,
    padded_backgrounds: Vec<crate::vertical_padding::Fill>,
    physical_break_runs: Vec<crate::publisher_breaks::PositionedRun>,
    publisher_height_spaces: Vec<Range<f32>>,
    fitted_height_tails: Vec<crate::publisher_padding::fit_content::HeightTail>,
    float_geometry: bool,
    limitations: Vec<String>,
    glyphs: GlyphCache,
}

impl ParleyChapter {
    #[cfg(feature = "kindle")]
    pub(crate) fn for_each_shaped_font(&self, mut visit: impl FnMut(u64)) {
        let mut layout_fonts = |layout: &Layout<PaintBrush>| {
            for line in layout.lines() {
                for run in line.runs() {
                    visit(run.font().data.id());
                }
            }
        };
        for paragraph in &self.paragraphs {
            layout_fonts(&paragraph.layout);
            for ruby in &paragraph.ruby {
                layout_fonts(&ruby.layout);
            }
            if let Some(inline) = &paragraph.inline_text {
                for child in &inline.boxes {
                    layout_fonts(&child.layout);
                }
            }
        }
        for marker in &self.markers {
            if let MarkerPaint::Text { layout, .. } = &marker.paint {
                layout_fonts(layout);
            }
        }
    }

    #[cfg(feature = "kindle")]
    pub(crate) fn release_raster_cache(&mut self) {
        self.glyphs.release_masks();
    }

    fn empty_window(settings: Settings, styles: &[Style]) -> Self {
        Self {
            paragraphs: Vec::new(),
            window_index: None,
            window_batches: None,
            illustrations: Vec::new(),
            markers: Vec::new(),
            table_frames: Vec::new(),
            in_page_table_extents: HashMap::new(),
            note_table_fit_failed: false,
            padded_backgrounds: Vec::new(),
            physical_break_runs: Vec::new(),
            publisher_height_spaces: Vec::new(),
            fitted_height_tails: Vec::new(),
            float_geometry: false,
            limitations: Vec::new(),
            glyphs: GlyphCache::with_hinting(
                settings.logical_font_size.is_some(),
                settings.font_hinting,
                styles
                    .first()
                    .map_or_else(Default::default, |style| style.font_weights.clone()),
            ),
        }
    }

    /// Create a Parley chapter that keeps only the currently painted page's
    /// bounded layouts. The caller must bind its page index to the live book.
    pub(crate) fn from_page_index(
        index: crate::long_chapter_plan::index::PageIndex,
        settings: Settings,
        styles: &[Style],
    ) -> Self {
        let mut chapter = Self::empty_window(settings, styles);
        chapter.window_index = Some(Box::new(index));
        chapter
    }

    /// Rasterize a fully verified long-chapter page window using the regular
    /// grayscale painter. The page remains isolated from the live Reader.
    pub(crate) fn capture_verified_page(
        page: crate::long_chapter_plan::index::VerifiedPage,
        settings: Settings,
        styles: &[Style],
    ) -> Result<Vec<u8>> {
        let bounds = page.bounds;
        let mut chapter = Self::empty_window(settings, styles);
        let count = page
            .batches
            .iter()
            .try_fold(0usize, |total, batch| {
                total.checked_add(batch.paragraphs.len())
            })
            .ok_or("The long chapter page is too large")?;
        chapter
            .paragraphs
            .try_reserve_exact(count)
            .map_err(|_| "The long chapter page cannot be reserved")?;
        for batch in page.batches {
            chapter.paragraphs.extend(batch.paragraphs);
        }
        chapter.capture(bounds, settings)
    }

    pub fn new(
        book: &mut Book,
        href: &str,
        source: &Source,
        fonts: FontContext,
        settings: Settings,
        styles: &[Style],
        user_rules: &crate::user_hyphenation::Rules,
    ) -> Result<(Self, Vec<Line>, f32)> {
        let flow = ChapterFlow::from_styles(source, styles)?;
        Self::with_flow(
            book, href, source, fonts, settings, styles, user_rules, &flow, None,
        )
    }

    pub(crate) fn with_flow(
        book: &mut Book,
        href: &str,
        source: &Source,
        fonts: FontContext,
        settings: Settings,
        styles: &[Style],
        user_rules: &crate::user_hyphenation::Rules,
        flow: &ChapterFlow,
        footnotes: Option<&crate::footnotes::in_page::Targets>,
    ) -> Result<(Self, Vec<Line>, f32)> {
        Self::with_flow_and_math_font(
            book, href, source, fonts, settings, styles, user_rules, flow, footnotes, None,
        )
    }

    pub(crate) fn with_flow_and_math_font(
        book: &mut Book,
        href: &str,
        source: &Source,
        fonts: FontContext,
        settings: Settings,
        styles: &[Style],
        user_rules: &crate::user_hyphenation::Rules,
        flow: &ChapterFlow,
        footnotes: Option<&crate::footnotes::in_page::Targets>,
        math_font: Option<(&[u8], u32)>,
    ) -> Result<(Self, Vec<Line>, f32)> {
        Self::with_flow_mode(
            book, href, source, fonts, settings, styles, user_rules, flow, false, footnotes,
            math_font,
        )
    }

    pub(crate) fn with_source_order(
        book: &mut Book,
        href: &str,
        source: &Source,
        fonts: FontContext,
        settings: Settings,
        styles: &[Style],
        user_rules: &crate::user_hyphenation::Rules,
        flow: &ChapterFlow,
    ) -> Result<(Self, Vec<Line>, f32)> {
        Self::with_source_order_and_math_font(
            book, href, source, fonts, settings, styles, user_rules, flow, None,
        )
    }

    pub(crate) fn with_source_order_and_math_font(
        book: &mut Book,
        href: &str,
        source: &Source,
        fonts: FontContext,
        settings: Settings,
        styles: &[Style],
        user_rules: &crate::user_hyphenation::Rules,
        flow: &ChapterFlow,
        math_font: Option<(&[u8], u32)>,
    ) -> Result<(Self, Vec<Line>, f32)> {
        Self::with_flow_mode(
            book, href, source, fonts, settings, styles, user_rules, flow, true, None, math_font,
        )
    }

    fn with_flow_mode(
        book: &mut Book,
        href: &str,
        source: &Source,
        fonts: FontContext,
        settings: Settings,
        styles: &[Style],
        user_rules: &crate::user_hyphenation::Rules,
        flow: &ChapterFlow,
        source_order: bool,
        footnotes: Option<&crate::footnotes::in_page::Targets>,
        math_font: Option<(&[u8], u32)>,
    ) -> Result<(Self, Vec<Line>, f32)> {
        let float_plan =
            crate::float_layout::Plan::prepare_for_book(book, href, source, styles, settings);
        let mut layout = |fonts, float_plan| {
            Self::layout_flow(
                book,
                href,
                source,
                fonts,
                settings,
                styles,
                user_rules,
                flow,
                source_order,
                float_plan,
                footnotes,
                math_font,
            )
        };
        let Some(plan) = &float_plan else {
            return layout(fonts, None);
        };
        let trial = layout(fonts.clone(), Some(plan)).and_then(|(chapter, mut lines, extent)| {
            lines.sort_by(|a, b| a.top.total_cmp(&b.top));
            crate::Pagination::with_breaks_capped(
                &lines,
                settings.text_height() as f32,
                extent,
                &[],
                settings.chapter_height_limit(),
            )?;
            Ok((chapter, lines, extent))
        });
        match trial {
            Ok((chapter, lines, _)) if !chapter.uses_float_geometry() => {
                drop((chapter, lines));
                layout(fonts, None)
            }
            Err(error)
                if error.downcast_ref::<crate::PageContentTooTall>().is_some()
                    || error
                        .downcast_ref::<crate::float_layout::TooManyFloats>()
                        .is_some() =>
            {
                let (mut chapter, lines, extent) = layout(fonts, None)?;
                let reason = if error.is::<crate::float_layout::TooManyFloats>() {
                    "Float geometry exceeded the placement limit; the chapter uses ordinary flow"
                } else {
                    "Float geometry could not fit a reading page; the chapter uses ordinary flow"
                };
                chapter.limitations.push(reason.into());
                Ok((chapter, lines, extent))
            }
            result => result,
        }
    }

    fn layout_flow(
        book: &mut Book,
        href: &str,
        source: &Source,
        mut fonts: FontContext,
        settings: Settings,
        styles: &[Style],
        user_rules: &crate::user_hyphenation::Rules,
        flow: &ChapterFlow,
        source_order: bool,
        float_plan: Option<&crate::float_layout::Plan>,
        footnotes: Option<&crate::footnotes::in_page::Targets>,
        math_font: Option<(&[u8], u32)>,
    ) -> Result<(Self, Vec<Line>, f32)> {
        if source
            .blocks
            .iter()
            .map(|block| block.text.len())
            .sum::<usize>()
            > MAX_TEXT_BYTES
        {
            return Err("The chapter exceeds the Parley text limit".into());
        }

        let mut chapter = Self {
            paragraphs: Vec::new(),
            window_index: None,
            window_batches: None,
            illustrations: Vec::new(),
            markers: Vec::new(),
            table_frames: Vec::new(),
            in_page_table_extents: HashMap::new(),
            note_table_fit_failed: false,
            padded_backgrounds: Vec::new(),
            physical_break_runs: Vec::new(),
            publisher_height_spaces: Vec::new(),
            fitted_height_tails: Vec::new(),
            float_geometry: false,
            limitations: Vec::new(),
            glyphs: GlyphCache::with_hinting(
                settings.logical_font_size.is_some(),
                settings.font_hinting,
                styles
                    .first()
                    .map_or_else(Default::default, |style| style.font_weights.clone()),
            ),
        };
        let mut context = LayoutContext::new();
        context.set_font_size_adjustments(settings.font_size_adjustments);
        let has_generated = styles.iter().any(|style| style.generated.is_some());
        let mut lines: Vec<Line> = Vec::new();
        let mut remaining_inline_boxes = inline_blocks::MAX_CHAPTER_BOXES;
        let note_tables = footnotes.map_or_else(HashMap::new, |notes| notes.native_tables(source));
        let in_page_tables: HashSet<_> = footnotes
            .into_iter()
            .flat_map(|_| source.table_cells.iter().map(|(_, cell)| cell.table))
            .collect();
        let mut y = 0.0_f32;
        let mut image_budget = MAX_IMAGE_PIXELS;
        let fallback = Arc::new(GrayImage::from_pixel(
            settings.text_width().min(64),
            36,
            Luma([225]),
        ));
        let group_insets = list_insets(source, styles, settings, flow, &mut context, &mut fonts);
        let outer_width = settings.text_width();
        let mut empty_hosts = empty_box_hosts(source, styles, flow, settings)?;
        let table_flow = if source_order {
            chapter.limitations.push(
                "Table rows could not fit a reading page; the table uses readable source order"
                    .into(),
            );
            crate::table_layout::TableFlow::source_order(source)
        } else {
            match crate::table_layout::TableFlow::new(source, styles) {
                Ok(flow) if settings.repair_css_tables => flow.with_repaired_css(source, styles),
                Ok(flow) => flow,
                Err(error)
                    if error.downcast_ref::<crate::table_layout::TableFlowError>()
                        == Some(&crate::table_layout::TableFlowError::HintReprojection) =>
                {
                    chapter.limitations.push(error.to_string());
                    crate::table_layout::TableFlow::source_order(source)
                }
                Err(error) => return Err(error),
            }
        };
        for block in &source.blocks {
            if block.table_cell.is_some()
                && table_flow.block_cell(block).is_none()
                && let Some(hosts) = empty_hosts.get_mut(&block.key)
            {
                hosts.retain(|host| {
                    !matches!(source.elements[host.element].tag.as_str(), "td" | "th")
                });
            }
        }
        empty_hosts.retain(|_, hosts| !hosts.is_empty());
        let empty_margin_hosts: HashMap<usize, Vec<usize>> = empty_hosts
            .iter()
            .map(|(&key, hosts)| (key, hosts.iter().map(|host| host.element).collect()))
            .collect();
        let mut borders = crate::table_borders::Borders::read_with_settings(
            source,
            styles,
            settings,
            &table_flow,
        );
        let mut flow_error = None;
        let inline_css_roots: HashMap<usize, crate::table_layout::TableKey> = table_flow
            .cells()
            .iter()
            .filter_map(|(_, cell)| match cell.table {
                crate::table_layout::TableKey::Css(root)
                    if styles.get(root).is_some_and(|style| {
                        style.display == crate::book_style::flow::Display::InlineTable
                    }) =>
                {
                    Some((root, cell.table))
                }
                _ => None,
            })
            .collect();
        let source_block_indices: HashMap<usize, usize> = source
            .blocks
            .iter()
            .enumerate()
            .map(|(index, block)| (block.key, index))
            .collect();
        let table_image_widths = if source.blocks.iter().any(|block| {
            !block.images.is_empty()
                && (block.table_cell.is_some()
                    || block.images.iter().any(|image| {
                        crate::float_layout::has_table_cell_ancestor(source, styles, image.element)
                    }))
        }) {
            crate::float_layout::natural_table_image_widths(book, href, source, styles, settings)
        } else {
            HashMap::new()
        };
        let mut publisher_boxes = crate::publisher_padding::layout_with_flow_ranges(
            source,
            styles,
            outer_width,
            settings.font_size,
            borders.as_ref().filter(|b| b.has_geometry()),
            &table_flow,
            settings,
            float_plan.map(|plan| &plan.tables),
            &table_image_widths,
            |block, source_range, measured_cell| {
                let host = empty_hosts
                    .get(&block.key)
                    .and_then(|hosts| hosts.last().map(|host| host.element));
                if styles[block.element].flow.suppressed && host.is_none() {
                    return (0, 0);
                }
                let mut input = match flow.layout_block(source, block) {
                    Ok(input) => input,
                    Err(error) => {
                        flow_error = Some(error);
                        return (0, 0);
                    }
                };
                if let Some(host) = host {
                    input = input.as_empty_host(host);
                }
                input.first_line = source_range.is_none() && block.table_cell.is_none();
                if source_range.is_none()
                    && styles[input.element].first_letter.is_some()
                    && let Ok(view) = flow.view(source, block)
                {
                    input.first_letter = crate::book_style::pseudo::LetterRun::resolve(
                        block,
                        input.element,
                        &view,
                        styles,
                    );
                }
                let mut range_input = if let Some(source_range) = source_range {
                    let Some(mapped) = flow
                        .view(source, block)
                        .ok()
                        .and_then(|view| view.layout_spans(source_range.clone()))
                    else {
                        return (0, 0);
                    };
                    if mapped.len() != 1 {
                        return (0, 0);
                    }
                    let Some(sliced) = input.text_range(mapped.into_iter().next().unwrap()) else {
                        return (0, 0);
                    };
                    Some(sliced)
                } else {
                    None
                };
                if let Some(sliced) = range_input.as_mut() {
                    sliced.first_line = true;
                }
                let mut generated_plan = None;
                let mut generated_runs = Vec::new();
                let generated_input = source_range
                    .zip(measured_cell)
                    .and_then(|(source_range, cell)| {
                        let crate::table_layout::TableKey::Css(root) = cell.table else {
                            return None;
                        };
                        let key = *inline_css_roots.get(&root)?;
                        let view = flow.view(source, block).ok()?;
                        let plan = crate::parley_layout::inline_blocks::generated::Plan::compose_with_edges(
                            &input,
                            &view,
                            styles,
                            &[],
                            &[],
                        )
                        .ok()??;
                        let owners = note_inline::generated_text_cell_owners(
                            source,
                            *source_block_indices.get(&block.key)?,
                            block,
                            &table_flow,
                            &inline_css_roots,
                            root,
                            key,
                            &plan,
                        );
                        let range = note_inline::inline_table_cell_layout_range(
                            source,
                            &view,
                            Some(&plan),
                            Some(&owners),
                            source_range.clone(),
                            cell,
                            input.text,
                        )?;
                        generated_plan = Some(plan);
                        let plan = generated_plan.as_ref()?;
                        let text = plan.text.text.get(range.clone())?;
                        let mut styled = Vec::new();
                        for run in &plan.runs {
                            let start = range.start.max(run.bytes.start);
                            let end = range.end.min(run.bytes.end);
                            if start < end {
                                let mut clipped = run.clone();
                                clipped.bytes = start - range.start..end - range.start;
                                styled.push(clipped);
                            }
                        }
                        for run in &plan.typography {
                            let start = range.start.max(run.bytes.start);
                            let end = range.end.min(run.bytes.end);
                            if start < end {
                                generated_runs.push(crate::book_style::pseudo::Run {
                                    bytes: start - range.start..end - range.start,
                                    style: run.style,
                                    host: run.host,
                                });
                            }
                        }
                        let mut selected = input.text_fragment(input.element, text, styled);
                        selected.first_line = true;
                        selected.generated = &generated_runs;
                        Some(selected)
                    });
                let input = generated_input
                    .as_ref()
                    .or(range_input.as_ref())
                    .unwrap_or(&input);
                let indent = LineIndent::resolve_with_settings(
                    &styles[input.element],
                    outer_width,
                    outer_width,
                    settings,
                    0,
                );
                let layout = make_paragraph(
                    &mut context,
                    &mut fonts,
                    &input,
                    None,
                    settings,
                    styles,
                    &[],
                    &[],
                    false,
                    indent,
                    &Default::default(),
                    None,
                );
                let widths = layout.calculate_content_widths();
                let ruby_width =
                    if let (Some(source_range), Some(cell)) = (source_range, measured_cell) {
                        block.ruby.iter().fold(0.0_f32, |widest, ruby| {
                            if ruby.bytes.start < source_range.start
                                || ruby.bytes.end > source_range.end
                                || table_flow
                                    .css_owner(ruby.element)
                                    .and_then(|owner| table_flow.cell(owner))
                                    != Some(cell)
                                || styles[ruby.element].flow.suppressed
                            {
                                return widest;
                            }
                            let annotation = make_annotation(
                                &mut context,
                                &mut fonts,
                                &ruby.annotation,
                                ruby.language,
                                &styles[ruby.element],
                                settings,
                            );
                            let width = annotation.width();
                            if width.is_finite() {
                                widest.max(width)
                            } else {
                                widest
                            }
                        })
                    } else if source_range.is_none() && table_flow.block_cell(block).is_some() {
                        input.ruby.iter().fold(0.0_f32, |widest, ruby| {
                            if styles[ruby.element].flow.suppressed {
                                return widest;
                            }
                            let annotation = make_annotation(
                                &mut context,
                                &mut fonts,
                                &ruby.annotation,
                                ruby.language,
                                &styles[ruby.element],
                                settings,
                            );
                            let width = annotation.width();
                            if width.is_finite() {
                                widest.max(width)
                            } else {
                                widest
                            }
                        })
                    } else {
                        0.0
                    };
                let minimum = widths.min.max(ruby_width).ceil() as u32;
                let maximum = widths.max.max(ruby_width).ceil() as u32;
                (minimum, maximum.max(minimum))
            },
        );
        if let Some(error) = flow_error {
            return Err(error);
        }
        if let (Some(b), Some(boxes)) = (&mut borders, &publisher_boxes) {
            b.resolve_padding(boxes, styles, settings);
        }
        let mut joined = match footnotes {
            Some(targets) if float_plan.is_none() && targets.inlines_all() => {
                note_inline::plan(source, styles, flow, targets, &note_tables)?
            }
            _ => BTreeMap::new(),
        };
        let column_for = |block: &Block, boxes: Option<&[BoxArea]>| {
            if let Some(boxes) = boxes {
                return boxes[block.element].cell;
            }

            table_flow.block_cell(block).filter(|cell| {
                let (_, cell_width) = table_flow.cell_bounds(source, *cell, outer_width, 0);
                cell_width as f32 / f32::from(cell.columns) >= 2.5 * settings.font_size
            })
        };
        let captions_before_inline_notes = crate::table_layout::captions::Plan::new(
            source,
            &table_flow,
            styles,
            |block| column_for(block, publisher_boxes.as_deref()),
            &joined
                .iter()
                .map(|(&first, note)| first..note.end_index)
                .collect::<Vec<_>>(),
        );
        let order_before_inline_notes = captions_before_inline_notes.order();
        if let Some(float_plan) = float_plan {
            let has_multi_block_float = float_plan
                .floats
                .iter()
                .enumerate()
                .any(|(start, spec)| spec.is_some_and(|spec| spec.content_end > start + 1));
            if has_multi_block_float && (order_before_inline_notes.is_some() || source_order) {
                return Err(Box::new(crate::float_layout::TooManyFloats));
            }
            for (key, fragment) in note_inline::float_contents(source, styles, flow, float_plan)? {
                if joined.insert(key, fragment).is_some() {
                    return Err(Box::new(crate::float_layout::TooManyFloats));
                }
            }
        }
        let has_nested_cell_image_floats = float_plan.is_some_and(|plan| {
            plan.nested_images.iter().flatten().any(|spec| {
                spec.source_block
                    .and_then(|block| source.blocks.get(block))
                    .is_some_and(|block| {
                        block.table_cell.is_some()
                            || crate::float_layout::has_table_cell_ancestor(
                                source, styles, spec.owner,
                            )
                    })
            })
        });
        if order_before_inline_notes.is_none() && !source_order && float_plan.is_none() {
            for (key, fragment) in note_inline::run_ins(source, styles, flow, &joined)? {
                joined.entry(key).or_insert(fragment);
            }
            for (key, fragment) in note_inline::inline_display_runs(source, styles, flow, &joined)?
            {
                joined.entry(key).or_insert(fragment);
            }
        }
        if !source_order && (float_plan.is_none() || has_nested_cell_image_floats) {
            for (key, fragment) in note_inline::inline_table_runs(
                source,
                styles,
                flow,
                &table_flow,
                &joined,
                publisher_boxes.as_deref(),
                outer_width,
                settings,
            )? {
                joined.entry(key).or_insert(fragment);
            }
        }
        let captions = crate::table_layout::captions::Plan::new(
            source,
            &table_flow,
            styles,
            |block| column_for(block, publisher_boxes.as_deref()),
            &joined
                .iter()
                .map(|(&first, note)| first..note.end_index)
                .collect::<Vec<_>>(),
        );
        let mut floating_tables = float_plan
            .zip(publisher_boxes.as_deref())
            .map_or_else(Vec::new, |(plan, boxes)| {
                plan.tables
                    .resolve(source, styles, boxes, outer_width, &captions)
            })
            .into_iter()
            .peekable();
        let order = captions.order();
        let source_index = |slot| crate::table_layout::captions::source_index(order, slot);
        if let Some(borders) = &mut borders {
            for band in captions.bands() {
                borders.place_caption(band.table, band.bottom);
            }
        }
        let float_owners = float_plan.map(|plan| {
            let mut owners = vec![false; styles.len()];
            for spec in plan.floats.iter().flatten() {
                owners[spec.owner] = true;
            }
            // Decorated wrappers inside a float paint with the float, not as
            // page-wide blocks.
            for wrapper in plan.inner_wrappers.values().flatten() {
                owners[wrapper.owner] = true;
            }
            owners
        });
        let vertical_padding = crate::vertical_padding::layout_with_flow(
            source,
            styles,
            publisher_boxes.as_deref(),
            settings,
            &table_flow,
            order,
            float_owners.as_deref(),
        );
        let mut block_margins = crate::block_margins::before_blocks_with_float_owners(
            source,
            styles,
            publisher_boxes.as_deref(),
            settings,
            order,
            Some(&empty_margin_hosts),
            float_owners.as_deref(),
        );
        if let (Some(margins), Some(plan)) = (&mut block_margins, float_plan) {
            for spec in plan.floats.iter().enumerate().filter_map(|(start, spec)| {
                let spec = (*spec)?;
                (spec.content_end > start + 1 && spec.child_margin_after != 0.0).then_some(spec)
            }) {
                let Some(after_source) = (spec.content_end..source.blocks.len())
                    .find(|&index| !styles[source.blocks[index].element].flow.suppressed)
                else {
                    continue;
                };
                if let Some(next_slot) =
                    (0..source.blocks.len()).find(|&slot| source_index(slot) == after_source)
                    && let Some(space) = margins.get_mut(next_slot)
                {
                    // The last child and eligible plain-wrapper margins
                    // belong inside the floated box. The outer margin planner
                    // initially attached their collapsed value to the next
                    // source block, so remove the same value here.
                    space.before -= spec.child_margin_after;
                }
            }
        }
        let block_margin_slot_by_source = block_margins.as_ref().map(|spaces| {
            let mut slots = vec![0; source.blocks.len()];
            for slot in 0..spaces.len() {
                let source_block = source_index(slot);
                if let Some(mapped) = slots.get_mut(source_block) {
                    *mapped = slot;
                }
            }
            slots
        });
        let height_candidates = if settings.publisher_block_height {
            text_box_candidates(source, styles, |style| {
                matches!(
                    style.image_height,
                    Some(ImageLength::Pixels(_) | ImageLength::Physical(_))
                )
            })
        } else {
            Vec::new()
        };
        let empty_geometry = crate::publisher_breaks::plan_empty_geometry(source, styles, settings);
        let mut empty_fills = Vec::new();
        let mut empty_host_tops = HashMap::new();
        let mut empty_host_paints = HashMap::<usize, EmptyHostPaint>::new();
        chapter.float_geometry = floating_tables.peek().is_some()
            || float_plan.is_some_and(|plan| {
                plan.floats.iter().any(Option::is_some)
                    || plan.nested_images.iter().any(|images| !images.is_empty())
            });
        let mut float_flow = crate::float_layout::Flow::default();
        let mut float_fills = Vec::new();
        let bounds_for = |block: &Block, boxes: Option<&[BoxArea]>| {
            if let Some(boxes) = boxes {
                let area = boxes[block.element];
                return (area.x, area.width);
            }

            column_for(block, boxes).map_or((0, outer_width), |cell| {
                table_flow.cell_bounds(
                    source,
                    cell,
                    outer_width,
                    (settings.font_size * 0.22).round() as u32,
                )
            })
        };
        let gutter_for = |block: &Block, boxes: Option<&[BoxArea]>| {
            let inset = block.list_item.map_or(0.0, |item| {
                let (inherited, own) = group_insets.get(&item.group).copied().unwrap_or_default();
                inherited
                    + if styles[item.element].marker_position
                        == crate::list_marker::MarkerPosition::Outside
                    {
                        own
                    } else {
                        0.0
                    }
            });
            inset
                .round()
                .clamp(0.0, bounds_for(block, boxes).1 as f32 * 0.49) as u32
        };
        let has_always_active_horizontal_margins = styles.iter().any(|style| {
            style.user_horizontal_margin.iter().any(|enabled| *enabled)
                || style.base_horizontal_margin.iter().any(|enabled| *enabled)
        });
        let signed_margin_candidates = if settings.publisher_signed_horizontal_margins
            || has_always_active_horizontal_margins
        {
            crate::publisher_padding::horizontal_margins::signed_candidates(
                source,
                styles,
                settings,
                outer_width,
            )
        } else {
            Vec::new()
        };
        let fit_content_candidates = crate::publisher_padding::fit_content::candidates(
            source,
            styles,
            settings,
            outer_width,
        );
        // Share the bounded grayscale cache across distinct renderings. Duplicate icons
        // reuse one preview, while large later illustrations still receive space.
        let mut variants = HashSet::new();
        let mut image_boxes = 0;
        for source_block in source
            .blocks
            .iter()
            .filter(|block| !block.images.is_empty())
        {
            if styles[source_block.element].flow.suppressed {
                continue;
            }
            let block = flow.layout_block(source, source_block)?;
            let boxes = publisher_boxes.as_deref();
            let image_width = bounds_for(&block, boxes).1 - gutter_for(&block, boxes);
            for image in block.images.iter() {
                if image_boxes == MAX_IMAGE_BOXES {
                    break;
                }
                let style = &styles[image.element];
                variants.insert(
                    ImageSizing::new(
                        &image,
                        settings,
                        style,
                        !block.text.is_empty() && !style.image_full_line,
                        image_width,
                    )
                    .key(&image.original().href, None),
                );
                image_boxes += 1;
            }
        }
        // A joined image can use the note container's width instead of its
        // original paragraph's size or list gutter, producing a new variant.
        let joined_images = joined.values().map(|note| note.images.len()).sum::<usize>();
        let image_variants = (variants.len() + joined_images).min(MAX_DISTINCT_IMAGE_READS);
        let mut image_cache = HashMap::new();
        let mut math_baselines: HashMap<(String, u32), Option<f32>> = HashMap::new();
        let normal_gap = settings.font_size * 0.32;
        let mut trailing_gap = normal_gap;
        let mut row_flow = crate::table_layout::RowFlow::default();
        let mut positions = crate::table_borders::Positions::default();
        let mut caption_start = (0.0, 0);
        let mut caption_frames = Vec::new();
        let mut caption_fills = Vec::new();
        let mut inline_note_frames = Vec::new();
        let mut inline_note_fills = Vec::new();
        let mut table_alignment =
            table_vertical::Pass::new(&table_flow, source, styles, !source_order);
        let wrapper_backgrounds = publisher_boxes.as_ref().is_some_and(|boxes| {
            boxes.iter().zip(styles).any(|(area, style)| {
                area.sized_wrapper && style.flow.painted && style.background.is_some()
            })
        });
        let block_frames = (0..styles.len()).any(|idx| {
            crate::vertical_padding::block_strokes(source, styles, idx, &settings).is_some()
        });
        let mut fill_positions = (wrapper_backgrounds
            || block_frames
            || vertical_padding.is_some()
                && styles.iter().any(|s| {
                    s.background.is_some()
                        && s.vertical_padding
                            .iter()
                            .any(|v| v.pixels_with_settings(outer_width, &settings) > 0.)
                }))
        .then(|| Vec::with_capacity(source.blocks.len()));
        let mut fitted_padding_elements = HashSet::new();
        let mut last_cell = None;
        // Marker ownership is the LI, not whichever paragraph happens to be
        // first in canonical extraction. Prefer its first retained content;
        // if all children disappear, keep an empty marker strut at its old host.
        let mut marker_hosts = HashMap::new();
        let mut content_hosts = HashSet::new();
        for block in &source.blocks {
            let Some(item) = block.list_item else {
                continue;
            };
            if flow.ordinal(item).is_none() || styles[item.element].flow.suppressed {
                continue;
            }
            marker_hosts.entry(item.element).or_insert(block.key);
            if !content_hosts.contains(&item.element) && !styles[block.element].flow.suppressed {
                let input = flow.layout_block(source, block)?;
                if !input.text.is_empty() || !input.images.is_empty() {
                    marker_hosts.insert(item.element, block.key);
                    content_hosts.insert(item.element);
                }
            }
        }
        let has_inline_bidi = source.elements.iter().any(|element| {
            matches!(element.tag.as_str(), "bdi" | "bdo")
                || element.direction_hint.is_some() && !crate::source::is_block_tag(&element.tag)
        });
        let mut joined_until = 0;
        let mut floating_table = None;
        let virtual_allowed = RAW_ONLY_RENDER_ENABLED
            && RAW_LAYOUT_ENABLED
            && footnotes.is_none()
            && !source_order
            && source.table_cells.is_empty()
            && float_plan.is_none()
            && order.is_none();
        let mut virtual_blocks = source.raw_only_blocks.iter().peekable();
        for slot in 0..source.blocks.len() {
            let index = source_index(slot);
            let source_block = &source.blocks[index];
            while virtual_allowed
                && virtual_blocks
                    .peek()
                    .is_some_and(|block| block.key < source_block.key)
            {
                let virtual_block = virtual_blocks.next().expect("peeked virtual block");
                if let Some((paragraph, mut virtual_lines, bottom)) = virtual_raw_paragraph(
                    source,
                    virtual_block,
                    flow,
                    styles,
                    &mut context,
                    &mut fonts,
                    settings,
                    user_rules,
                    y,
                    outer_width,
                ) && lines.len().saturating_add(virtual_lines.len()) <= MAX_LINES
                {
                    y = bottom;
                    trailing_gap = 0.0;
                    lines.append(&mut virtual_lines);
                    chapter.paragraphs.push(paragraph);
                }
            }
            if index < joined_until {
                if let Some(points) = &mut fill_positions {
                    points.push((y, y));
                }
                continue;
            }
            let marker_host = source_block
                .list_item
                .is_some_and(|item| marker_hosts.get(&item.element) == Some(&source_block.key));
            let empty_host = empty_hosts.get(&source_block.key);
            if styles[source_block.element].flow.suppressed && !marker_host && empty_host.is_none()
            {
                if let Some(points) = &mut fill_positions {
                    points.push((y, y));
                }
                continue;
            }
            let projection = flow
                .view(source, source_block)
                .map_err(|error| error.to_string())?;
            let caption = captions.placement(index);
            let mut input = flow.layout_block(source, source_block)?;
            if let Some(host) = empty_host {
                input =
                    input.as_empty_host(host.last().expect("empty host chain is nonempty").element);
            }
            if let Some(caption) = caption
                && source.elements[input.element].anonymous
            {
                input.element = caption.element;
            }
            if has_inline_bidi && input.images.is_empty() {
                input.bidi_controls = crate::bidi_controls::for_text(
                    input.text,
                    &input.styled_text,
                    input.element,
                    &source.elements,
                    styles,
                )
                .unwrap_or_default();
            }
            input.first_letter = crate::book_style::pseudo::LetterRun::resolve(
                source_block,
                input.element,
                &projection,
                styles,
            );
            input.first_line = source_block.table_cell.is_none() && caption.is_none();
            let note = joined.remove(&index);
            let note_generated_decorations = note
                .as_ref()
                .map_or_else(Vec::new, |note| note.generated_decorations.clone());
            let note_block_breaks = note
                .as_ref()
                .map_or_else(Vec::new, |note| note.block_breaks.clone());
            let note_block_break_slots = note
                .as_ref()
                .map_or_else(Vec::new, |note| note.block_break_slots.clone());
            let note_layout = note.as_ref().map(|note| Arc::clone(&note.layout));
            let mut note_table = None;
            let note_typography;
            let note_locked_spacing;
            let (flattened, note_images) = match note.zip(note_layout.as_ref()) {
                Some((note, layout)) => {
                    joined_until = note.end_index;
                    note_table = note.table;
                    note_typography = note.generated;
                    note_locked_spacing = note.locked_spacing_ranges;
                    let mut fragment = input
                        .text_fragment(note.element, &layout.text, note.runs)
                        .with_joined_ruby(note.ruby)
                        .with_text_backgrounds(note.backgrounds);
                    fragment.source_text_node_ranges = layout.source_text_node_ranges.as_deref();
                    fragment.source_text_node_ranges_layout_aligned =
                        fragment.source_text_node_ranges.is_some();
                    fragment.generated = &note_typography;
                    fragment.locked_spacing_ranges = &note_locked_spacing;
                    (Some(fragment), note.images)
                }
                None => (None, Vec::new()),
            };
            let block = flattened.as_ref().unwrap_or(&input);
            let joined_text_only = note_layout.is_some()
                && note_table.is_none()
                && note_images.is_empty()
                && block.ruby.is_empty();
            let cell = if empty_host.is_some() {
                publisher_boxes
                    .as_deref()
                    .and_then(|boxes| boxes[block.element].cell)
                    .or_else(|| column_for(block, publisher_boxes.as_deref()))
            } else {
                column_for(block, publisher_boxes.as_deref())
            };
            // A compact inline table is laid out as one atomic inline item in
            // its host paragraph. Publisher box construction can also report
            // the table's first cell for that paragraph; using it as the
            // paragraph's available column constrains the table to its own
            // first track and rejects percentage or sparse-track layouts.
            let inline_table_host_cell = note_table
                .as_ref()
                .is_some_and(|table| cell.is_some_and(|cell| cell.table == table.key));
            let cell = if inline_table_host_cell { None } else { cell };
            let float = float_plan
                .filter(|_| floating_table.is_none())
                .and_then(|plan| plan.floats[index])
                .map(|spec| {
                    if !spec.shrink_to_fit {
                        return spec;
                    }
                    // A float with no width shrinks to its text (CSS
                    // shrink-to-fit): measure the joined text's widest line
                    // and narrow the float before it is placed.
                    let style = &styles[block.element];
                    let em = style.font_pixels(settings).floor() as u32;
                    let indent = LineIndent::resolve_with_settings(
                        style,
                        em,
                        spec.content_width,
                        settings,
                        0,
                    );
                    let natural = make_paragraph(
                        &mut context,
                        &mut fonts,
                        block,
                        None,
                        settings,
                        styles,
                        &[],
                        &[],
                        false,
                        indent,
                        &Default::default(),
                        None,
                    )
                    .calculate_content_widths()
                    .max;
                    // Pictures on their own lines widen it to the widest one.
                    let floor = spec.shrink_floor as f32;
                    let natural = if natural.is_finite() && natural > 0.0 {
                        // A picture beside text also brings the space between
                        // them, which the text-only measure cannot see.
                        let beside = if spec.shrink_inline_extra > 0 {
                            spec.shrink_inline_extra as f32 + (em as f32 * 0.5).ceil()
                        } else {
                            0.0
                        };
                        (natural.ceil() + 1.0 + beside).max(floor)
                    } else {
                        floor
                    };
                    if natural <= 0.0 {
                        return spec;
                    }
                    spec.narrowed(natural as u32)
                });
            let detached_pseudo_would_split_background = note_generated_decorations
                .iter()
                .filter_map(|decoration| decoration.block_text.as_ref())
                .any(|pseudo| {
                    block.text_backgrounds.iter().any(|background| {
                        pseudo.start < background.bytes.end && background.bytes.start < pseudo.end
                    })
                });
            // Ruby survives generated-text replacement when the replaced
            // bytes stay outside its base. projected_ruby below verifies that
            // each surviving base still maps to one contiguous layout range.
            let generated_pseudo_would_split_ruby =
                note_generated_decorations.iter().any(|decoration| {
                    let replaced = decoration.block_text.as_ref().unwrap_or(&decoration.range);
                    block.ruby.iter().any(|annotation| {
                        replaced.start < annotation.bytes.end
                            && annotation.bytes.start < replaced.end
                    })
                });
            let joined_float_decorations = float.is_some()
                && note_layout.is_some()
                && note_table.is_none()
                && note_images.is_empty()
                && block.images.is_empty()
                && !generated_pseudo_would_split_ruby
                && !detached_pseudo_would_split_background
                && cell.is_none();
            while table_alignment.ends_before(cell) {
                y = table_alignment.finish(
                    row_flow.end(y),
                    &mut chapter,
                    &mut lines,
                    fill_positions.as_deref_mut().unwrap_or_default(),
                    borders.as_ref(),
                    &mut positions,
                );
                // A finished nested table leaves its host table's rows open.
                if table_alignment.is_idle() {
                    row_flow = Default::default();
                }
            }
            if floating_tables
                .peek()
                .is_some_and(|table| table.start() == slot)
            {
                let table = floating_tables.next().unwrap();
                y = float_flow.leave_closed_boxes(slot, row_flow.end(y));
                row_flow = Default::default();
                let placement = table.place(
                    &float_flow,
                    publisher_boxes.as_deref_mut().unwrap(),
                    outer_width,
                    y,
                );
                y = placement.top;
                floating_table = Some((table.end(), placement));
            }
            let boxes = publisher_boxes.as_deref();
            let (natural_column, natural_width) = if inline_table_host_cell {
                (0, outer_width)
            } else if empty_host.is_some()
                && let Some(boxes) = boxes
            {
                let area = boxes[block.element];
                (area.x, area.width)
            } else {
                bounds_for(block, boxes)
            };
            if let Some(plan) = float_plan.filter(|_| floating_table.is_none()) {
                use crate::float_layout::{Clear, simple_box};
                y = float_flow.leave_closed_boxes(slot, y);
                let style = &styles[block.element];
                let separate = cell.is_some()
                    || source_block.table_cell.is_some()
                    || block.list_item.is_some()
                    || !block.images.is_empty()
                    || !block.ruby.is_empty()
                    || float.is_none() && style.background.is_some()
                    || !crate::float_layout::wraps_beside_floats(style, outer_width, settings);
                if float.is_none() {
                    let clear = if separate {
                        Clear::BOTH
                    } else {
                        plan.clears[index]
                    };
                    y = float_flow.clear(clear, y);
                }
            }
            let mut padding = vertical_padding
                .as_ref()
                .map_or_else(Default::default, |g| g[slot]);
            let margin_space = block_margins
                .as_ref()
                .map_or_else(Default::default, |g| g[slot]);
            let mut empty_host_geometry = Vec::new();
            let manual_empty_host = empty_host.is_some()
                && input.text.is_empty()
                && input.images.is_empty()
                && input.ruby.is_empty();
            if manual_empty_host {
                let vertical_limit = (settings.text_height() / 2).max(1);
                let margin_limit = (settings.text_height() as f32 / 2.0).max(1.0);
                let mut before = 0_u32;
                let mut after = 0_u32;
                for host in empty_host.expect("manual host has a host chain") {
                    let style = &styles[host.element];
                    let host_width = publisher_boxes
                        .as_deref()
                        .map_or(outer_width, |boxes| boxes[host.element].outer_width);
                    let mut borders = [0_u32; 4];
                    if let Some(edges) = &style.borders {
                        for (index, border) in edges.iter().enumerate() {
                            if !matches!(
                                border.pattern,
                                crate::book_style::borders::Pattern::None
                                    | crate::book_style::borders::Pattern::Hidden
                            ) {
                                borders[index] = border
                                    .width
                                    .box_pixels_with_settings(host_width, &settings)
                                    .round()
                                    .clamp(0.0, outer_width as f32)
                                    as u32;
                            }
                        }
                    }
                    let vertical = style.vertical_padding.map(|edge| {
                        edge.box_pixels_with_settings(host_width, &settings)
                            .round()
                            .clamp(0.0, vertical_limit as f32) as u32
                    });
                    let empty_line = source.elements[host.element].is_reader_fb2_empty_line();
                    let empty_line_height = if empty_line {
                        style
                            .font_pixels(settings)
                            .ceil()
                            .clamp(0.0, vertical_limit as f32) as u32
                    } else {
                        0
                    };
                    let table_cell =
                        matches!(source.elements[host.element].tag.as_str(), "td" | "th");
                    let top = vertical[0]
                        .saturating_add(if table_cell { 0 } else { borders[0] })
                        .max(empty_line_height)
                        .min(vertical_limit);
                    let bottom = vertical[1]
                        .saturating_add(if table_cell { 0 } else { borders[2] })
                        .min(vertical_limit);
                    if host.starts {
                        before = before.saturating_add(top);
                    }
                    if host.ends {
                        after = after.saturating_add(bottom);
                    }
                    let (top_margin, bottom_margin) =
                        if table_cell || settings.block_margins == crate::BlockMarginMode::Ignore {
                            (0.0, 0.0)
                        } else {
                            (
                                style.vertical_margin[0]
                                    .box_pixels_with_settings(host_width, &settings)
                                    .clamp(-margin_limit, margin_limit),
                                style.vertical_margin[1]
                                    .box_pixels_with_settings(host_width, &settings)
                                    .clamp(-margin_limit, margin_limit),
                            )
                        };
                    let top_margin = if host.starts { top_margin } else { 0.0 };
                    let bottom_margin = if host.ends { bottom_margin } else { 0.0 };
                    empty_host_geometry.push(EmptyHostGeometry {
                        element: host.element,
                        before: top,
                        after: bottom,
                        margin_before: top_margin,
                        margin_after: bottom_margin,
                        borders,
                        starts: host.starts,
                        ends: host.ends,
                    });
                }
                padding = crate::vertical_padding::Space {
                    before,
                    after,
                    own: [0; 2],
                    ..Default::default()
                };
            }
            let last = slot.max(joined_until.saturating_sub(1));
            let gap = if caption.is_some()
                || block_margins
                    .as_ref()
                    .is_some_and(|spaces| spaces[last].suppress_gap_after)
            {
                0.0
            } else {
                normal_gap
            };
            if float.is_none() && floating_table.is_none() {
                trailing_gap = gap;
            }
            let child_margin_before = float.map_or(0.0, |spec| {
                if spec.content_end > index + 1 {
                    spec.child_margin_before
                } else {
                    0.0
                }
            });
            let margin = (margin_space.before - child_margin_before)
                .max(-(settings.text_height() as f32) / 2.0);
            if padding.before_grid > 0 {
                y = row_flow.end(y) + padding.before_grid as f32;
            }
            if margin > 0.0 && cell.is_some() {
                y = row_flow.end(y) + margin;
            } else if margin < 0.0 && cell.is_some_and(|cell| row_flow.is_same_cell(cell)) {
                // A signed collapsed margin between blocks in one table cell
                // may overlap the previous box, while RowFlow still retains
                // the previous maximum for the row's final height.
                let floor = lines.last().map_or(0.0, |line| line.top + 1.0);
                let floor = chapter.paragraphs.last().map_or(floor, |p| floor.max(p.y));
                y = (row_flow.end(y) + margin).max(floor);
            }
            // The top of the row a newly opened nested grid sits in; the
            // vertical alignment pass measures its host cell from there.
            let mut host_top = None;
            y = match cell {
                Some(cell) => {
                    let path = table_flow.cell_path(source, cell);
                    let opened = row_flow.opening(&path);
                    if opened.is_empty() {
                        padding.before += padding.host_before;
                        row_flow.enter_path(&path, y, 0.0)
                    } else {
                        // Host cells entered here for the first time draw
                        // their top border above the nested grid.
                        let border: f32 = opened
                            .iter()
                            .filter(|host| Some(**host) != last_cell)
                            .filter_map(|host| {
                                let borders = borders.as_ref()?;
                                borders
                                    .cells
                                    .contains_key(host)
                                    .then(|| borders.vertical(*host).0 as f32)
                            })
                            .sum();
                        let lead = border + padding.host_before as f32;
                        let top = row_flow.enter_path(&path, y, lead);
                        host_top = Some(top - lead);
                        top
                    }
                }
                None => {
                    padding.before += padding.host_before;
                    row_flow.enter(None, y)
                }
            };
            if margin != 0.0 && cell.is_none() {
                // A large negative margin may overlap its previous box, but
                // cannot reverse the layout's line and paragraph origins.
                let floor = lines.last().map_or(0.0, |line| line.top + 1.0);
                let floor = chapter.paragraphs.last().map_or(floor, |p| floor.max(p.y));
                y = (y + margin).max(if margin < 0.0 { floor } else { 0.0 });
            }
            if let Some(run) = empty_geometry
                .as_ref()
                .and_then(|runs| runs[index].as_ref())
                && cell.is_none()
                && float.is_none()
                && float_flow.finish(y) <= y
            {
                let (after, positioned) =
                    run.place(block.element, y, outer_width, &mut empty_fills);
                y = after;
                chapter.physical_break_runs.push(positioned);
            }
            let start_of_cell = y;
            let caption_decoration = caption.map(|caption| {
                crate::table_layout::captions::Decoration::new(
                    caption,
                    &styles[caption.element],
                    publisher_boxes.as_deref(),
                    borders.as_ref(),
                    settings,
                )
            });
            if let (Some(caption), Some(decoration)) = (caption, &caption_decoration)
                && caption.first
            {
                let [stroke, inset] = decoration.leading(caption);
                y += stroke;
                caption_start = (y, lines.len());
                y += inset;
            }
            let decorated = cell.and_then(|cell| Some((cell, borders.as_ref()?.cells.get(&cell)?)));
            if let Some((c, _)) = decorated
                && Some(c) != last_cell
            {
                y += borders.as_ref().unwrap().vertical(c).0 as f32;
            }
            last_cell = cell;
            y += padding.before as f32;
            let padded_lines = lines.len();
            let flow_y = y;
            if let Some(cell) = cell {
                table_alignment.begin(
                    cell,
                    &chapter,
                    lines.len(),
                    fill_positions.as_ref().map_or(0, Vec::len),
                    start_of_cell,
                    flow_y,
                    padding.before_grid > 0,
                    host_top,
                );
            }
            let mut float_outer_origin = None;
            let (column_x, column_width) = if let Some(spec) = float {
                let clear = float_plan.unwrap().clears[index];
                // A float inside an indented container (a blockquote) floats
                // within that container's box.
                let (container_x, container_width) = source.elements[spec.owner]
                    .parent
                    .and_then(|parent| publisher_boxes.as_ref().map(|boxes| boxes[parent]))
                    .filter(|area| area.x + area.width <= outer_width && area.width > 0)
                    .map_or((0, outer_width), |area| (area.x, area.width));
                let (x, top) =
                    float_flow.place_within(spec, clear, container_x, container_width, y);
                float_outer_origin = Some((x, top));
                let owner_content_left = spec.edges.content_left(x);
                let owner_content_top = top
                    + spec.edges.margin[0] as f32
                    + spec.edges.inset(0) as f32
                    + spec.child_margin_before;
                let wrappers = float_plan
                    .and_then(|plan| plan.inner_wrappers.get(&index))
                    .map_or(&[][..], Vec::as_slice);
                let mut content_left = owner_content_left;
                y = owner_content_top;
                for wrapper in wrappers {
                    y += wrapper.edges.inset(0) as f32 + wrapper.child_margin_before;
                    content_left = wrapper.edges.content_left(content_left);
                }
                (content_left, spec.content_width)
            } else {
                (natural_column, natural_width)
            };
            let gutter = if note_layout.is_some() {
                0
            } else {
                gutter_for(block, boxes)
            };
            let image_width = column_width - gutter;
            let marker = block
                .list_item
                .filter(|item| {
                    note_layout.is_none() && marker_hosts.get(&item.element) == Some(&block.key)
                })
                .and_then(|item| {
                    let style = &styles[item.element];
                    let size = style.font_pixels(settings);
                    Some((style.marker.label(flow.ordinal(item)?)?, style, size))
                });
            let literal = marker.as_ref().and_then(|(label, style, size)| {
                let prefix = crate::list_marker::authored_prefix(&block.text, label)?;
                Some(
                    marker_layout(&mut context, &mut fonts, prefix, style, settings, *size)
                        .full_width(),
                )
            });
            let mut inline_marker_layout = None;
            let inline_marker = marker.as_ref().and_then(|(label, style, size)| {
                if style.marker_position != crate::list_marker::MarkerPosition::Inside
                    || literal.is_some()
                {
                    return None;
                }
                let separation = (size * 0.25).min(column_width as f32 * 0.1);
                let maximum = (column_width as f32 * 0.49).max(1.0);
                let is_shape = matches!(
                    style.marker,
                    crate::list_marker::MarkerKind::Disc
                        | crate::list_marker::MarkerKind::Circle
                        | crate::list_marker::MarkerKind::Square
                );
                let marker_width = if is_shape {
                    (size * 0.31).round().clamp(1.0, maximum)
                } else {
                    let mut layout =
                        marker_layout(&mut context, &mut fonts, label, style, settings, *size);
                    let text_width = (maximum - separation).max(1.0);
                    if layout.width() > text_width {
                        let scaled = size * text_width / layout.width();
                        layout = marker_layout(
                            &mut context,
                            &mut fonts,
                            label,
                            style,
                            settings,
                            scaled.max(1.0),
                        );
                    }
                    let width = layout.width();
                    inline_marker_layout = Some(layout);
                    width
                };
                Some(parley::InlineBox {
                    id: INLINE_LIST_MARKER_ID,
                    index: 0,
                    kind: parley::InlineBoxKind::InFlow,
                    width: (marker_width + separation).min(maximum),
                    height: *size,
                    baseline: None,
                    vertical_align: parley::VerticalAlign::BASELINE,
                })
            });
            let hanging = if marker.as_ref().is_some_and(|(_, style, _)| {
                style.marker_position == crate::list_marker::MarkerPosition::Outside
            }) {
                literal.unwrap_or(0.0).round().clamp(0.0, gutter as f32) as u32
            } else {
                0
            };
            let width = column_width - gutter + hanging;
            let block_y = y;
            let mut fitted_extent = None;
            // A fitted (fit-content) box paints its own frame and insets; the shared
            // vertical space must not count its own border or padding a second time.
            let mut fitted_block = false;
            let mut rtl = matches!(styles[block.element].direction, parley::BaseDirection::Rtl);
            let mut marker_baseline = None;
            let mut float_height = 0.0_f32;
            let first_image = chapter.illustrations.len();
            let nested_specs = float_plan
                .and_then(|plan| plan.nested_images.get(index))
                .map_or(&[][..], Vec::as_slice);
            let mut nested_float_flow = crate::float_layout::Flow::default();
            let mut nested_float_fills = Vec::new();
            let mut nested_illustrations = Vec::new();
            let mut nested_float_pending = Vec::new();
            let mut nested_raster_float_images = Vec::new();
            let original_images = note_layout.is_none().then(|| {
                input
                    .images
                    .iter()
                    .map(|image| (source_block.key, image, None, None))
            });
            let image_count = original_images
                .as_ref()
                .map_or(note_images.len(), |_| input.images.len());
            let available = MAX_IMAGE_BOXES.saturating_sub(first_image).min(image_count);
            let mut inline_boxes = Vec::with_capacity(available);
            let mut inline_image_boxes = Vec::with_capacity(available);
            let mut table_images = Vec::with_capacity(available);
            if let Some(marker) = inline_marker.clone() {
                inline_boxes.push(marker);
            }
            for (owner, image, background, table_cell) in note_images
                .into_iter()
                .chain(original_images.into_iter().flatten())
                .take(available)
            {
                let inline = !block.text.is_empty();
                let style = &styles[image.element];
                let nested_float = nested_specs
                    .iter()
                    .copied()
                    .find(|spec| spec.owner == image.element)
                    .or_else(|| {
                        note_layout.as_ref().and_then(|_| {
                            float_plan.and_then(|plan| {
                                plan.nested_images
                                    .iter()
                                    .flatten()
                                    .copied()
                                    .find(|spec| spec.owner == image.element)
                            })
                        })
                    });
                let full_line = nested_float.is_none()
                    && (float.is_some_and(|spec| spec.owner == image.element)
                        || style.image_full_line
                        || style.display == crate::book_style::flow::Display::Block
                        || image.display_block);
                let sizing = if let Some(spec) = float.filter(|spec| spec.owner == image.element) {
                    ImageSizing::new_with_float_width(
                        &image,
                        settings,
                        style,
                        inline && !full_line,
                        image_width,
                        spec.content_width,
                        spec.edges,
                        spec.percentage_height,
                    )
                } else if let Some(spec) = nested_float {
                    ImageSizing::new_with_float_width(
                        &image,
                        settings,
                        style,
                        false,
                        image_width,
                        spec.content_width,
                        spec.edges,
                        spec.percentage_height,
                    )
                } else {
                    // A percentage width resolves against the box that holds the
                    // picture (a figure or div sized by the book), as in CSS.
                    let container = if matches!(style.image_width, Some(ImageLength::Fraction(_)))
                        || matches!(style.image_max_width, Some(ImageLength::Fraction(_)))
                    {
                        image_container_width(source, styles, image.element, block, image_width, settings)
                    } else {
                        image_width
                    };
                    // A picture alone in a padded block (a title page) fits
                    // the page together with that padding, as in CREngine;
                    // scaled to the bare page height it moved to the next
                    // page and left this one blank.
                    let reserve = if block.text.is_empty() {
                        (padding.before + padding.after).min(settings.text_height() / 4)
                    } else {
                        0
                    };
                    let sizing_settings = Settings {
                        height: settings.height.saturating_sub(reserve),
                        ..settings
                    };
                    ImageSizing::new(
                        &image,
                        sizing_settings,
                        style,
                        inline && !full_line,
                        container,
                    )
                };
                let image_kind = if full_line {
                    parley::InlineBoxKind::Block
                } else {
                    parley::InlineBoxKind::InFlow
                };
                let vertical_align = if full_line {
                    parley::VerticalAlign::TOP
                } else {
                    style.image_align
                };
                let math_size = style.font_pixels(settings);
                let mut key = sizing.key(&image.original().href, background);
                if image.mathml.is_some() {
                    key.math_font_size = Some(math_size.to_bits());
                }
                let fallback_preview = || (None, Arc::clone(&fallback), fallback.dimensions());
                let (path, pixels, display) = if let Some(cached) = image_cache.get(&key) {
                    Clone::clone(cached)
                } else if image_cache.len() < image_variants {
                    let share = image_budget / (image_variants - image_cache.len());
                    let result = match load_image(
                        book, href, &image, settings, sizing, math_size, math_font, share,
                        background,
                    ) {
                        Some((path, pixels, display)) => {
                            image_budget -= pixels.as_raw().len();
                            (Some(path), Arc::new(pixels), display)
                        }
                        None => fallback_preview(),
                    };
                    image_cache.insert(key, result.clone());
                    result
                } else {
                    fallback_preview()
                };
                let illustration_index = chapter.illustrations.len();
                if note_table.is_some() {
                    table_images.push(inline_blocks::note_table::Image {
                        cell: table_cell,
                        id: illustration_index as u64,
                        element: image.element,
                        offset: image.offset,
                        display,
                        nested_float: nested_float.map(|spec| inline_blocks::NestedRasterFloat {
                            source_offset: image.offset,
                            element: image.element,
                            illustration: illustration_index,
                            display,
                            spec,
                            clear: crate::float_layout::nested_image_clear(
                                source,
                                styles,
                                image.original(),
                                source_block,
                            ),
                        }),
                        space_after: image.space_after,
                        kind: image_kind.clone(),
                        vertical_align: vertical_align.clone(),
                    });
                }
                if inline && nested_float.is_none() {
                    // An inline formula sits on the text baseline at its own
                    // baseline, so its depth hangs below the line.
                    let baseline = image
                        .mathml
                        .as_ref()
                        .filter(|_| !full_line)
                        .and_then(|markup| {
                            *math_baselines
                                .entry((markup.clone(), math_size.to_bits()))
                                .or_insert_with(|| {
                                    crate::mathml::baseline_fraction(markup, math_size, math_font)
                                })
                        })
                        .map(|fraction| display.1 as f32 * fraction);
                    let item = parley::InlineBox {
                        id: illustration_index as u64,
                        index: image.offset,
                        kind: image_kind.clone(),
                        width: (display.0 as f32
                            + if image.space_after && !full_line {
                                settings.font_size * 0.25
                            } else {
                                0.0
                            })
                        .min(width as f32),
                        height: display.1 as f32,
                        baseline,
                        vertical_align,
                    };
                    inline_boxes.push(item.clone());
                    inline_image_boxes.push(inline_blocks::InlineImageBox {
                        source_offset: image.offset,
                        element: image.element,
                        illustration: illustration_index,
                        item,
                    });
                }
                chapter.illustrations.push(Illustration {
                    block: owner,
                    source_index: image.source_index,
                    mathml: image.mathml.is_some(),
                    display_math: image.mathml.is_some() && image.display_block,
                    painted: image.painted,
                    full_line,
                    path,
                    link: image.link.clone(),
                    label: image.label.clone(),
                    x: None,
                    y: 0.0,
                    render_line: None,
                    pixels,
                    display,
                });
                if let Some(spec) = nested_float
                    && note_layout.is_none()
                {
                    let illustration_index = chapter.illustrations.len() - 1;
                    let clear = crate::float_layout::nested_image_clear(
                        source,
                        styles,
                        image.original(),
                        source_block,
                    );
                    // Defer every nested raster float so its placement can be
                    // interleaved with nested text-float anchors in source order.
                    nested_float_pending.push((spec, image.offset, illustration_index, clear));
                    nested_raster_float_images.push(inline_blocks::NestedRasterFloat {
                        source_offset: image.offset,
                        element: image.element,
                        illustration: illustration_index,
                        display,
                        spec,
                        clear,
                    });
                }
                if float.is_some() {
                    float_height = float_height.max(display.1 as f32);
                }
            }
            let mut negative_margin_shifts = Vec::new();
            let mut cumulative_negative_margin = 0.0_f32;
            let negative_margin_limit = (settings.text_height() as f32 / 2.0).max(1.0);
            for (index, &separator) in note_block_breaks.iter().enumerate() {
                let Some(id) = inline_blocks::float_block_gap_id(index) else {
                    return Err(Box::new(crate::float_layout::TooManyFloats));
                };
                let block_gap = note_block_break_slots
                    .get(index)
                    .and_then(|&(previous, next)| {
                        let margins = block_margins.as_ref()?;
                        let slots = block_margin_slot_by_source.as_ref()?;
                        let previous = margins.get(*slots.get(previous)?)?;
                        let next = margins.get(*slots.get(next)?)?;
                        (previous.suppress_gap_after || next.before != 0.0).then_some(next.before)
                    })
                    .unwrap_or(normal_gap);
                if block_gap < 0.0 {
                    cumulative_negative_margin =
                        (cumulative_negative_margin + block_gap).max(-negative_margin_limit);
                    // Parley inline boxes cannot have negative heights. Keep
                    // its spacer nonnegative and shift following source lines
                    // by the bounded signed margin instead.
                    negative_margin_shifts
                        .push((separator.saturating_add(1), cumulative_negative_margin));
                }
                inline_boxes.push(parley::InlineBox {
                    id,
                    index: separator,
                    kind: parley::InlineBoxKind::InFlow,
                    width: 0.0,
                    height: block_gap.max(0.0),
                    baseline: Some(0.0),
                    vertical_align: parley::VerticalAlign::BASELINE,
                });
            }
            let source_margin_shift_at = |offset: usize| {
                negative_margin_shifts
                    .iter()
                    .rev()
                    .find(|(start, _)| *start <= offset)
                    .map_or(0.0, |(_, shift)| *shift)
            };
            if !block.text.is_empty() || empty_host.is_some() || inline_marker.is_some() {
                let style = &styles[block.element];
                let publication_box = if float.is_none() {
                    publisher_boxes.as_ref().map(|boxes| boxes[block.element])
                } else {
                    None
                };
                let (text_x, text_width, indent_base) =
                    publication_box
                        .as_ref()
                        .map_or((column_x, width, image_width), |area| {
                            let (x, expanded) = area.paragraph_bounds_for_text_with_settings(
                                style.direction,
                                block.text,
                                style,
                                &settings,
                            );
                            (
                                x,
                                width + expanded - area.width,
                                area.outer_width.saturating_sub(gutter),
                            )
                        });
                let mut contour = if float.is_some() {
                    nested_float_flow.contour(0.0, width, settings.font_size * 4.0)
                } else if floating_table.is_none() {
                    float_flow.contour_within(y, text_x, text_width, settings.font_size * 4.0)
                } else {
                    None
                };
                let (placed_box, fitted) = if float.is_some() || contour.is_some() {
                    (None, None)
                } else if fit_content_candidates.get(block.element)
                    == Some(&TextBoxCandidate::Simple)
                {
                    // CREngine measures intrinsic percentage indents against one em.
                    let em = style.font_pixels(settings).floor() as u32;
                    let indent =
                        LineIndent::resolve_with_settings(style, em, column_width, settings, 0);
                    let intrinsic = make_paragraph(
                        &mut context,
                        &mut fonts,
                        block,
                        None,
                        settings,
                        styles,
                        &[],
                        &[],
                        false,
                        indent,
                        &Default::default(),
                        None,
                    )
                    .calculate_content_widths()
                    .max;
                    let (parent_x, parent_width) = source.elements[block.element]
                        .parent
                        .and_then(|index| publisher_boxes.as_ref().map(|boxes| boxes[index]))
                        .map_or((0, outer_width), |area| (area.x, area.width));
                    let fitted = crate::publisher_padding::fit_content::inset(
                        parent_x,
                        parent_width,
                        style,
                        settings,
                        crate::publisher_padding::paragraph_is_rtl(style.direction, block.text),
                        intrinsic,
                    );
                    (fitted.map(|area| (area.left, area.width)), fitted)
                } else if signed_margin_candidates.get(block.element)
                    == Some(&TextBoxCandidate::Simple)
                {
                    (
                        crate::publisher_padding::horizontal_margins::signed_inset(
                            column_x,
                            column_width,
                            style,
                            settings,
                            crate::publisher_padding::paragraph_is_rtl(style.direction, block.text),
                        ),
                        None,
                    )
                } else {
                    (None, None)
                };
                let fitted_with_padding = fitted.filter(|area| area.vertical_padding != [0; 2]);
                fitted_block = fitted.is_some();
                if fitted_block {
                    fitted_padding_elements.insert(block.element);
                }
                let (text_x, text_width, indent_base) = if let Some(area) = fitted {
                    y += area.vertical_insets()[0] as f32;
                    // `own` holds this box's padding and border share of the space.
                    y -= padding.own[0] as f32;
                    (area.text_left as f32, area.text_width, area.width)
                } else {
                    placed_box.map_or((text_x as f32, text_width, indent_base), |(left, width)| {
                        (left as f32, width, width)
                    })
                };
                let cjk_grid = if style.cjk_tailored && contour.is_none() && block.images.is_empty()
                {
                    cjk_width::grid(
                        text_width,
                        style.font_pixels(settings),
                        settings.cjk_width_percent,
                    )
                } else {
                    None
                };
                let (text_x, text_width, unit) = cjk_grid
                    .map_or((text_x, text_width, None), |(left, width, unit)| {
                        (text_x + left as f32, width, Some(unit))
                    });
                let mut indent = LineIndent::with_grid_settings(
                    style,
                    indent_base,
                    text_width,
                    settings,
                    hanging,
                    unit,
                );
                // A negative indent inside a table cell can use the cell's
                // leading padding. A range override preserves the authored
                // first-line outdent instead of converting it to a hanging
                // continuation indent at the page edge.
                let cell_indent_ranges = if !style.text_indent.hanging
                    && style.padding.iter().all(|edge| edge.is_zero())
                    && style.vertical_padding.iter().all(|edge| edge.is_zero())
                    && style.borders.is_none()
                    && !block.text.is_empty()
                    && let Some(cell_style) = cell
                        .and_then(|cell| {
                            borders
                                .as_ref()
                                .and_then(|borders| {
                                    borders.cells.get(&cell).map(|border| border.element)
                                })
                                .or_else(|| {
                                    table_flow.cells().iter().find_map(|(element, owner)| {
                                        (*owner == cell).then_some(*element)
                                    })
                                })
                        })
                        .map(|element| &styles[element])
                {
                    let requested = style
                        .text_indent
                        .box_pixels_with_settings(indent_base, &settings);
                    if requested < 0.0 && requested.is_finite() {
                        let rtl = crate::publisher_padding::paragraph_is_rtl(
                            cell_style.direction,
                            block.text,
                        );
                        let leading_padding = cell_style.padding[usize::from(rtl)]
                            .box_pixels_with_settings(indent_base, &settings)
                            .max(0.0);
                        let owner_indent = cell_style
                            .text_indent
                            .box_pixels_with_settings(indent_base, &settings);
                        let budget = (leading_padding + owner_indent.min(0.0)).max(0.0);
                        let line_limit = (text_width as f32
                            - settings.font_size.min(text_width as f32 / 2.0))
                        .max(0.0);
                        let amount = -(-requested).min(budget).min(line_limit);
                        if amount < 0.0 {
                            block
                                .styled_text
                                .iter()
                                .map(|run| IndentRange {
                                    range: run.bytes.clone(),
                                    amount,
                                    left_inset: 0.0,
                                    right_inset: 0.0,
                                    options: parley::IndentOptions::default(),
                                })
                                .collect()
                        } else {
                            Vec::new()
                        }
                    } else {
                        Vec::new()
                    }
                } else {
                    Vec::new()
                };
                // A joined multi-block float gives each of its paragraphs
                // that paragraph's own first-line indent.
                let cell_indent_ranges = if cell_indent_ranges.is_empty()
                    && float.is_some()
                    && !note_block_breaks.is_empty()
                    && note_block_breaks.len() == note_block_break_slots.len()
                    && !style.text_indent.hanging
                {
                    joined_float_indent_ranges(
                        block,
                        source,
                        styles,
                        index,
                        &note_block_breaks,
                        &note_block_break_slots,
                        indent_base,
                        &settings,
                    )
                } else {
                    cell_indent_ranges
                };
                if !cell_indent_ranges.is_empty() {
                    // The mapped signed range owns first and continuation
                    // line behavior for this paragraph. Clear the generic
                    // negative-indent fallback so it cannot shift continuations.
                    indent = LineIndent::default();
                }
                let float_ancestor =
                    crate::float_layout::has_text_float_ancestor(source, styles, block.element);
                // A floated span in an ordinary paragraph (a cast list's role,
                // a verse line number) floats inside it, as in KOReader.
                // Its floats are found in the paragraph itself (as in a
                // table cell), so it has no generated-edge bounds.
                let floated_inline_text = !float_ancestor
                    && settings.float_mode != crate::FloatMode::Ignore
                    && block.generated.is_empty()
                    && has_floated_inline_text(block, source, styles);
                let nested_text_float_bounds = float_ancestor
                    .then(|| {
                        inline_blocks::nested_text_float_source_bounds(
                            block,
                            source,
                            styles,
                            &note_block_breaks,
                        )
                    })
                    .flatten();
                let nested_text_float = (nested_text_float_bounds.is_some() || floated_inline_text)
                    && inline_marker.is_none()
                    && gutter == 0
                    && hanging == 0
                    && text_width == column_width
                    && (indent.amount == 0.0 || floated_inline_text)
                    && indent.common == 0;
                if !nested_float_pending.is_empty() {
                    // Floats in ordinary inline blocks are scoped to this
                    // source block; floats inside a floated owner may span its
                    // full content range.
                    let float_content_end =
                        float.map_or_else(|| index.saturating_add(1), |spec| spec.content_end);
                    nested_float_pending.sort_by_key(|(spec, offset, _, _)| {
                        (spec.source_block.unwrap_or(index), *offset)
                    });
                    let mut pending_positions = Vec::with_capacity(nested_float_pending.len());
                    for (spec, offset, _, _) in &nested_float_pending {
                        let Some(source_block) = spec.source_block else {
                            return Err(Box::new(crate::float_layout::TooManyFloats));
                        };
                        if source_block < index || source_block >= float_content_end {
                            return Err(Box::new(crate::float_layout::TooManyFloats));
                        }
                        pending_positions.push((source_block, *offset));
                    }
                    if pending_positions.windows(2).any(|pair| pair[0] > pair[1]) {
                        return Err(Box::new(crate::float_layout::TooManyFloats));
                    }
                }
                let mut inline_generated = if empty_host.is_none() && !block.pseudo_edges.is_empty()
                {
                    inline_blocks::generated::Plan::compose_with_nested_text_floats(
                        block,
                        &projection,
                        styles,
                        source,
                        nested_text_float_bounds.as_deref().unwrap_or(&[]),
                    )
                    .ok()
                    .flatten()
                } else {
                    None
                };
                let mut plan = None;
                if (settings.inline_block_mode != crate::InlineBlockMode::Ignore
                    || inline_blocks::has_inline_wrapper_box(block, source, styles)
                    || nested_text_float)
                    && !(joined_float_decorations && !note_generated_decorations.is_empty())
                    && (note_layout.is_none() || joined_text_only && block.generated.is_empty())
                    && cell.is_none()
                    && (float.is_none() || nested_text_float)
                    && contour.is_none()
                    && !style.preformatted_spaces
                {
                    // Text beside a nested block (a contents entry holding its
                    // sub-entries) is an anonymous block; its floats are found
                    // under the anonymous block's parent, which it inherits from.
                    let anonymous_host = (floated_inline_text && nested_text_float)
                        .then(|| &source.elements[block.element])
                        .filter(|node| node.anonymous)
                        .and_then(|node| node.parent)
                        .map(|parent| {
                            let mut host = block.clone();
                            host.element = parent;
                            host
                        });
                    plan = inline_blocks::plan(
                        &mut context,
                        &mut fonts,
                        anonymous_host.as_ref().unwrap_or(block),
                        source,
                        styles,
                        text_width - indent.common,
                        settings,
                        user_rules,
                        remaining_inline_boxes.saturating_sub(if inline_marker.is_some() {
                            1
                        } else {
                            0
                        }),
                        &inline_boxes,
                        &note_block_breaks,
                        &note_block_break_slots,
                        &inline_image_boxes,
                        &nested_raster_float_images,
                        inline_generated.as_ref(),
                        &mut [],
                        floated_inline_text && nested_text_float,
                    );
                }

                let mut nested_text_float_positions = Vec::new();
                if plan
                    .as_ref()
                    .is_some_and(|boxed| !boxed.float_anchors.is_empty())
                    && !nested_text_float
                {
                    plan = None;
                }
                if plan.as_ref().is_some_and(|boxed| {
                    boxed.text.boxes.iter().any(|child| {
                        nested_float_pending
                            .iter()
                            .any(|(_, offset, illustration, _)| {
                                child.source.start <= *offset
                                    && *offset <= child.source.end
                                    && !boxed.owns_nested_raster(*illustration)
                            })
                    })
                }) {
                    // A raster float owned by the nested text box needs its
                    // own child-local flow. Keep the text child on fallback.
                    plan = None;
                }
                let nested_anchors_projectable = if let Some(boxed) = plan
                    .as_ref()
                    .filter(|boxed| !boxed.float_anchors.is_empty())
                {
                    match inline_blocks::projected_ruby(block, &boxed.text) {
                        Some(annotations) => {
                            let mut preview_block = block.text_fragment(
                                block.element,
                                &boxed.text.text,
                                boxed.runs.clone(),
                            );
                            preview_block.generated = &boxed.typography;
                            preview_block = preview_block.with_joined_ruby(annotations);
                            preview_block.first_letter =
                                block.first_letter.as_ref().and_then(|run| {
                                    boxed.text.layout_covering_span(&run.bytes).map(|bytes| {
                                        crate::book_style::pseudo::LetterRun {
                                            bytes,
                                            ..run.clone()
                                        }
                                    })
                                });
                            let (preview, _) = layout_with_images(
                                &mut context,
                                &mut fonts,
                                &preview_block,
                                text_width - indent.common,
                                settings,
                                styles,
                                &boxed.items,
                                indent,
                                user_rules,
                                contour,
                            );
                            boxed.float_anchors.iter().all(|anchor| {
                                preview.lines().any(|line| {
                                    line.items().any(|item| {
                                        matches!(item, PositionedLayoutItem::InlineBox(item) if item.id == anchor.item_id)
                                    })
                                })
                            })
                        }
                        None => false,
                    }
                } else {
                    true
                };

                if !nested_anchors_projectable {
                    plan = None;
                }
                #[derive(Clone, Copy)]
                enum NestedFloatEvent {
                    Clear(crate::float_layout::Clear),
                    Text(usize),
                    Raster(usize),
                }
                let mut float_events = Vec::with_capacity(
                    nested_float_pending.len()
                        + plan.as_ref().map_or(0, |boxed| boxed.float_anchors.len()),
                );
                if let Some(boxed) = plan.as_ref() {
                    for (anchor_index, anchor) in boxed.float_anchors.iter().enumerate() {
                        float_events.push((
                            index,
                            anchor.source_offset,
                            anchor.element,
                            NestedFloatEvent::Text(anchor_index),
                        ));
                    }
                }
                for (raster_index, (spec, offset, _, _)) in nested_float_pending.iter().enumerate()
                {
                    if plan.as_ref().is_some_and(|boxed| {
                        boxed.owns_nested_raster(nested_float_pending[raster_index].2)
                    }) {
                        continue;
                    }
                    let Some(source_block) = spec.source_block else {
                        return Err(Box::new(crate::float_layout::TooManyFloats));
                    };
                    float_events.push((
                        source_block,
                        *offset,
                        spec.owner,
                        NestedFloatEvent::Raster(raster_index),
                    ));
                }
                let clear_events =
                    crate::float_layout::nested_text_clear_events(source, styles, source_block)
                        .ok_or_else(|| Box::new(crate::float_layout::TooManyFloats))?;
                if !clear_events.is_empty()
                    && (plan.is_some()
                        || inline_generated.is_some()
                        || has_generated
                        || empty_host.is_some()
                        || block.first_letter.is_some()
                        || style.preformatted_spaces)
                {
                    // This bounded spacer path operates on canonical text
                    // offsets. Projected, generated, preformatted, and
                    // initial-letter layouts need their own source map.
                    return Err(Box::new(crate::float_layout::TooManyFloats));
                }
                for clear_event in clear_events {
                    let Some((_, (spec, _, illustration, _))) = nested_float_pending
                        .iter()
                        .enumerate()
                        .find(|(_, (spec, _, _, _))| spec.owner == clear_event.first_float)
                    else {
                        return Err(Box::new(crate::float_layout::TooManyFloats));
                    };
                    if plan
                        .as_ref()
                        .is_some_and(|boxed| boxed.owns_nested_raster(*illustration))
                    {
                        return Err(Box::new(crate::float_layout::TooManyFloats));
                    }
                    let Some(source_block) = spec.source_block else {
                        return Err(Box::new(crate::float_layout::TooManyFloats));
                    };
                    float_events.push((
                        source_block,
                        clear_event.source_offset,
                        clear_event.element,
                        NestedFloatEvent::Clear(clear_event.clear),
                    ));
                }
                float_events.sort_by_key(|&(source_block, offset, element, event)| {
                    let order = match event {
                        NestedFloatEvent::Clear(_) => 0,
                        NestedFloatEvent::Text(_) => 1,
                        NestedFloatEvent::Raster(_) => 2,
                    };
                    (source_block, offset, element, order)
                });
                let mut clear_spacer_count = 0usize;
                for &(_, source_offset, _, event) in &float_events {
                    let (is_text_float, is_clear, event_index) = match event {
                        NestedFloatEvent::Clear(_) => (false, true, 0),
                        NestedFloatEvent::Text(index) => (true, false, index),
                        NestedFloatEvent::Raster(index) => (false, false, index),
                    };
                    let (preview, projected_offset, text_anchor) = if let Some(boxed) =
                        plan.as_ref()
                    {
                        let mut preview_block = block.text_fragment(
                            block.element,
                            &boxed.text.text,
                            boxed.runs.clone(),
                        );
                        preview_block.generated = &boxed.typography;
                        let Some(annotations) = inline_blocks::projected_ruby(block, &boxed.text)
                        else {
                            return Err(Box::new(crate::float_layout::TooManyFloats));
                        };
                        preview_block = preview_block.with_joined_ruby(annotations);
                        preview_block.first_letter = block.first_letter.as_ref().and_then(|run| {
                            boxed.text.layout_covering_span(&run.bytes).map(|bytes| {
                                crate::book_style::pseudo::LetterRun {
                                    bytes,
                                    ..run.clone()
                                }
                            })
                        });
                        let projected_offset = if is_text_float {
                            None
                        } else {
                            Some(
                                boxed
                                    .text
                                    .layout_offset(
                                        source_offset,
                                        crate::flow_projection::Affinity::Before,
                                    )
                                    .ok_or_else(|| Box::new(crate::float_layout::TooManyFloats))?,
                            )
                        };
                        let preview = layout_with_images(
                            &mut context,
                            &mut fonts,
                            &preview_block,
                            text_width - indent.common,
                            settings,
                            styles,
                            &boxed.items,
                            indent,
                            user_rules,
                            contour,
                        )
                        .0;
                        let text_anchor = if is_text_float {
                            Some(
                                boxed
                                    .float_anchors
                                    .get(event_index)
                                    .ok_or_else(|| Box::new(crate::float_layout::TooManyFloats))?
                                    .item_id,
                            )
                        } else {
                            None
                        };
                        (preview, projected_offset, text_anchor)
                    } else {
                        (
                            layout_with_images(
                                &mut context,
                                &mut fonts,
                                block,
                                text_width - indent.common,
                                settings,
                                styles,
                                &inline_boxes,
                                indent,
                                user_rules,
                                contour,
                            )
                            .0,
                            Some(source_offset),
                            None,
                        )
                    };
                    let line_y = if let Some(item_id) = text_anchor {
                        preview
                            .lines()
                            .find(|line| {
                                line.items().any(|item| {
                                    matches!(item, PositionedLayoutItem::InlineBox(item) if item.id == item_id)
                                })
                            })
                            .map(|line| line.metrics().content_block_min_coord)
                    } else {
                        let projected_offset = projected_offset
                            .ok_or_else(|| Box::new(crate::float_layout::TooManyFloats))?;
                        preview
                            .lines()
                            .find(|line| {
                                line.text_range().start <= projected_offset
                                    && projected_offset < line.text_range().end
                            })
                            .or_else(|| {
                                preview
                                    .lines()
                                    .find(|line| line.text_range().start >= projected_offset)
                            })
                            .or_else(|| {
                                (projected_offset >= preview.text_len())
                                    .then(|| preview.lines().last())
                                    .flatten()
                            })
                            .map(|line| line.metrics().content_block_min_coord)
                    }
                    .ok_or_else(|| Box::new(crate::float_layout::TooManyFloats))?;
                    if is_clear
                        && projected_offset.is_some_and(|offset| {
                            preview.lines().any(|line| {
                                line.text_range().start < offset && offset < line.text_range().end
                            })
                        })
                    {
                        return Err(Box::new(crate::float_layout::TooManyFloats));
                    }
                    let anchor_y = (line_y + source_margin_shift_at(source_offset)).max(0.0);
                    if let NestedFloatEvent::Clear(clear) = event {
                        let cleared_y = nested_float_flow.clear_top(clear, anchor_y);
                        let delta = cleared_y - anchor_y;
                        if delta > 0.0 {
                            if delta > settings.chapter_height_limit() {
                                return Err(Box::new(crate::float_layout::TooManyFloats));
                            }
                            let spacer_index = note_block_breaks.len() + clear_spacer_count;
                            let Some(id) = inline_blocks::float_block_gap_id(spacer_index) else {
                                return Err(Box::new(crate::float_layout::TooManyFloats));
                            };
                            if inline_boxes
                                .iter()
                                .any(|item| item.id == id || item.index == source_offset)
                            {
                                // Keep ambiguous same-offset image/gap order
                                // on the canonical layout path.
                                return Err(Box::new(crate::float_layout::TooManyFloats));
                            }
                            inline_boxes.push(parley::InlineBox {
                                id,
                                index: source_offset,
                                kind: parley::InlineBoxKind::Block,
                                width: 0.0,
                                height: delta,
                                baseline: None,
                                vertical_align: parley::VerticalAlign::BASELINE,
                            });
                            clear_spacer_count += 1;
                        }
                    } else if is_text_float {
                        let boxed = plan
                            .as_mut()
                            .ok_or_else(|| Box::new(crate::float_layout::TooManyFloats))?;
                        let anchor = *boxed
                            .float_anchors
                            .get(event_index)
                            .ok_or_else(|| Box::new(crate::float_layout::TooManyFloats))?;
                        let (outer_left, outer_top) = nested_float_flow.place_nested(
                            anchor.spec,
                            anchor.clear,
                            column_width,
                            anchor_y,
                        );
                        let content_left = anchor.spec.edges.content_left_signed(outer_left);
                        let content_top = outer_top
                            + anchor.spec.edges.margin[0] as f32
                            + anchor.spec.edges.inset(0) as f32;
                        let child = boxed
                            .text
                            .boxes
                            .get_mut(anchor.box_id)
                            .ok_or_else(|| Box::new(crate::float_layout::TooManyFloats))?;
                        let content_height = child.content_height();
                        child.set_float_position(content_left as f32, content_top);
                        let outer_bottom = content_top
                            + content_height
                            + anchor.spec.edges.inset(2) as f32
                            + anchor.spec.edges.margin[2] as f32;
                        nested_float_flow.record(
                            anchor.spec,
                            outer_left.max(0) as u32,
                            outer_top,
                            outer_bottom,
                        )?;
                        nested_text_float_positions.push((
                            anchor.box_id,
                            content_left,
                            content_top,
                        ));
                    } else {
                        let (spec, _, illustration_index, clear) = *nested_float_pending
                            .get(event_index)
                            .ok_or_else(|| Box::new(crate::float_layout::TooManyFloats))?;
                        let (outer_left, outer_top) =
                            nested_float_flow.place_nested(spec, clear, column_width, anchor_y);
                        let content_left = spec.edges.content_left_signed(outer_left);
                        let content_top =
                            outer_top + spec.edges.margin[0] as f32 + spec.edges.inset(0) as f32;
                        let outer_bottom = content_top
                            + chapter.illustrations[illustration_index].display.1 as f32
                            + spec.edges.inset(2) as f32
                            + spec.edges.margin[2] as f32;
                        let illustration = &mut chapter.illustrations[illustration_index];
                        let screen_content_left = (i64::from(column_x) + i64::from(content_left))
                            .clamp(i64::from(i32::MIN), i64::from(i32::MAX))
                            as i32;
                        let screen_outer_left = (i64::from(column_x) + i64::from(outer_left))
                            .clamp(i64::from(i32::MIN), i64::from(i32::MAX))
                            as i32;
                        illustration.x = Some(screen_content_left);
                        illustration.y = block_y + content_top;
                        nested_float_flow.record(
                            spec,
                            outer_left.max(0) as u32,
                            outer_top,
                            outer_bottom,
                        )?;
                        nested_float_fills.extend(crate::float_layout::fills_signed(
                            spec,
                            screen_outer_left,
                            block_y + outer_top,
                            block_y + outer_bottom,
                        ));
                        nested_illustrations.push(illustration_index);
                    }
                    contour = nested_float_flow.contour(0.0, width, settings.font_size * 4.0);
                }
                let mut generated = if plan.is_none()
                    && joined_float_decorations
                    && !note_generated_decorations.is_empty()
                {
                    inline_blocks::generated::Plan::from_joined_fragment(
                        block,
                        note_generated_decorations.clone(),
                    )
                } else if plan.is_none()
                    && note_layout.is_none()
                    && (has_generated || empty_host.is_some())
                    && block.images.len() == inline_image_boxes.len()
                    && inline_image_boxes.len() <= inline_blocks::MAX_INLINE_IMAGE_BOXES
                {
                    if let Some(hosts) = empty_host {
                        let before_hosts = hosts
                            .iter()
                            .filter(|host| host.starts)
                            .map(|host| host.element)
                            .collect::<Vec<_>>();
                        let after_hosts = hosts
                            .iter()
                            .filter(|host| host.ends)
                            .map(|host| host.element)
                            .collect::<Vec<_>>();
                        inline_blocks::generated::Plan::new_with_edges(
                            block,
                            &projection,
                            styles,
                            &before_hosts,
                            &after_hosts,
                        )
                    } else {
                        inline_generated
                            .take()
                            .filter(|_| !style.preformatted_spaces)
                            .or_else(|| {
                                inline_blocks::generated::Plan::new(block, &projection, styles)
                            })
                    }
                } else {
                    None
                };
                let mut generated_ruby = generated
                    .as_ref()
                    .and_then(|plan| inline_blocks::projected_ruby(block, &plan.text));
                if generated.is_some() && generated_ruby.is_none() {
                    // A pseudo insertion inside a ruby base splits its
                    // canonical range. Keep the ordinary source layout for
                    // that ambiguous composition.
                    generated = None;
                }
                let mut generated_image_boxes = Vec::new();
                let mut generated_image_events = Vec::new();
                let mut generated_images_attached = true;
                if let Some(plan) = generated.as_mut() {
                    generated_images_attached = plan.attach_generated_pseudo_boxes(
                        &mut context,
                        &mut fonts,
                        block,
                        source,
                        text_width - indent.common,
                        settings,
                        negative_margin_limit,
                        styles,
                        user_rules,
                    );
                    if generated_images_attached {
                        generated_image_events.reserve(inline_image_boxes.len());
                        for image in &inline_image_boxes {
                            let mut item = image.item.clone();
                            item.index =
                                plan.artwork_offset(source, image.element, image.source_offset);
                            generated_image_events.push((image.element, image.source_offset, item));
                        }
                        generated_images_attached = plan
                            .text
                            .attach_inline_images(&inline_image_boxes)
                            .is_some();
                    }
                    if generated_images_attached {
                        generated_images_attached = plan.attach_inline_box_edges(
                            source,
                            styles,
                            text_width - indent.common,
                            &settings,
                        );
                    }
                    if generated_images_attached {
                        if let Some(ordered) =
                            plan.order_image_items(source, generated_image_events)
                        {
                            generated_image_boxes = ordered;
                        } else {
                            generated_images_attached = false;
                        }
                    }
                }
                if !generated_images_attached {
                    generated = None;
                    generated_ruby = None;
                    generated_image_boxes.clear();
                } else if let Some(plan) = generated.as_ref() {
                    generated_ruby = inline_blocks::projected_ruby(block, &plan.text);
                    if generated_ruby.is_none() {
                        generated = None;
                    }
                }
                let mut layout_margin_shifts = Vec::new();
                let mut source_shift_events: Vec<(usize, f32, crate::flow_projection::Affinity)> =
                    Vec::with_capacity(negative_margin_shifts.len());
                let mut previous_shift = 0.0;
                for &(source_offset, cumulative) in &negative_margin_shifts {
                    source_shift_events.push((
                        source_offset,
                        cumulative - previous_shift,
                        crate::flow_projection::Affinity::After,
                    ));
                    previous_shift = cumulative;
                }
                if let Some(generated_layout) = generated.as_ref() {
                    let mut events = Vec::new();
                    for &(source_offset, delta, affinity) in &source_shift_events {
                        if let Some(offset) =
                            generated_layout.layout_offset(source_offset, affinity)
                        {
                            events.push((offset, delta));
                        }
                    }
                    if nested_raster_float_images.is_empty()
                        && let Some(mut edges) = generated_layout.margin_shifts(
                            text_width,
                            &settings,
                            negative_margin_limit,
                        )
                    {
                        events.append(&mut edges);
                    }
                    events.sort_by_key(|(offset, _)| *offset);
                    let mut shift = 0.0_f32;
                    let maximum_shift = settings.chapter_height_limit();
                    for (offset, delta) in events {
                        shift = (shift + delta).clamp(-negative_margin_limit, maximum_shift);
                        layout_margin_shifts.push((offset, shift));
                    }
                } else {
                    source_shift_events.sort_by_key(|(offset, _, _)| *offset);
                    let mut shift = 0.0_f32;
                    let maximum_shift = settings.chapter_height_limit();
                    for (offset, delta, _) in source_shift_events {
                        shift = (shift + delta).clamp(-negative_margin_limit, maximum_shift);
                        layout_margin_shifts.push((offset, shift));
                    }
                }
                let layout_margin_shift_at = |offset: usize| {
                    layout_margin_shifts
                        .iter()
                        .rev()
                        .find(|(start, _)| *start <= offset)
                        .map_or(0.0, |(_, shift)| *shift)
                };
                let final_margin_shift =
                    layout_margin_shifts.last().map_or(0.0, |(_, shift)| *shift);
                let width = text_width - indent.common;
                let mut tabular = if image_count == available {
                    note_table.as_ref().and_then(|table| {
                        inline_blocks::note_table::plan(
                            &mut context,
                            &mut fonts,
                            block,
                            source,
                            table,
                            &table_images,
                            width,
                            settings,
                            styles,
                            user_rules,
                            block_margins.as_deref(),
                            block_margin_slot_by_source.as_deref(),
                            normal_gap,
                            &note_generated_decorations,
                            true,
                        )
                    })
                } else {
                    None
                };
                if note_table.is_some() && tabular.is_none() {
                    chapter.note_table_fit_failed = true;
                }
                let initial_images_are_mappable =
                    block.first_letter.as_ref().is_some_and(|letter| {
                        nested_raster_float_images.is_empty()
                            && inline_boxes.len() == inline_image_boxes.len()
                            && inline_image_boxes.iter().all(|image| {
                                image.item.kind == parley::InlineBoxKind::InFlow
                                    && image.source_offset >= letter.bytes.end
                            })
                            && block
                                .images
                                .iter()
                                .all(|image| image.offset >= letter.bytes.end)
                    });
                let mut initial = if tabular.is_none()
                    && plan.is_none()
                    && generated.is_none()
                    && note_layout.is_none()
                    && contour.is_none()
                    && fitted.is_none()
                    && cell.is_none()
                    && float.is_none()
                    && indent.amount == 0.0
                    && indent.common == 0
                    && (inline_boxes.is_empty() || initial_images_are_mappable)
                    && nested_raster_float_images.is_empty()
                {
                    inline_blocks::initial::Plan::new(
                        &mut context,
                        &mut fonts,
                        block,
                        styles,
                        settings,
                        width,
                    )
                } else {
                    None
                };
                let raw_candidate = if RAW_LAYOUT_ENABLED
                    && footnotes.is_none()
                    && !source_order
                    && plan.is_none()
                    && generated.is_none()
                    && tabular.is_none()
                    && initial.is_none()
                    && note_layout.is_none()
                    && contour.is_none()
                    && fitted.is_none()
                    && cell.is_none()
                    && float.is_none()
                    && inline_boxes.is_empty()
                {
                    inline_blocks::raw_whitespace::Plan::new(block, &projection, styles)
                        .and_then(|plan| {
                            plan.shape(
                                &mut context,
                                &mut fonts,
                                block,
                                width,
                                settings,
                                styles,
                                indent,
                                user_rules,
                            )
                        })
                        .and_then(|prepared| prepared.into_page_parts(block))
                } else {
                    None
                };
                let generated_marker_boxes = inline_marker.iter().cloned().collect::<Vec<_>>();
                if let (Some(boxed), Some(marker)) = (&mut plan, inline_marker.as_ref()) {
                    boxed.items.insert(0, marker.clone());
                }
                let mut raw_text = None;
                let mut raw_lines = None;
                let mut raw_binding = None;
                let mut raw_pre_line = None;
                let (mut layout, mut ruby) =
                    if let Some((layout, text, positions, binding, pre_line)) = raw_candidate {
                        raw_text = Some(text);
                        raw_lines = Some(positions);
                        raw_binding = Some(binding);
                        raw_pre_line = pre_line;
                        (layout, Vec::new())
                    } else if let Some(table) = &mut tabular {
                        let generated: Vec<_> = block
                            .generated
                            .iter()
                            .flat_map(|run| {
                                table.text.layout_spans(&run.bytes).map(|bytes| {
                                    crate::book_style::pseudo::Run {
                                        bytes,
                                        style: run.style,
                                        host: run.host,
                                    }
                                })
                            })
                            .collect();
                        let mut outer = block.text_fragment(
                            block.element,
                            &table.text.text,
                            std::mem::take(&mut table.runs),
                        );
                        outer.generated = &generated;
                        layout_with_images(
                            &mut context,
                            &mut fonts,
                            &outer,
                            width,
                            settings,
                            styles,
                            std::slice::from_ref(&table.item),
                            indent,
                            user_rules,
                            contour,
                        )
                    } else if let Some(boxed) = &mut plan {
                        let mut outer = block.text_fragment(
                            block.element,
                            &boxed.text.text,
                            std::mem::take(&mut boxed.runs),
                        );
                        outer.generated = &boxed.typography;
                        outer.text_backgrounds = block
                            .text_backgrounds
                            .iter()
                            .flat_map(|background| {
                                boxed.text.layout_spans(&background.bytes).map(|bytes| {
                                    crate::flow_view::TextBackground {
                                        bytes,
                                        gray: background.gray,
                                    }
                                })
                            })
                            .collect();
                        if !block.ruby.is_empty() {
                            let annotations = inline_blocks::projected_ruby(block, &boxed.text)
                                .ok_or("An inline-block plan split a ruby base")?;
                            outer = outer.with_joined_ruby(annotations);
                        }
                        outer.first_letter = block.first_letter.as_ref().and_then(|run| {
                            boxed.text.layout_covering_span(&run.bytes).map(|bytes| {
                                crate::book_style::pseudo::LetterRun {
                                    bytes,
                                    ..run.clone()
                                }
                            })
                        });
                        remaining_inline_boxes -= boxed.items.len() + boxed.nested_items;
                        layout_with_images(
                            &mut context,
                            &mut fonts,
                            &outer,
                            text_width - indent.common,
                            settings,
                            styles,
                            &boxed.items,
                            indent,
                            user_rules,
                            contour,
                        )
                    } else if let Some(generated) = &mut generated {
                        let mut outer = block.text_fragment(
                            block.element,
                            &generated.text.text,
                            std::mem::take(&mut generated.runs),
                        );
                        outer.generated = &generated.typography;
                        outer.first_line = block.first_line;
                        let projected_source_nodes = if note_layout.is_some() {
                            block.source_text_node_ranges.map(|ranges| {
                                ranges
                                    .iter()
                                    .flat_map(|range| generated.text.layout_spans(&range))
                                    .collect::<Vec<_>>()
                            })
                        } else {
                            None
                        };
                        let projected_locked_spacing = if note_layout.is_some() {
                            block
                                .locked_spacing_ranges
                                .iter()
                                .flat_map(|range| generated.text.layout_spans(&range))
                                .collect::<Vec<_>>()
                        } else {
                            Vec::new()
                        };
                        let projected_text_backgrounds = if note_layout.is_some() {
                            block
                                .text_backgrounds
                                .iter()
                                .flat_map(|background| {
                                    generated.text.layout_spans(&background.bytes).map(|bytes| {
                                        crate::flow_view::TextBackground {
                                            bytes,
                                            gray: background.gray,
                                        }
                                    })
                                })
                                .collect::<Vec<_>>()
                        } else {
                            Vec::new()
                        };
                        let projected_bidi_controls = if note_layout.is_some() {
                            block
                                .bidi_controls
                                .iter()
                                .filter_map(|(offset, control)| {
                                    generated
                                        .text
                                        .layout_offset(
                                            *offset,
                                            crate::flow_projection::Affinity::After,
                                        )
                                        .map(|offset| (offset, *control))
                                })
                                .collect::<Vec<_>>()
                        } else {
                            Vec::new()
                        };
                        if note_layout.is_some() {
                            outer.source_text_node_ranges = projected_source_nodes.as_deref();
                            outer.source_text_node_ranges_layout_aligned =
                                block.source_text_node_ranges_layout_aligned;
                            outer.locked_spacing_ranges = &projected_locked_spacing;
                            outer.text_backgrounds = projected_text_backgrounds;
                            outer.bidi_controls = projected_bidi_controls;
                        }
                        outer = outer.with_joined_ruby(generated_ruby.take().unwrap_or_default());
                        outer.first_letter = block.first_letter.as_ref().and_then(|run| {
                            generated
                                .text
                                .layout_covering_span(&run.bytes)
                                .map(|bytes| crate::book_style::pseudo::LetterRun {
                                    bytes,
                                    ..run.clone()
                                })
                        });
                        let mut generated_boxes = generated_marker_boxes.clone();
                        generated_boxes.extend(generated_image_boxes);
                        layout_with_images(
                            &mut context,
                            &mut fonts,
                            &outer,
                            text_width - indent.common,
                            settings,
                            styles,
                            &generated_boxes,
                            indent,
                            user_rules,
                            contour,
                        )
                    } else if let Some(initial) = &mut initial {
                        let mut body_images = Vec::with_capacity(inline_image_boxes.len());
                        for image in &inline_image_boxes {
                            let mut item = image.item.clone();
                            item.index = initial
                                .text
                                .layout_offset(
                                    image.source_offset,
                                    crate::flow_projection::Affinity::Before,
                                )
                                .ok_or("An inline image is outside the initial body")?;
                            body_images.push(item);
                        }
                        initial
                            .text
                            .attach_inline_images(&inline_image_boxes)
                            .ok_or("Too many inline images after an initial")?;
                        let mut outer = block.text_fragment(
                            block.element,
                            &initial.text.text,
                            std::mem::take(&mut initial.runs),
                        );
                        if !block.ruby.is_empty() {
                            let annotations = inline_blocks::projected_ruby(block, &initial.text)
                                .ok_or("An initial plan split a ruby base")?;
                            outer = outer.with_joined_ruby(annotations);
                        }
                        layout_with_images(
                            &mut context,
                            &mut fonts,
                            &outer,
                            width,
                            settings,
                            styles,
                            &body_images,
                            indent,
                            user_rules,
                            Some(initial.contour),
                        )
                    } else {
                        if cell_indent_ranges.is_empty() {
                            layout_with_images(
                                &mut context,
                                &mut fonts,
                                block,
                                text_width - indent.common,
                                settings,
                                styles,
                                &inline_boxes,
                                indent,
                                user_rules,
                                contour,
                            )
                        } else {
                            layout_with_images_and_alignment_and_indent_ranges(
                                &mut context,
                                &mut fonts,
                                block,
                                text_width - indent.common,
                                settings,
                                styles,
                                &inline_boxes,
                                indent,
                                user_rules,
                                contour,
                                &[],
                                &cell_indent_ranges,
                            )
                        }
                    };
                if let Some((table, margin)) = tabular.as_ref().and_then(|table| {
                    table
                        .inline_table_top_margin(styles)
                        .map(|margin| (table, margin))
                }) {
                    if layout.shift_inline_box(table.item.id, margin).is_some() {
                        let _ = layout.shift_lines_after_inline_box_exact(table.item.id, margin);
                    }
                }
                let mut inline_text = raw_text.or_else(|| {
                    plan.map(|boxed| boxed.text)
                        .or_else(|| generated.map(|generated| generated.text))
                        .or_else(|| initial.map(|initial| initial.text))
                });

                let initial_bounds = inline_text
                    .as_ref()
                    .and_then(inline_blocks::InlineText::initial_bounds);
                if lines.len() + layout.len() > MAX_LINES {
                    return Err("The chapter exceeds the Parley line limit".into());
                }
                if float.is_some() {
                    // The CSS footprint follows line boxes. Glyph overhang in
                    // Parley's ink bounds must not exclude an extra line.
                    float_height =
                        (layout.height() + final_margin_shift).max(nested_float_flow.finish(0.0));
                }
                let rise = initial_bounds
                    .as_ref()
                    .map_or(0., |bounds| -bounds.start.min(0.));
                let origin = y + rise
                    - layout
                        .lines()
                        .next()
                        .map_or(0.0, |line| line.metrics().content_block_min_coord.min(0.0));
                if let Some(boxed) = &mut inline_text {
                    for &(box_id, content_left, content_top) in &nested_text_float_positions {
                        let child = boxed
                            .boxes
                            .get_mut(box_id)
                            .ok_or_else(|| Box::new(crate::float_layout::TooManyFloats))?;
                        child.set_float_position(
                            content_left as f32,
                            block_y + content_top - origin,
                        );
                    }
                    for (image, child_x, child_y) in boxed.nested_raster_float_positions() {
                        let page_x = |offset: f32| {
                            (f64::from(column_x) + f64::from(offset))
                                .round()
                                .clamp(f64::from(i32::MIN), f64::from(i32::MAX))
                                as i32
                        };
                        let child_top = origin + child_y;
                        let outer_left = page_x(child_x + image.outer_left as f32);
                        let content_left = page_x(child_x + image.content_left as f32);
                        let outer_top = child_top + image.outer_top;
                        let outer_bottom = child_top + image.outer_bottom;
                        let illustration = &mut chapter.illustrations[image.illustration];
                        illustration.x = Some(content_left);
                        illustration.y = child_top + image.content_top;
                        illustration.display = image.display;
                        nested_float_fills.extend(crate::float_layout::fills_signed(
                            image.spec,
                            outer_left,
                            outer_top,
                            outer_bottom,
                        ));
                        if !nested_illustrations.contains(&image.illustration) {
                            nested_illustrations.push(image.illustration);
                        }
                    }
                }
                // A rule has no line box: its height is its borders and declared
                // height. So has an empty styled div or paragraph that is its own
                // box (a scene break drawn as a border, a spacer with a height).
                let rule_shell = manual_empty_host
                    && (source.elements[block.element]
                        .tag
                        .eq_ignore_ascii_case("hr")
                        || matches!(source.elements[block.element].tag.as_str(), "div" | "p")
                            && empty_host.is_some_and(|hosts| {
                                hosts.iter().any(|host| host.element == block.element)
                            }));
                let empty_shell = empty_host.is_some()
                    && block.text.is_empty()
                    && block.images.is_empty()
                    && (rule_shell || layout.lines().next().is_none());
                // A rule keeps Reader's block gap after it like any block, so a
                // short centred scene-break rule does not touch the next line.
                let gap = if empty_shell && !rule_shell { 0.0 } else { gap };
                if float.is_none() && floating_table.is_none() {
                    trailing_gap = gap;
                }
                if manual_empty_host {
                    for (position, geometry) in empty_host_geometry.iter().enumerate() {
                        if !geometry.starts {
                            continue;
                        }
                        let nested_before = empty_host_geometry[position + 1..]
                            .iter()
                            .filter(|nested| nested.starts)
                            .map(|nested| nested.before as f32 + nested.margin_before)
                            .sum::<f32>();
                        empty_host_tops.insert(
                            geometry.element,
                            origin - geometry.before as f32 - nested_before,
                        );
                    }
                }
                rtl = layout.is_rtl();
                let x = text_x
                    + if rtl {
                        0.0
                    } else {
                        (gutter - hanging + indent.common) as f32
                    };
                marker_baseline = layout.get(0).map(|line| {
                    origin
                        + line.metrics().baseline
                        + layout_margin_shift_at(line.text_range().start)
                });
                let mut bottom = if rule_shell {
                    origin
                } else {
                    origin
                        + (layout.height() + final_margin_shift)
                            .max(initial_bounds.as_ref().map_or(0., |bounds| bounds.end))
                };
                let mut table_ruby = Vec::new();
                let mut overlays = ruby.iter().peekable();
                let first_line = lines.len();
                for (index, line) in layout.lines().enumerate().filter(|_| !rule_shell) {
                    let line_shift = layout_margin_shift_at(line.text_range().start);
                    let metrics = line.metrics();
                    let (mut top, mut line_bottom) = line_page_band(metrics);
                    while let Some(overlay) = overlays.next_if(|overlay| overlay.line == index) {
                        top = top.min(overlay.top);
                        line_bottom = line_bottom.max(overlay.bottom);
                    }
                    if index == 0
                        && let Some(bounds) = &initial_bounds
                    {
                        top = top.min(bounds.start);
                    }
                    let top = origin + top + line_shift;
                    let line_bottom = origin + line_bottom + line_shift;
                    bottom = bottom.max(line_bottom);
                    #[cfg(test)]
                    if note_table.is_some() {}
                    if index == 0
                        && let Some(space) = margin_space.forced_top.filter(|&space| space > 0.0)
                    {
                        chapter
                            .physical_break_runs
                            .push(crate::publisher_breaks::PositionedRun {
                                target: block.element,
                                cuts: Box::new([top - space]),
                            });
                    }
                    let mut source_line = Line {
                        block: block.key,
                        bytes: line.text_range(),
                        spans: None,
                        additional_sources: None,
                        raw_whitespace: None,
                        top,
                        bottom: line_bottom,
                        page_extension: [0.0; 2],
                        missing_glyphs: line
                            .items()
                            .filter_map(|item| match item {
                                PositionedLayoutItem::GlyphRun(run) => {
                                    // Whitespace and control characters such as tabs
                                    // are positioned by layout, not drawn as glyphs.
                                    let blank: usize = run
                                        .run()
                                        .clusters()
                                        .filter(|cluster| {
                                            block.text.get(cluster.text_range()).is_some_and(
                                                |text| {
                                                    text.chars().all(|c| {
                                                        c.is_whitespace() || c.is_control()
                                                    })
                                                },
                                            )
                                        })
                                        .flat_map(|cluster| cluster.glyphs())
                                        .filter(|glyph| glyph.id == 0)
                                        .count();
                                    Some(
                                        run.positioned_glyphs()
                                            .filter(|glyph| glyph.id == 0)
                                            .count()
                                            .saturating_sub(blank),
                                    )
                                }
                                _ => None,
                            })
                            .sum(),
                    };
                    if let Some(positions) = &raw_lines {
                        source_line.raw_whitespace = Some(
                            positions
                                .get(index)
                                .ok_or("Raw line metadata does not match the layout")?
                                .clone(),
                        );
                    }
                    if let (Some(note), Some(table), Some(candidate)) =
                        (&note_layout, &mut tabular, &note_table)
                    {
                        let mut contains_table = false;
                        for item in line.items() {
                            if let PositionedLayoutItem::InlineBox(position) = item {
                                #[cfg(test)]
                                if note_table.is_some() {}
                                table.place(
                                    &position,
                                    x,
                                    origin,
                                    line_shift,
                                    index,
                                    (source_line.block, source_line.top),
                                    &mut chapter.illustrations,
                                    &mut chapter.markers,
                                    &mut table_ruby,
                                    &mut inline_note_frames,
                                    &mut inline_note_fills,
                                );
                                source_line.top =
                                    source_line.top.min(origin + position.y + line_shift);
                                source_line.bottom = source_line
                                    .bottom
                                    .max(origin + position.y + position.height + line_shift);
                                bottom = bottom.max(source_line.bottom);
                                chapter.in_page_table_extents.insert(
                                    candidate.key,
                                    crate::footnotes::in_page::TableCopy::Inline,
                                );
                                contains_table = true;
                            }
                        }
                        note.project_ranges(
                            &mut source_line,
                            &table.ranges(line.text_range(), contains_table),
                        );
                        if contains_table {
                            source_line.missing_glyphs += table.missing_glyphs();
                        }
                    } else if let (Some(note), Some(boxed)) = (&note_layout, &mut inline_text) {
                        let ranges = boxed.joined_source_spans(&mut source_line, &line, index == 0);
                        note.project_ranges(&mut source_line, &ranges);
                    } else if let Some(note) = &note_layout {
                        note.project_line(&mut source_line, line.text_range());
                    } else if let Some(boxed) = &mut inline_text {
                        boxed.project_line(&mut source_line, &line, &projection, index == 0)?;
                    } else {
                        source_line.project(&projection, line.text_range())?;
                    }
                    if let Some(boxed) = inline_text.as_ref() {
                        let positions = boxed.nested_image_positions(&line);
                        for position in positions {
                            let image = &mut chapter.illustrations[position.illustration];
                            let after_gap = if position.rtl {
                                position.width - image.display.0 as f32
                            } else {
                                0.0
                            };
                            image.x = Some((x + position.x + after_gap).round() as i32);
                            image.y = (origin + position.y + line_shift).round();
                            image.render_line = Some((source_line.block, source_line.top));
                        }
                    }
                    for item in line.items() {
                        let PositionedLayoutItem::InlineBox(position) = item else {
                            continue;
                        };
                        if position.id == INLINE_LIST_MARKER_ID {
                            if let Some((label, style, size)) = &marker {
                                let baseline = origin + position.y + position.height + line_shift;
                                let marker_x = x + position.x;
                                let paint = if matches!(
                                    style.marker,
                                    crate::list_marker::MarkerKind::Disc
                                        | crate::list_marker::MarkerKind::Circle
                                        | crate::list_marker::MarkerKind::Square
                                ) {
                                    let diameter =
                                        (size * 0.31).round().clamp(1.0, position.width.max(1.0));
                                    let left = if rtl {
                                        marker_x + position.width - diameter
                                    } else {
                                        marker_x
                                    };
                                    let top = (baseline - size * 0.35 - diameter / 2.0).round();
                                    PaintedMarker {
                                        x: left,
                                        top,
                                        bottom: top + diameter,
                                        paint: MarkerPaint::Shape(style.marker),
                                        painted: style.flow.painted,
                                    }
                                } else {
                                    let mut glyphs =
                                        inline_marker_layout.take().unwrap_or_else(|| {
                                            marker_layout(
                                                &mut context,
                                                &mut fonts,
                                                label,
                                                style,
                                                settings,
                                                *size,
                                            )
                                        });
                                    let text_width = position.width.max(1.0);
                                    if glyphs.width() > text_width {
                                        let scaled = size * text_width / glyphs.width();
                                        glyphs = marker_layout(
                                            &mut context,
                                            &mut fonts,
                                            label,
                                            style,
                                            settings,
                                            scaled.max(1.0),
                                        );
                                    }
                                    let ink = *glyphs.get(0).unwrap().metrics();
                                    let y = baseline - ink.baseline;
                                    let left = if rtl {
                                        marker_x + (position.width - glyphs.width()).max(0.0)
                                    } else {
                                        marker_x
                                    };
                                    PaintedMarker {
                                        x: left,
                                        top: y + ink.content_block_min_coord,
                                        bottom: y + ink.content_block_max_coord,
                                        paint: MarkerPaint::Text { y, layout: glyphs },
                                        painted: style.flow.painted,
                                    }
                                };
                                chapter.markers.push(paint);
                            }
                            continue;
                        }
                        if inline_blocks::is_float_block_gap(position.id) {
                            continue;
                        }
                        if let Some(illustration) = inline_text
                            .as_ref()
                            .and_then(|boxed| boxed.illustration_for_image_box(position.id))
                        {
                            let image = &mut chapter.illustrations[illustration];
                            let image_left = if position.kind == parley::InlineBoxKind::Block {
                                let inset = if image.display_math {
                                    text_width.saturating_sub(image.display.0) / 2
                                } else if rtl {
                                    text_width.saturating_sub(image.display.0)
                                } else {
                                    gutter - hanging
                                };
                                text_x + inset as f32
                            } else {
                                let after_gap = if rtl {
                                    position.width - image.display.0 as f32
                                } else {
                                    0.0
                                };
                                x + position.x + after_gap
                            };
                            image.x = Some(image_left.round() as i32);
                            image.y = (origin + position.y + line_shift).round();
                            image.render_line = Some((source_line.block, source_line.top));
                            continue;
                        }
                        if available == 0 || inline_text.is_some() || tabular.is_some() {
                            continue;
                        }
                        let image = &mut chapter.illustrations[position.id as usize];
                        let image_left = if position.kind == parley::InlineBoxKind::Block {
                            let inset = if image.display_math {
                                text_width.saturating_sub(image.display.0) / 2
                            } else if rtl {
                                text_width.saturating_sub(image.display.0)
                            } else {
                                gutter - hanging
                            };
                            text_x + inset as f32
                        } else {
                            let after_gap = if rtl {
                                position.width - image.display.0 as f32
                            } else {
                                0.0
                            };
                            x + position.x + after_gap
                        };
                        image.x = Some(image_left.round() as i32);
                        image.y = (origin + position.y + line_shift).round();
                        image.render_line = Some((source_line.block, source_line.top));
                    }
                    if index == 0
                        && let Some(bounds) = &initial_bounds
                    {
                        source_line.keep_page_extension(
                            [0., (origin + bounds.end - line_bottom).max(0.)],
                            settings.text_height() as f32,
                        );
                    }
                    if index == 0 {
                        for &illustration in &nested_illustrations {
                            chapter.illustrations[illustration].render_line =
                                Some((source_line.block, source_line.top));
                        }
                    }
                    lines.push(source_line);
                }
                ruby.extend(table_ruby);
                if let Some(table) = tabular {
                    inline_text = Some(table.text);
                }
                let flow_text_bottom = bottom;
                // A picture floated inside an ordinary paragraph may reach
                // below its last line. As in CREngine, the following blocks
                // of its container wrap beside it: the picture joins the
                // chapter's float flow and the next block starts after the
                // text. The paragraph's painted extent still covers it.
                let nested_overflow = float.is_none()
                    && cell.is_none()
                    && note_layout.is_none()
                    && floating_table.is_none()
                    && !nested_illustrations.is_empty();
                let text_bottom = if float.is_some() || nested_overflow {
                    bottom.max(block_y + nested_float_flow.finish(0.0))
                } else {
                    bottom
                };
                if nested_overflow && text_bottom > flow_text_bottom {
                    nested_float_flow.carry_into(&mut float_flow, column_x, block_y)?;
                }
                y = flow_text_bottom + gap;
                if let Some(area) = fitted {
                    let [leading, trailing] = area.vertical_insets().map(|value| value as f32);
                    let top = origin - leading;
                    let natural = text_bottom + trailing - top;
                    let fill = area.desired_height.map_or(0.0, |height| {
                        (height - natural).clamp(0.0, settings.text_height() as f32)
                    });
                    bottom += fill + trailing;
                    y += fill + trailing;
                    if fill > 0.0 {
                        let fill_end = text_bottom + fill;
                        chapter.publisher_height_spaces.push(text_bottom..fill_end);
                        // CRE emits one-pixel splittable filler followed by
                        // the closing edge kept with the last filler pixel.
                        chapter.fitted_height_tails.push(
                            crate::publisher_padding::fit_content::HeightTail {
                                element: block.element,
                                closing: (fill_end - 1.0).max(text_bottom)..bottom,
                            },
                        );
                    }
                    if fitted_with_padding.is_some() {
                        fitted_extent = Some((top, bottom));
                        fitted_padding_elements.insert(block.element);
                    }
                    if fitted_with_padding.is_some() || fill > 0.0 {
                        let text_end = if fill > 0.0 { text_bottom } else { bottom };
                        keep_fitted_edges(&mut lines[first_line..], top..text_end, settings);
                    }
                } else if float.is_none()
                    && contour.is_none()
                    && height_candidates.get(block.element) == Some(&TextBoxCandidate::Simple)
                    && let Some(height) = declared_box_height(style, outer_width, settings)
                {
                    // Follow the solid background's pixel origin, retain all of the
                    // natural lines, and limit trailing fill to a reading page.
                    let minimum = (origin.floor() + height)
                        .min((bottom + settings.text_height() as f32).floor());
                    if minimum > bottom {
                        chapter.publisher_height_spaces.push(bottom..minimum);
                        bottom = minimum;
                        y = y.max(bottom);
                    }
                }
                if manual_empty_host && float.is_none() && contour.is_none() {
                    for (position, geometry) in empty_host_geometry.iter().enumerate() {
                        if !geometry.ends {
                            continue;
                        }
                        let is_rule = source.elements[geometry.element].tag == "hr";
                        if !settings.publisher_block_height && !is_rule {
                            continue;
                        }
                        let host_style = &styles[geometry.element];
                        let host_width = publisher_boxes
                            .as_deref()
                            .map_or(outer_width, |boxes| boxes[geometry.element].outer_width);
                        let font = host_style.font_pixels(settings);
                        let table_cell =
                            matches!(source.elements[geometry.element].tag.as_str(), "td" | "th");
                        let vertical_borders = if table_cell {
                            geometry.borders[0].saturating_add(geometry.borders[2])
                        } else {
                            0
                        };
                        let own_edges = geometry
                            .before
                            .saturating_add(geometry.after)
                            .saturating_add(vertical_borders)
                            as f32;
                        let box_sizing =
                            host_style.box_sizing == crate::book_style::BoxSizing::BorderBox;
                        let body_height = [host_style.image_height, host_style.min_height]
                            .into_iter()
                            .flatten()
                            .filter(|_| settings.publisher_block_height || is_rule)
                            .filter_map(|height| height.pixels(host_width, font))
                            .filter(|height| height.is_finite() && *height > 0.0)
                            .map(|height| {
                                if box_sizing {
                                    (height - own_edges).max(0.0)
                                } else {
                                    height
                                }
                            })
                            .fold(0.0_f32, f32::max)
                            .min(settings.text_height() as f32);
                        let Some(host_top) = empty_host_tops.get(&geometry.element).copied() else {
                            continue;
                        };
                        let nested_after = empty_host_geometry[position + 1..]
                            .iter()
                            .filter(|nested| nested.ends)
                            .map(|nested| nested.after as f32 + nested.margin_after)
                            .sum::<f32>();
                        bottom = bottom
                            .max(host_top + geometry.before as f32 + body_height - nested_after);
                    }
                    y = y.max(bottom);
                }
                let paragraph_painted_bottom = if float.is_some() || nested_overflow {
                    bottom.max(block_y + nested_float_flow.finish(0.0))
                } else {
                    bottom
                };
                let paragraph_bottom = if empty_host.is_some() {
                    paragraph_painted_bottom + padding.after as f32
                } else {
                    paragraph_painted_bottom
                };
                let paragraph_top = if empty_shell {
                    origin - padding.before as f32
                } else {
                    origin
                };
                if manual_empty_host {
                    for (position, geometry) in empty_host_geometry.iter().enumerate() {
                        let host = geometry.element;
                        let host_style = &styles[host];
                        let (left, right) = match publisher_boxes.as_deref() {
                            Some(boxes) => {
                                let area = boxes[host];
                                (area.outer_x, area.outer_x + area.outer_width)
                            }
                            // Without publisher widths a rule still keeps its declared
                            // width, centred as its default auto margins place it.
                            None if source.elements[host].tag.eq_ignore_ascii_case("hr") => {
                                let font = host_style.font_pixels(settings);
                                match host_style.image_width.and_then(|width| {
                                    width.pixels(outer_width, font).filter(|w| w.is_finite())
                                }) {
                                    Some(width) => {
                                        let width =
                                            (width.round().max(1.0) as u32).min(outer_width);
                                        let left = (outer_width - width) / 2;
                                        (left, left + width)
                                    }
                                    None => (0, outer_width),
                                }
                            }
                            None => (0, outer_width),
                        };
                        let nested_top = empty_host_geometry[position + 1..]
                            .iter()
                            .filter(|nested| nested.starts)
                            .map(|nested| nested.before as f32 + nested.margin_before)
                            .sum::<f32>();
                        let nested_bottom = empty_host_geometry[position + 1..]
                            .iter()
                            .filter(|nested| nested.ends)
                            .map(|nested| nested.after as f32 + nested.margin_after)
                            .sum::<f32>();
                        let box_top = empty_host_tops
                            .get(&host)
                            .copied()
                            .unwrap_or_else(|| origin - geometry.before as f32 - nested_top);
                        let own_after = if geometry.ends {
                            geometry.after as f32
                        } else {
                            0.0
                        };
                        let box_bottom = bottom + own_after + nested_bottom;
                        empty_host_paints
                            .entry(host)
                            .and_modify(|paint| {
                                paint.left = paint.left.min(left);
                                paint.right = paint.right.max(right);
                                paint.top = paint.top.min(box_top);
                                paint.bottom = paint.bottom.max(box_bottom);
                            })
                            .or_insert(EmptyHostPaint {
                                left,
                                right,
                                top: box_top,
                                bottom: box_bottom,
                            });
                    }
                }

                chapter.paragraphs.push(Paragraph {
                    key: block.key,
                    column: if let Some((left, width)) = placed_box {
                        left as f32..left as f32 + width as f32
                    } else {
                        publication_box
                            .map_or(column_x as f32..(column_x + column_width) as f32, |area| {
                                area.outer_x as f32..(area.outer_x + area.outer_width) as f32
                            })
                    },
                    signed_margin: placed_box.is_some(),
                    max_bottom: paragraph_bottom,
                    x,
                    y: if empty_shell { paragraph_top } else { origin },
                    text_bottom,
                    bottom: paragraph_bottom,
                    background: (float.is_none() && !manual_empty_host && style.flow.painted)
                        .then_some(style.background)
                        .flatten(),
                    fitted: fitted.map(|mut area| {
                        if !style.flow.painted {
                            for stroke in &mut area.strokes {
                                stroke.gray = None;
                            }
                        }
                        area
                    }),
                    layout,
                    ruby,
                    flow: if note_layout.is_none() {
                        flow.shared(block.key)
                    } else {
                        None
                    },
                    inline_text,
                    raw_binding,
                    raw_pre_line,
                    joined_note: note_layout.as_ref().map(Arc::clone),
                });
            }

            // An image-only block of floated pictures (a left and a right
            // picture side by side) places each picture in the chapter's float
            // flow, as CREngine does; the block itself takes no height, so the
            // following text wraps beside the pictures.
            let floated_pictures = (block.text.is_empty()
                && float.is_none()
                && cell.is_none()
                && note_layout.is_none()
                && floating_table.is_none()
                && block.images.len() > 1
                && chapter.illustrations.len() - first_image == block.images.len())
            .then(|| {
                block
                    .images
                    .iter()
                    .map(|image| {
                        nested_specs
                            .iter()
                            .copied()
                            .find(|spec| spec.owner == image.element)
                    })
                    .collect::<Option<Vec<_>>>()
            })
            .flatten();
            if let Some(specs) = floated_pictures {
                let direction = styles[block.element].direction;
                for (spec, image) in specs
                    .into_iter()
                    .zip(&mut chapter.illustrations[first_image..])
                {
                    let clear = styles[spec.owner].clear.resolve(direction);
                    let (outer_x, outer_top) =
                        float_flow.place_within(spec, clear, column_x, column_width, y);
                    let content_top =
                        outer_top + spec.edges.margin[0] as f32 + spec.edges.inset(0) as f32;
                    let content_bottom = content_top + image.display.1 as f32;
                    let outer_bottom = content_bottom
                        + spec.edges.inset(2) as f32
                        + spec.edges.margin[2] as f32;
                    if !outer_bottom.is_finite() || outer_bottom > settings.chapter_height_limit()
                    {
                        return Err(Box::new(crate::PageContentTooTall));
                    }
                    image.x = Some(spec.edges.content_left(outer_x) as i32);
                    image.y = content_top;
                    image.render_line = Some((block.key, content_top));
                    float_flow.record(spec, outer_x, outer_top, outer_bottom)?;
                    float_fills.extend(crate::float_layout::fills(
                        spec,
                        outer_x,
                        outer_top,
                        outer_bottom,
                    ));
                    lines.push(Line {
                        block: block.key,
                        bytes: 0..0,
                        spans: None,
                        additional_sources: None,
                        raw_whitespace: None,
                        top: content_top,
                        bottom: content_bottom,
                        page_extension: [0.0; 2],
                        missing_glyphs: 0,
                    });
                }
            } else if block.text.is_empty() {
                for image in &mut chapter.illustrations[first_image..] {
                    let top = y.ceil();
                    let bottom = top + image.display.1 as f32;
                    lines.push(Line {
                        block: block.key,
                        bytes: 0..0,
                        spans: None,
                        additional_sources: None,
                        raw_whitespace: None,
                        top,
                        bottom,
                        page_extension: [0.0; 2],
                        missing_glyphs: 0,
                    });
                    image.y = top;
                    image.render_line = Some((block.key, top));
                    if image.full_line {
                        let inset = if image.display_math {
                            gutter + width.saturating_sub(image.display.0) / 2
                        } else if rtl {
                            width.saturating_sub(image.display.0)
                        } else {
                            gutter
                        };
                        image.x = Some((column_x + inset) as i32);
                    } else {
                        // A picture alone on its line is centred unless the book
                        // aligns its paragraph to a side (a signature picture set
                        // right), which KOReader follows.
                        use parley::Alignment;
                        let inset = if rtl { 0 } else { gutter };
                        let alignment = styles[block.element].alignment;
                        let leading = matches!(alignment, Some(Alignment::Left))
                            || !rtl && matches!(alignment, Some(Alignment::Start))
                            || rtl && matches!(alignment, Some(Alignment::End));
                        let trailing = matches!(alignment, Some(Alignment::Right))
                            || !rtl && matches!(alignment, Some(Alignment::End))
                            || rtl && matches!(alignment, Some(Alignment::Start));
                        if leading {
                            // At the paragraph's start, after its first-line
                            // indent, as the picture is the line's first atom.
                            let style = &styles[block.element];
                            let em = style.font_pixels(settings).floor() as u32;
                            let indent =
                                LineIndent::resolve_with_settings(style, em, width, settings, 0);
                            let first_line = indent.common
                                + if indent.hanging {
                                    0
                                } else {
                                    indent.amount.round().max(0.0) as u32
                                };
                            image.x = Some(
                                (column_x + inset + first_line)
                                    .min(column_x + inset + width.saturating_sub(image.display.0))
                                    as i32,
                            );
                        } else if trailing {
                            image.x = Some(
                                (column_x + inset + width.saturating_sub(image.display.0)) as i32,
                            );
                        } else if gutter != 0 || cell.is_some() || column_width != outer_width {
                            image.x = Some(
                                (column_x + inset + width.saturating_sub(image.display.0) / 2)
                                    as i32,
                            );
                        }
                    }
                    y = bottom + gap;
                }
                if float.is_some() {
                    // Image-only floated containers stack their retained images
                    // as separate line bands. Use the last painted band for the
                    // contour height instead of the tallest individual image.
                    float_height = chapter.illustrations[first_image..]
                        .iter()
                        .map(|image| image.y + image.display.1 as f32 - block_y)
                        .fold(0.0_f32, f32::max);
                }
            }

            if let Some((label, style, size)) = marker
                && literal.is_none()
                && style.marker_position == crate::list_marker::MarkerPosition::Outside
                && gutter > 0
            {
                // CREngine follows an outside marker with an EN SPACE (half an
                // em), for bullets and after the dot of a numbered marker.
                // The gutter is sized as the widest marker plus that space;
                // only a much narrower gutter shortens it.
                let separation = (size * 0.5).min(gutter as f32 * 0.6);
                let limit = gutter as f32 - separation;
                let baseline = marker_baseline.unwrap_or(block_y + size);
                let marker = if matches!(
                    style.marker,
                    crate::list_marker::MarkerKind::Disc
                        | crate::list_marker::MarkerKind::Circle
                        | crate::list_marker::MarkerKind::Square
                ) {
                    let diameter = (size * 0.31).round().clamp(1.0, limit.max(1.0));
                    let top = (baseline - size * 0.35 - diameter / 2.0).round();
                    let x = if rtl {
                        width as f32 + separation
                    } else {
                        limit - diameter
                    };
                    PaintedMarker {
                        x: column_x as f32 + x,
                        top,
                        bottom: top + diameter,
                        paint: MarkerPaint::Shape(style.marker),
                        painted: style.flow.painted,
                    }
                } else {
                    let mut layout =
                        marker_layout(&mut context, &mut fonts, &label, style, settings, size);
                    if layout.width() > limit {
                        let scaled = size * limit / layout.width();
                        layout = marker_layout(
                            &mut context,
                            &mut fonts,
                            &label,
                            style,
                            settings,
                            scaled.max(1.0),
                        );
                    }
                    let ink = *layout.get(0).unwrap().metrics();
                    let y = baseline - ink.baseline;
                    let x = if rtl {
                        width as f32 + separation
                    } else {
                        limit - layout.width()
                    };
                    PaintedMarker {
                        x: column_x as f32 + x,
                        top: y + ink.content_block_min_coord,
                        bottom: y + ink.content_block_max_coord,
                        painted: style.flow.painted,
                        paint: MarkerPaint::Text { y, layout },
                    }
                };
                chapter.markers.push(marker);
                if block.text.is_empty() && block.images.is_empty() {
                    y = y.max(block_y + size * settings.line_height.max(1.0)) + gap;
                }
            }

            if !y.is_finite() || y > settings.chapter_height_limit() {
                return Err("The chapter exceeds the Parley height limit".into());
            }
            if let Some(points) = &mut fill_positions {
                points.push(fitted_extent.unwrap_or((block_y, (y - gap).max(block_y))));
            }
            let painted_bottom = (y - gap).max(block_y);
            y += (padding.after
                - if fitted_extent.is_some() || fitted_block {
                    padding.own[1]
                } else {
                    0
                }) as f32;
            // A box's top border and padding go to the page of its first line,
            // its bottom edge to the page of its last, as in CREngine; cut at
            // the lines alone, a page break between two frames lost both edges.
            if cell.is_none()
                && float.is_none()
                && caption.is_none()
                && fitted_extent.is_none()
                && !fitted_block
                && lines.len() > padded_lines
            {
                // Measured to the painted frame, which starts at the block's
                // origin less its leading space and may sit above the line.
                let box_top = block_y - padding.before as f32;
                let box_bottom = painted_bottom + padding.after as f32;
                keep_box_edges(
                    &mut lines[padded_lines..],
                    box_top..box_bottom,
                    [padding.before > 0, padding.after > 0],
                    settings,
                );
            }
            if let (Some(caption), Some(decoration)) = (caption, caption_decoration)
                && caption.last
            {
                y += decoration.trailing();
                let content = caption_start.0..y;
                let outer = decoration.outer(caption, content.clone());
                keep_fitted_edges(&mut lines[caption_start.1..], outer.clone(), settings);
                y = outer.end;
                positions.record_caption(caption.table, outer);
                decoration.paint(caption, content, &mut caption_frames, &mut caption_fills);
            }
            if let Some((c, _)) = decorated {
                let following = (slot + 1..source.blocks.len())
                    .map(|slot| &source.blocks[source_index(slot)])
                    .find(|next| !styles[next.element].flow.suppressed)
                    .and_then(|block| column_for(block, boxes));
                if following != Some(c) {
                    y += borders.as_ref().unwrap().vertical(c).1 as f32;
                }
            }
            if let Some(c) = cell.filter(|&c| {
                in_page_tables.contains(&c.table) || borders.as_ref().is_some_and(|b| b.tracks(c))
            }) {
                positions.record(c, start_of_cell, (y - gap).max(start_of_cell));
            }
            // Host cells whose nested grid ends with this block close below
            // it: their bottom padding and border follow the whole grid.
            let host_trail = cell.map_or(0.0, |c| {
                let path = table_flow.cell_path(source, c);
                let following = (slot + 1..source.blocks.len())
                    .map(|slot| &source.blocks[source_index(slot)])
                    .find(|next| !styles[next.element].flow.suppressed)
                    .and_then(|block| column_for(block, boxes))
                    .map(|next| table_flow.cell_path(source, next))
                    .unwrap_or_default();
                let border: f32 = path[..path.len() - 1]
                    .iter()
                    .filter(|host| !following.contains(host))
                    .filter_map(|host| {
                        let borders = borders.as_ref()?;
                        borders
                            .cells
                            .contains_key(host)
                            .then(|| borders.vertical(*host).1 as f32)
                    })
                    .sum();
                border + padding.host_after as f32
            });
            if cell.is_some() {
                table_alignment.end_block(
                    &chapter,
                    lines.len(),
                    fill_positions.as_ref().map_or(0, Vec::len),
                    y,
                    gap,
                    padding.after_grid > 0,
                    host_trail,
                );
            } else {
                y += padding.host_after as f32;
            }
            y += host_trail;
            if padding.after_grid > 0 {
                y = row_flow.end(y) + padding.after_grid as f32;
            }
            if let Some(spec) = float {
                let (outer_x, outer_top) = float_outer_origin.unwrap_or((column_x, block_y));
                let content_height = float_height.max(spec.publisher_height.unwrap_or(0.0));
                // A shrink-to-fit float narrowed its content; its inner
                // wrappers' frames narrow by the same amount.
                let shrink = float_plan
                    .and_then(|plan| plan.floats[index])
                    .map_or(0, |planned| planned.content_width.saturating_sub(spec.content_width));
                let wrappers: Vec<_> = float_plan
                    .and_then(|plan| plan.inner_wrappers.get(&index))
                    .map_or(&[][..], Vec::as_slice)
                    .iter()
                    .map(|wrapper| crate::float_layout::InnerWrapper {
                        box_width: wrapper.box_width.saturating_sub(shrink).max(1),
                        content_width: wrapper.content_width.saturating_sub(shrink).max(1),
                        ..*wrapper
                    })
                    .collect();
                let wrapper_bottom_extent = wrappers
                    .iter()
                    .map(|wrapper| wrapper.child_margin_after + wrapper.edges.inset(2) as f32)
                    .sum::<f32>();
                let bottom = block_y
                    + content_height
                    + wrapper_bottom_extent
                    + spec.child_margin_after
                    + spec.edges.inset(2) as f32
                    + spec.edges.margin[2] as f32;
                if !bottom.is_finite() || bottom > settings.chapter_height_limit() {
                    return Err(Box::new(crate::PageContentTooTall));
                }
                float_flow.record(spec, outer_x, outer_top, bottom)?;
                float_fills.extend(crate::float_layout::fills(spec, outer_x, outer_top, bottom));
                let owner_content_left = spec.edges.content_left(outer_x);
                for (index, &wrapper) in wrappers.iter().enumerate() {
                    let wrapper_left = wrappers[..index]
                        .iter()
                        .fold(owner_content_left, |left, parent| {
                            parent.edges.content_left(left)
                        });
                    let wrapper_top_offset = wrappers[index..]
                        .iter()
                        .map(|nested| nested.child_margin_before + nested.edges.inset(0) as f32)
                        .sum::<f32>();
                    let wrapper_bottom_offset = wrappers[index..]
                        .iter()
                        .map(|nested| nested.child_margin_after + nested.edges.inset(2) as f32)
                        .sum::<f32>();
                    float_fills.extend(crate::float_layout::inner_wrapper_fills(
                        wrapper,
                        wrapper_left,
                        block_y - wrapper_top_offset,
                        block_y + content_height + wrapper_bottom_offset,
                    ));
                }
                y = flow_y;
            }
            float_fills.append(&mut nested_float_fills);
            if floating_table
                .as_ref()
                .is_some_and(|(end, _)| *end == slot + 1)
            {
                let (_, placement) = floating_table.take().unwrap();
                let mut bottom = row_flow.end(y);
                while table_alignment.ends_before(None) {
                    bottom = table_alignment.finish(
                        bottom,
                        &mut chapter,
                        &mut lines,
                        fill_positions.as_deref_mut().unwrap_or_default(),
                        borders.as_ref(),
                        &mut positions,
                    );
                    row_flow = Default::default();
                }
                y = placement.finish(&mut float_flow, bottom, settings.text_height() as f32)?;
                row_flow = Default::default();
            }
        }

        while virtual_allowed && let Some(virtual_block) = virtual_blocks.next() {
            if let Some((paragraph, mut virtual_lines, bottom)) = virtual_raw_paragraph(
                source,
                virtual_block,
                flow,
                styles,
                &mut context,
                &mut fonts,
                settings,
                user_rules,
                y,
                outer_width,
            ) && lines.len().saturating_add(virtual_lines.len()) <= MAX_LINES
            {
                y = bottom;
                trailing_gap = 0.0;
                lines.append(&mut virtual_lines);
                chapter.paragraphs.push(paragraph);
            }
        }

        while table_alignment.ends_before(None) {
            y = table_alignment.finish(
                row_flow.end(y),
                &mut chapter,
                &mut lines,
                fill_positions.as_deref_mut().unwrap_or_default(),
                borders.as_ref(),
                &mut positions,
            );
            row_flow = Default::default();
        }
        if chapter.float_geometry
            || source
                .blocks
                .iter()
                .any(|b| column_for(b, publisher_boxes.as_deref()).is_some())
        {
            chapter.paragraphs.sort_by(|a, b| a.y.total_cmp(&b.y));
        }
        let mut maximum = 0.0_f32;
        for p in &mut chapter.paragraphs {
            maximum = maximum.max(p.bottom).max(p.hit_bottom());
            p.max_bottom = maximum;
        }
        if let Some(mut points) = fill_positions {
            if let Some(indices) = order {
                let mut canonical = vec![(0.0, 0.0); points.len()];
                for (&index, point) in indices.iter().zip(points) {
                    canonical[index] = point;
                }
                points = canonical;
            }
            chapter.padded_backgrounds = crate::vertical_padding::fills(
                source,
                styles,
                publisher_boxes.as_deref(),
                &points,
                settings,
                |element| {
                    fitted_padding_elements.contains(&element)
                        || float_owners
                            .as_ref()
                            .is_some_and(|owners| owners.get(element).copied().unwrap_or(false))
                },
            );
        }
        chapter
            .in_page_table_extents
            .extend(in_page_tables.into_iter().filter_map(|key| {
                let extent = positions.outer_extent(key)?;
                (extent.start.is_finite() && extent.end.is_finite() && extent.start < extent.end)
                    .then_some((key, crate::footnotes::in_page::TableCopy::Grid(extent)))
            }));
        if let Some(b) = &borders {
            positions.backgrounds(
                b,
                source,
                &table_flow,
                publisher_boxes.as_deref(),
                styles,
                outer_width,
                settings.font_size,
                &mut chapter.padded_backgrounds,
            );
            if let Some(boxes) = &publisher_boxes {
                chapter.table_frames = positions.finish_except(b, boxes, |element| {
                    fitted_padding_elements.contains(&element)
                });
            }
        }
        chapter.table_frames.extend(caption_frames);
        chapter.table_frames.extend(inline_note_frames);

        let mut host_paints: Vec<_> = empty_host_paints.into_iter().collect();
        host_paints.sort_by_key(|(element, _)| *element);
        for (element, paint) in host_paints {
            let style = &styles[element];
            if matches!(source.elements[element].tag.as_str(), "td" | "th") {
                // Native table positions own cell backgrounds and border paint.
                continue;
            }
            if !style.flow.painted || !paint.top.is_finite() || paint.bottom <= paint.top {
                continue;
            }
            if let Some(gray) = style.background {
                empty_fills.push(crate::vertical_padding::Fill::rectangle(
                    element,
                    paint.left..paint.right,
                    paint.top,
                    paint.bottom,
                    gray,
                ));
            }
            let host_width = publisher_boxes
                .as_deref()
                .map_or(outer_width, |boxes| boxes[element].outer_width);
            if let Some(borders) = &style.borders {
                let border_top = paint.top.round();
                let border_bottom = paint.bottom.round();
                for (index, border) in borders.iter().enumerate() {
                    let Some((gray, alpha)) = border.gray else {
                        continue;
                    };
                    if matches!(
                        border.pattern,
                        crate::book_style::borders::Pattern::None
                            | crate::book_style::borders::Pattern::Hidden
                    ) {
                        continue;
                    }
                    let width = border
                        .width
                        .box_pixels_with_settings(host_width, &settings)
                        .round()
                        .clamp(0.0, outer_width as f32) as u32;
                    if width == 0 {
                        continue;
                    }
                    let fill = match index {
                        0 => Some((
                            paint.left..paint.right,
                            border_top..(border_top + width as f32).min(border_bottom),
                        )),
                        1 => Some((
                            paint.right.saturating_sub(width).max(paint.left)..paint.right,
                            border_top..border_bottom,
                        )),
                        2 => Some((
                            paint.left..paint.right,
                            (border_bottom - width as f32).max(border_top)..border_bottom,
                        )),
                        3 => Some((
                            paint.left..paint.left.saturating_add(width).min(paint.right),
                            border_top..border_bottom,
                        )),
                        _ => None,
                    };
                    if let Some((columns, rows)) = fill
                        && columns.start < columns.end
                        && rows.start < rows.end
                    {
                        empty_fills.push(crate::vertical_padding::Fill::patterned_rectangle(
                            element,
                            columns,
                            rows.start,
                            rows.end,
                            gray,
                            border.pattern,
                            alpha,
                            index % 2 == 1,
                            index as u8,
                        ));
                    }
                }
            }
        }
        chapter.padded_backgrounds.extend(caption_fills);
        chapter.padded_backgrounds.extend(inline_note_fills);
        if order.is_some() || borders.is_some() {
            chapter.padded_backgrounds.sort_by_key(|f| f.element);
        }
        chapter.padded_backgrounds.extend(float_fills);
        chapter.padded_backgrounds.extend(empty_fills);
        chapter
            .publisher_height_spaces
            .sort_by(|a, b| a.start.total_cmp(&b.start));
        chapter
            .fitted_height_tails
            .sort_by(|a, b| a.closing.start.total_cmp(&b.closing.start));
        let painted = chapter
            .table_frames
            .iter()
            .map(|f| f.bottom())
            .chain(
                chapter
                    .padded_backgrounds
                    .iter()
                    .map(|f| f.painted_bottom()),
            )
            .fold(0., f32::max);
        let extent = float_flow.finish((row_flow.end(y) - trailing_gap).max(painted).max(0.0));
        if !extent.is_finite() || extent > settings.chapter_height_limit() {
            return Err("The chapter exceeds the Parley height limit".into());
        }
        Ok((chapter, lines, extent))
    }

    pub(crate) fn physical_break_runs(&self) -> &[crate::publisher_breaks::PositionedRun] {
        &self.physical_break_runs
    }

    pub(crate) fn publisher_height_spaces(&self) -> &[Range<f32>] {
        &self.publisher_height_spaces
    }

    pub(crate) fn fitted_height_tails(
        &self,
    ) -> &[crate::publisher_padding::fit_content::HeightTail] {
        &self.fitted_height_tails
    }

    /// Last conservative paint bound. Parley's paragraph height also includes leading
    /// and layout lines after a final hard break, which can overflow onto a blank page.
    pub(crate) fn last_paint_bottom(&self, source: &Source) -> f32 {
        if let Some(index) = &self.window_index {
            return index.painted_bottom();
        }
        let artwork = self
            .illustrations
            .iter()
            .map(|art| art.y + art.display.1 as f32)
            .chain(self.table_frames.iter().map(|frame| frame.bottom()))
            .chain(self.markers.iter().map(|marker| marker.bottom))
            .chain(self.padded_backgrounds.iter().map(|f| f.painted_bottom()))
            .fold(0.0, f32::max);
        for paragraph in self.paragraphs.iter().rev() {
            if paragraph.background.is_some_and(|gray| gray < 255)
                || paragraph.fitted.is_some_and(|fit| {
                    (fit.vertical_padding != [0; 2] || fit.desired_height.is_some())
                        && fit.strokes[1..]
                            .iter()
                            .any(|stroke| stroke.width > 0 && stroke.gray.is_some())
                })
            {
                return artwork.max(paragraph.bottom);
            }
            let Ok(index) = source
                .blocks
                .binary_search_by_key(&paragraph.key, |block| block.key)
            else {
                return artwork.max(paragraph.bottom);
            };
            if paragraph.raw_binding.is_some() {
                // Blank lines are meaningful in preformatted content and
                // must remain reachable even when they paint no glyphs.
                return artwork.max(if paragraph.is_verified_raw(&source.blocks[index]) {
                    paragraph.text_bottom
                } else {
                    paragraph.bottom
                });
            }
            let text = paragraph
                .flow
                .as_ref()
                .map_or(source.blocks[index].text.as_str(), |flow| flow.text());
            let text = paragraph
                .joined_note
                .as_ref()
                .map_or(text, |note| note.text.as_str());
            let text = paragraph
                .inline_text
                .as_ref()
                .map_or(text, |boxed| boxed.text.as_str());
            let ruby = paragraph
                .ruby
                .iter()
                .map(|reading| paragraph.y + reading.bottom)
                .fold(artwork, f32::max);
            for line in paragraph.layout.lines().rev() {
                // An empty box (a rule drawn as a border) has no source text
                // behind its layout line.
                if text
                    .get(line.text_range())
                    .is_some_and(|line_text| line_text.chars().any(|ch| !ch.is_whitespace()))
                    || line.items().any(|item| matches!(item,
                        PositionedLayoutItem::GlyphRun(run) if run.advance() > 0.0 && run.style().brush.decoration != TextDecoration::default()))
                    || (paragraph.inline_text.is_some()
                        && line.items().any(|item| matches!(item, PositionedLayoutItem::InlineBox(_))))
                {
                    return ruby.max(paragraph.y + line.metrics().content_block_max_coord);
                }
            }
            if ruby > artwork {
                return ruby;
            }
        }
        artwork
    }

    pub(crate) fn is_windowed(&self) -> bool {
        self.window_index.is_some()
    }

    pub(crate) fn source_at(
        &self,
        x: f32,
        y: f32,
        visible: &Range<f32>,
        inside_columns: bool,
    ) -> Option<(usize, usize)> {
        let start = self.paragraphs.partition_point(|p| p.max_bottom <= y);
        let mut candidates = self.paragraphs[start..]
            .iter()
            .take_while(|p| p.text_top() <= y)
            .filter(|p| {
                p.hit_bottom() > y
                    && p.hit_columns().contains(&x)
                    && (inside_columns || p.allows_margin_hits())
            });
        let hit = |paragraph: &Paragraph| {
            use crate::flow_projection::Affinity::After;
            let lx = x - paragraph.x;
            let ly = y - paragraph.y;
            let text_box = paragraph.text_box_at(lx, ly);
            let child = text_box.map(|(child, _)| child);
            let child_origin = text_box.map_or([0.0, 0.0], |(_, origin)| origin);
            let inner_initial = child.and_then(|child| {
                child.inner_initial_at(lx - child_origin[0], ly - child_origin[1])
            });
            let (layout, origin) = match (child, inner_initial) {
                (Some(child), Some(initial)) => (
                    &initial.layout,
                    [child_origin[0] + initial.x, child_origin[1] + initial.y],
                ),
                (Some(child), None) => (&child.layout, child_origin),
                (None, None) => (&paragraph.layout, [0.0, 0.0]),
                (None, Some(_)) => unreachable!("an inner initial requires its owner box"),
            };
            let (cluster, _) =
                parley::Cluster::from_point_exact(layout, lx - origin[0], ly - origin[1])?;
            let line = cluster.line();
            let metrics = line.metrics();
            let top = paragraph.y + origin[1];
            let ink = top + metrics.content_block_min_coord..top + metrics.content_block_max_coord;
            // Clearance can postpone a paragraph's first line while its origin
            // remains above a table. Parley snaps hits in that gap to the line.
            if ink.end <= visible.start
                || ink.start >= visible.end
                || self.float_geometry && !ink.contains(&y)
            {
                return None;
            }
            let offset = cluster.text_range().start;
            let offset = match (child, inner_initial) {
                (Some(child), Some(initial)) => {
                    child.source_offset(initial.source.start + offset, After)?
                }
                (Some(child), None) => child.source_offset(offset, After)?,
                (None, None) => paragraph.visible_text_offset(offset, After)?,
                (None, Some(_)) => unreachable!("an inner initial requires its owner box"),
            };
            paragraph.source_location(offset, After)
        };
        if self.float_geometry {
            candidates.find_map(hit)
        } else {
            candidates.next().and_then(hit)
        }
    }

    pub(crate) fn uses_float_geometry(&self) -> bool {
        self.float_geometry
    }

    pub(crate) fn uses_joined_notes(&self) -> bool {
        self.paragraphs
            .iter()
            .any(|paragraph| paragraph.joined_note.is_some())
    }

    pub(crate) fn limitations(&self) -> &[String] {
        &self.limitations
    }

    pub(crate) fn pagination_rtl_blocks(&self) -> HashSet<usize> {
        self.paragraphs
            .iter()
            .filter(|paragraph| paragraph.layout.is_rtl())
            .map(|paragraph| paragraph.key)
            .collect()
    }

    /// The bottom edge of artwork assigned to each ordinary source line. In-page
    /// pagination can cut only where the whole illustration belongs to one band.
    pub(crate) fn pagination_artwork_bottoms(
        &self,
        lines: &[Line],
    ) -> Option<std::collections::BTreeMap<usize, f32>> {
        if self.note_table_fit_failed {
            return None;
        }
        let mut bottoms = std::collections::BTreeMap::<_, f32>::new();
        for image in &self.illustrations {
            let (owner, top) = image.render_line?;
            let first = lines.partition_point(|line| line.top < top - 0.01);
            let (offset, line) = lines[first..]
                .iter()
                .enumerate()
                .take_while(|(_, line)| line.top <= top + 0.01)
                .find(|(_, line)| line.block == owner)?;
            // Drawing rounds the image position relative to the page's origin.
            if (image.y - line.top).round() < 0.0 {
                return None;
            }
            let bottom = image.y + image.display.1 as f32;
            bottoms
                .entry(first + offset)
                .and_modify(|extent| *extent = extent.max(bottom))
                .or_insert(bottom);
        }
        Some(bottoms)
    }

    pub(crate) fn image_top(&self, key: usize, ordinal: usize) -> Option<f32> {
        self.illustrations
            .iter()
            .find(|image| image.block == key && image.source_index == ordinal)
            .map(|image| image.y)
    }

    pub(crate) fn nested_text_top(&self, key: usize, source_offset: usize) -> Option<f32> {
        let paragraph = self
            .paragraphs
            .iter()
            .find(|paragraph| paragraph.key == key)?;
        let inline = paragraph.inline_text.as_ref()?;
        Some(paragraph.y + inline.nested_source_top(source_offset)?)
    }

    pub(crate) fn image_source_on_line(&self, key: usize, top: f32) -> Option<(usize, usize)> {
        self.illustrations
            .iter()
            .find(|image| {
                image
                    .render_line
                    .is_some_and(|(owner, line_top)| owner == key && (line_top - top).abs() < 0.01)
            })
            .map(|image| (image.block, image.source_index))
    }

    pub(crate) fn illustration_at(
        &self,
        range: Range<f32>,
        settings: Settings,
        x: f32,
        y: f32,
    ) -> Option<&str> {
        self.visible_illustrations(range, settings)
            .find_map(|(path, cols, rows)| {
                (x >= cols.start as f32
                    && x < cols.end as f32
                    && y >= rows.start as f32
                    && y < rows.end as f32)
                    .then_some(path)
            })
    }

    pub(crate) fn mathml_at(
        &self,
        range: Range<f32>,
        settings: Settings,
        x: f32,
        y: f32,
    ) -> Option<(usize, usize)> {
        self.visible_artwork(range, settings)
            .find_map(|(image, columns, rows)| {
                (image.mathml
                    && image.painted
                    && x >= columns.start as f32
                    && x < columns.end as f32
                    && y >= rows.start as f32
                    && y < rows.end as f32)
                    .then_some((image.block, image.source_index))
            })
    }

    pub(crate) fn mathml_selection_bounds(
        &self,
        range: Range<f32>,
        settings: Settings,
        block: usize,
        source_index: usize,
    ) -> Option<(Range<usize>, Range<usize>)> {
        self.visible_artwork(range, settings)
            .find_map(|(image, columns, rows)| {
                (image.mathml
                    && image.painted
                    && image.block == block
                    && image.source_index == source_index)
                    .then_some((columns, rows))
            })
    }

    pub(crate) fn has_mathml_illustration(&self, block: usize, source_index: usize) -> bool {
        self.illustrations.iter().any(|image| {
            image.mathml
                && image.painted
                && image.block == block
                && image.source_index == source_index
        })
    }

    pub(crate) fn visible_illustrations(
        &self,
        range: Range<f32>,
        settings: Settings,
    ) -> impl Iterator<Item = (&str, Range<usize>, Range<usize>)> {
        self.visible_artwork(range, settings)
            .filter_map(|(image, cols, rows)| Some((image.path.as_deref()?, cols, rows)))
    }

    pub(crate) fn image_link_at(
        &self,
        range: Range<f32>,
        settings: Settings,
        x: f32,
        y: f32,
    ) -> Option<&str> {
        self.image_link_context_at(range, settings, x, y)
            .map(|(_, _, href)| href)
    }

    pub(crate) fn image_link_context_at(
        &self,
        range: Range<f32>,
        settings: Settings,
        x: f32,
        y: f32,
    ) -> Option<(usize, usize, &str)> {
        self.visible_artwork(range, settings)
            .find_map(|(image, cols, rows)| {
                if x >= cols.start as f32
                    && x < cols.end as f32
                    && y >= rows.start as f32
                    && y < rows.end as f32
                {
                    image
                        .link
                        .as_deref()
                        .map(|href| (image.block, image.source_index, href))
                } else {
                    None
                }
            })
    }

    pub(crate) fn image_links(
        &self,
        range: Range<f32>,
        settings: Settings,
    ) -> impl Iterator<Item = (&str, &str)> {
        self.visible_artwork(range, settings)
            .filter_map(|(image, _, _)| Some((image.label.as_str(), image.link.as_deref()?)))
    }

    pub(crate) fn image_link_regions(
        &self,
        range: Range<f32>,
        settings: Settings,
    ) -> impl Iterator<Item = (&str, Range<usize>, Range<usize>)> {
        self.visible_artwork(range, settings)
            .filter_map(|(image, cols, rows)| Some((image.link.as_deref()?, cols, rows)))
    }

    /// Fraction of the rendered leaf covered by visible illustration bounds.
    /// KOReader uses the drawn image surface divided by the page buffer surface.
    pub(crate) fn visible_picture_coverage(&self, range: Range<f32>, settings: Settings) -> f32 {
        let width = settings.width as usize;
        let height = settings.height as usize;
        let surface = (width as u64).saturating_mul(height as u64);
        if surface == 0 {
            return 0.0;
        }

        let drawn = self
            .visible_artwork(range, settings)
            .map(|(_, columns, rows)| {
                let left = columns.start.min(width);
                let right = columns.end.min(width);
                let top = rows.start.min(height);
                let bottom = rows.end.min(height);
                (right.saturating_sub(left) as u64)
                    .saturating_mul(bottom.saturating_sub(top) as u64)
            })
            .fold(0u64, u64::saturating_add);
        drawn as f32 / surface as f32
    }

    fn visible_artwork(
        &self,
        range: Range<f32>,
        settings: Settings,
    ) -> impl Iterator<Item = (&Illustration, Range<usize>, Range<usize>)> {
        let height = visible_rows(&range, settings) as i32;
        self.illustrations.iter().filter_map(move |illustration| {
            let (left, top) = illustration.origin_signed(range.start, &settings.text_columns());
            let image_left = i64::from(left);
            let image_right = image_left + i64::from(illustration.display.0);
            let columns_start = image_left.max(0).min(i64::from(settings.width)) as usize;
            let columns_end = image_right.max(0).min(i64::from(settings.width)) as usize;
            if columns_start >= columns_end {
                return None;
            }
            let rows = top.max(0)..(top + illustration.display.1 as i32).min(height);
            if rows.is_empty() {
                return None;
            }
            let margin = settings.top_margin() as usize;
            Some((
                illustration,
                columns_start..columns_end,
                margin + rows.start as usize..margin + rows.end as usize,
            ))
        })
    }

    #[cfg(feature = "kindle")]
    pub(crate) fn illustration_counts(&self) -> (usize, usize) {
        let decoded = self
            .illustrations
            .iter()
            .filter(|art| art.path.is_some())
            .count();
        (decoded, self.illustrations.len() - decoded)
    }

    pub(crate) fn has_illustration(&self, path: &str) -> bool {
        self.illustrations
            .iter()
            .any(|illustration| illustration.path.as_deref() == Some(path))
    }

    pub(crate) fn paragraphs_in(&self, page: Range<f32>) -> impl Iterator<Item = &Paragraph> {
        let start = self
            .paragraphs
            .partition_point(|paragraph| paragraph.max_bottom <= page.start);
        self.paragraphs[start..]
            .iter()
            .take_while(move |paragraph| paragraph.text_top() < page.end)
            .filter(move |p| p.hit_bottom() > page.start)
    }

    pub(crate) fn paragraphs(&self) -> &[Paragraph] {
        &self.paragraphs
    }

    pub fn capture(&mut self, range: Range<f32>, settings: Settings) -> Result<Vec<u8>> {
        if let Some(index) = self.window_index.as_ref() {
            let page = index
                .page_for_bounds(&range)
                .ok_or("The long chapter page window is unavailable")?;
            let required_batches = index
                .page_batch_range(page)
                .ok_or("The long chapter page batches are unavailable")?;
            let window_covers_page = self.window_batches.as_ref().is_some_and(|cached| {
                cached.start <= required_batches.start && required_batches.end <= cached.end
            });
            if !window_covers_page {
                let cancelled = std::sync::atomic::AtomicBool::new(false);
                let replay = index.replay_page(page, &cancelled)?;
                let count = replay
                    .batches
                    .iter()
                    .try_fold(0usize, |total, batch| {
                        total.checked_add(batch.paragraphs.len())
                    })
                    .ok_or("The long chapter page is too large")?;
                let mut paragraphs = Vec::new();
                paragraphs
                    .try_reserve_exact(count)
                    .map_err(|_| "The long chapter page cannot be reserved")?;
                for batch in replay.batches {
                    paragraphs.extend(batch.paragraphs);
                }
                self.paragraphs = paragraphs;
                self.window_batches = Some(required_batches);
            }
        }
        self.glyphs.begin_paint();
        let visible_height = visible_rows(&range, settings);
        let mut frame = vec![255; (settings.width * settings.height) as usize];
        let stride = settings.width as usize;
        let columns = settings.text_columns();
        let margin = columns.start;
        let top = settings.top_margin() as usize;
        let page = &mut frame[top * stride..(top + visible_height) * stride];
        for fill in &self.padded_backgrounds {
            fill.paint(page, stride, margin, &range);
        }

        let index = self
            .paragraphs
            .partition_point(|paragraph| paragraph.max_bottom <= range.start);
        for paragraph in &self.paragraphs[index..] {
            if paragraph.painted_top() >= range.end {
                break;
            }
            if paragraph.bottom <= range.start {
                continue;
            }
            let paint_columns = paragraph.paint_columns(settings);
            let paint_x = paragraph.x + (margin as f32 - paint_columns.start as f32);
            if let Some(gray) = paragraph.background {
                let top = (paragraph.painted_top() - range.start).floor().max(0.0) as usize;
                let bottom = ((paragraph.bottom - range.start).ceil() as usize).min(visible_height);
                let band = paragraph.background_columns(settings);
                for row in top.min(bottom)..bottom {
                    page[row * stride + band.start..row * stride + band.end].fill(gray);
                }
            }
            paragraph.paint_fitted_border(page, settings, &range);
            let decoration_fragments = paragraph
                .inline_text
                .as_ref()
                .map(|text| text.decoration_fragments(&paragraph.layout))
                .unwrap_or_default();
            for fragment in &decoration_fragments {
                if let Some(gray) = fragment.gray {
                    let limit = paint_columns.len() as f32;
                    let left = (paint_x + fragment.x0).round().clamp(0.0, limit) as usize;
                    let right = (paint_x + fragment.x1).round().clamp(0.0, limit) as usize;
                    let top = (paragraph.y + fragment.y0 - range.start)
                        .floor()
                        .clamp(0.0, visible_height as f32) as usize;
                    let bottom = (paragraph.y + fragment.y1 - range.start)
                        .ceil()
                        .clamp(0.0, visible_height as f32)
                        as usize;
                    if left < right {
                        for row in top..bottom {
                            let offset = row * stride + paint_columns.start;
                            page[offset + left..offset + right].fill(gray);
                        }
                    }
                }
            }
            for line in paragraph.layout.lines() {
                // Page membership follows the pagination band, so a line whose glyphs
                // overflow a tight line box is not repeated as a sliver on the next page.
                let (band_top, band_bottom) = line_page_band(line.metrics());
                if paragraph.y + band_bottom <= range.start {
                    continue;
                }
                if paragraph.y + band_top >= range.end {
                    break;
                }
                for item in line.items() {
                    if let PositionedLayoutItem::GlyphRun(run) = item {
                        paint_text_run(
                            &mut self.glyphs,
                            page,
                            settings,
                            &paint_columns,
                            (paint_x, paragraph.y - range.start),
                            &run,
                            paragraph.background,
                        );
                    }
                }
            }
            for fragment in decoration_fragments {
                paint_inline_box_borders(
                    page,
                    stride,
                    &paint_columns,
                    paint_x,
                    fragment.x0,
                    fragment.x1,
                    paragraph.y + fragment.y0,
                    paragraph.y + fragment.y1,
                    fragment.border,
                    &range,
                );
            }
            if let Some(boxed) = &paragraph.inline_text {
                for child in &boxed.boxes {
                    paint_text_box(
                        &mut self.glyphs,
                        page,
                        stride,
                        &paint_columns,
                        paint_x,
                        paragraph.y,
                        &range,
                        visible_height,
                        settings,
                        child,
                    );
                }
            }
            for overlay in &paragraph.ruby {
                if !overlay.painted {
                    continue;
                }
                if paragraph.y + overlay.top >= range.end
                    || paragraph.y + overlay.bottom <= range.start
                {
                    continue;
                }
                if let Some(gray) = overlay.background {
                    let limit = columns.len() as f32;
                    let left = columns.start
                        + (paragraph.x + overlay.x).floor().clamp(0.0, limit) as usize;
                    let right = columns.start
                        + (paragraph.x + overlay.x + overlay.layout.width())
                            .ceil()
                            .clamp(0.0, limit) as usize;
                    let top = (paragraph.y + overlay.top - range.start)
                        .floor()
                        .clamp(0.0, visible_height as f32) as usize;
                    let bottom = (paragraph.y + overlay.bottom - range.start)
                        .ceil()
                        .clamp(0.0, visible_height as f32)
                        as usize;
                    if left < right {
                        for row in top..bottom {
                            page[row * stride + left..row * stride + right].fill(gray);
                        }
                    }
                }
                for item in overlay.layout.lines().flat_map(|line| line.items()) {
                    if let PositionedLayoutItem::GlyphRun(run) = item {
                        self.glyphs.draw_run(
                            page,
                            stride,
                            &columns,
                            (
                                paragraph.x + overlay.x,
                                paragraph.y + overlay.y - range.start,
                            ),
                            &run,
                            settings.text_contrast,
                            settings.font_gamma_index,
                        );
                    }
                }
            }
        }

        for marker in &self.markers {
            if !marker.painted {
                continue;
            }
            if marker.top >= range.end || marker.bottom <= range.start {
                continue;
            }
            match &marker.paint {
                MarkerPaint::Text { y, layout } => {
                    for item in layout.lines().flat_map(|line| line.items()) {
                        if let PositionedLayoutItem::GlyphRun(run) = item {
                            self.glyphs.draw_run(
                                page,
                                stride,
                                &columns,
                                (marker.x, *y - range.start),
                                &run,
                                settings.text_contrast,
                                settings.font_gamma_index,
                            );
                        }
                    }
                }
                MarkerPaint::Shape(kind) => draw_bullet(
                    page,
                    stride,
                    margin as f32 + marker.x,
                    marker.top - range.start,
                    marker.bottom - marker.top,
                    *kind,
                ),
            }
        }

        for illustration in &self.illustrations {
            illustration.draw(page, &range, stride, &columns);
        }
        for stroke in &self.table_frames {
            stroke.paint(page, stride, &columns, &range);
        }
        self.glyphs.check_paint()?;
        Ok(frame)
    }
}

fn paint_text_box(
    glyphs: &mut GlyphCache,
    page: &mut [u8],
    stride: usize,
    columns: &Range<usize>,
    paint_x: f32,
    origin_y: f32,
    range: &Range<f32>,
    visible_height: usize,
    settings: Settings,
    child: &inline_blocks::TextBox,
) {
    let (horizontal, vertical) = child.painted_bounds();
    let top = origin_y + vertical.start;
    let bottom = origin_y + vertical.end;
    if bottom <= range.start || top >= range.end {
        return;
    }
    let inner_decorations = child.inner_decoration_fragments();
    if let Some(gray) = child.background() {
        let width = columns.len() as f32;
        let left = (paint_x + horizontal.start).round().clamp(0.0, width) as usize;
        let right = (paint_x + horizontal.end).round().clamp(0.0, width) as usize;
        let top = (top - range.start)
            .floor()
            .clamp(0.0, visible_height as f32) as usize;
        let bottom = (bottom - range.start)
            .ceil()
            .clamp(0.0, visible_height as f32) as usize;
        for row in top..bottom {
            let offset = row * stride + columns.start;
            page[offset + left..offset + right].fill(gray);
        }
    }
    paint_inline_box_borders(
        page,
        stride,
        columns,
        paint_x,
        horizontal.start,
        horizontal.end,
        top,
        bottom,
        child.borders(),
        range,
    );
    for fragment in &inner_decorations {
        let Some(gray) = fragment.gray else {
            continue;
        };
        let limit = columns.len() as f32;
        let left = (paint_x + child.x + fragment.x0).round().clamp(0.0, limit) as usize;
        let right = (paint_x + child.x + fragment.x1).round().clamp(0.0, limit) as usize;
        let fragment_top = (origin_y + child.y + fragment.y0 - range.start)
            .floor()
            .clamp(0.0, visible_height as f32) as usize;
        let fragment_bottom = (origin_y + child.y + fragment.y1 - range.start)
            .ceil()
            .clamp(0.0, visible_height as f32) as usize;
        if left < right {
            for row in fragment_top..fragment_bottom {
                let offset = row * stride + columns.start;
                page[offset + left..offset + right].fill(gray);
            }
        }
    }
    for item in child.layout.lines().flat_map(|line| line.items()) {
        if let PositionedLayoutItem::GlyphRun(run) = item {
            paint_text_run(
                glyphs,
                page,
                settings,
                columns,
                (paint_x + child.x, origin_y + child.y - range.start),
                &run,
                None,
            );
        }
    }
    for initial in child.inner_initial_letters() {
        for item in initial.layout.lines().flat_map(|line| line.items()) {
            if let PositionedLayoutItem::GlyphRun(run) = item {
                paint_text_run(
                    glyphs,
                    page,
                    settings,
                    columns,
                    (
                        paint_x + child.x + initial.x,
                        origin_y + child.y + initial.y - range.start,
                    ),
                    &run,
                    None,
                );
            }
        }
    }
    for fragment in inner_decorations {
        paint_inline_box_borders(
            page,
            stride,
            columns,
            paint_x + child.x,
            fragment.x0,
            fragment.x1,
            origin_y + child.y + fragment.y0,
            origin_y + child.y + fragment.y1,
            fragment.border,
            range,
        );
    }
    for overlay in &child.ruby {
        let overlay_top = origin_y + child.y + overlay.top;
        let overlay_bottom = origin_y + child.y + overlay.bottom;
        if !overlay.painted || overlay_top >= range.end || overlay_bottom <= range.start {
            continue;
        }
        let overlay_x = paint_x + child.x + overlay.x;
        if let Some(gray) = overlay.background {
            let limit = columns.len() as f32;
            let left = columns.start + overlay_x.floor().clamp(0.0, limit) as usize;
            let right = columns.start
                + (overlay_x + overlay.layout.width())
                    .ceil()
                    .clamp(0.0, limit) as usize;
            let top = (overlay_top - range.start)
                .floor()
                .clamp(0.0, visible_height as f32) as usize;
            let bottom = (overlay_bottom - range.start)
                .ceil()
                .clamp(0.0, visible_height as f32) as usize;
            if left < right {
                for row in top..bottom {
                    page[row * stride + left..row * stride + right].fill(gray);
                }
            }
        }
        for item in overlay.layout.lines().flat_map(|line| line.items()) {
            if let PositionedLayoutItem::GlyphRun(run) = item {
                glyphs.draw_run(
                    page,
                    stride,
                    columns,
                    (overlay_x, origin_y + child.y + overlay.y - range.start),
                    &run,
                    settings.text_contrast,
                    settings.font_gamma_index,
                );
            }
        }
    }
    for nested in child.inner_boxes() {
        paint_text_box(
            glyphs,
            page,
            stride,
            columns,
            paint_x + child.x,
            origin_y + child.y,
            range,
            visible_height,
            settings,
            nested,
        );
    }
}

fn paint_inline_box_borders(
    page: &mut [u8],
    stride: usize,
    columns: &Range<usize>,
    origin_x: f32,
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
    edges: [crate::table_borders::Stroke; 4],
    range: &Range<f32>,
) {
    use crate::book_style::borders::Pattern;

    let x0 = (origin_x + left).floor() as i64;
    let x1 = (origin_x + right).ceil() as i64;
    let y0 = top.floor() as i64;
    let y1 = bottom.ceil() as i64;
    let max_x = columns.len() as i64;
    let max_y = (page.len() / stride) as i64;
    let page_y0 = range.start.floor() as i64;
    let draw = |page: &mut [u8],
                x_start: i64,
                x_end: i64,
                y_start: i64,
                y_end: i64,
                edge: crate::table_borders::Stroke,
                horizontal: bool,
                side: usize| {
        let Some((base_gray, alpha)) = edge.gray else {
            return;
        };
        let gray = edge.pattern.gray_for_side(base_gray, side);
        let width = i64::from(edge.width);
        if width == 0 || matches!(edge.pattern, Pattern::None | Pattern::Hidden) {
            return;
        }
        let pattern_x_origin = x_start;
        let pattern_y_origin = y_start;
        let x_start = x_start.clamp(0, max_x);
        let x_end = x_end.clamp(0, max_x);
        let row_start = (y_start - page_y0).clamp(0, max_y);
        let row_end = (y_end - page_y0).clamp(0, max_y);
        for row in row_start..row_end {
            let absolute_y = page_y0 + row;
            let offset = row as usize * stride + columns.start;
            for x in x_start..x_end {
                let (across, along) = if horizontal {
                    (absolute_y - pattern_y_origin, x - pattern_x_origin)
                } else {
                    (x - pattern_x_origin, absolute_y - pattern_y_origin)
                };
                let painted = match edge.pattern {
                    Pattern::None | Pattern::Hidden => false,
                    Pattern::Double if width >= 3 => {
                        let inner = (width + 1) / 3;
                        across < inner || across >= width - inner
                    }
                    Pattern::Dotted => along.rem_euclid(2 * width) < width,
                    Pattern::Dashed => along.rem_euclid(6 * width) < 3 * width,
                    Pattern::Solid | Pattern::Double | Pattern::Inset | Pattern::Outset => true,
                };
                if painted {
                    let pixel = &mut page[offset + x as usize];
                    *pixel = ((u32::from(gray) * u32::from(alpha)
                        + u32::from(*pixel) * u32::from(255 - alpha)
                        + 127)
                        / 255) as u8;
                }
            }
        }
    };

    let top_width = i64::from(edges[0].width).min(y1 - y0);
    let right_width = i64::from(edges[1].width).min(x1 - x0);
    let bottom_width = i64::from(edges[2].width).min(y1 - y0);
    let left_width = i64::from(edges[3].width).min(x1 - x0);
    draw(page, x0, x1, y0, y0 + top_width, edges[0], true, 0);
    draw(page, x1 - right_width, x1, y0, y1, edges[1], false, 1);
    draw(page, x0, x1, y1 - bottom_width, y1, edges[2], true, 2);
    draw(page, x0, x0 + left_width, y0, y1, edges[3], false, 3);
}

#[cfg(test)]
mod inline_box_border_tests {
    use super::paint_inline_box_borders;
    use crate::{book_style::borders::Pattern, table_borders::Stroke};

    #[test]
    fn solid_inline_box_border_paints_around_the_padded_content() {
        let stride = 20;
        let mut page = vec![255; stride * stride];
        let edge = Stroke {
            width: 2,
            pattern: Pattern::Solid,
            gray: Some((0, 255)),
        };
        paint_inline_box_borders(
            &mut page,
            stride,
            &(0..stride),
            0.0,
            5.0,
            15.0,
            5.0,
            15.0,
            [edge; 4],
            &(0.0..20.0),
        );

        assert!((5..15).all(|x| page[5 * stride + x] == 0));
        assert!((5..15).all(|y| page[y * stride + 5] == 0));
        assert_eq!(page[10 * stride + 10], 255);
    }
}

/// The vertical band a text line occupies for pagination and page painting: its glyph area
/// (`content_block_*`) clipped to its line box (`block_*`).
///
/// When `line-height` is smaller than the font's ascent plus descent (publisher CSS such as
/// `body { line-height: 1.2em }`, or Reader's 1.35 default with Noto Serif), the glyph areas
/// of neighbouring lines overlap while their line boxes only touch. Paginating on glyph areas
/// fused every line of a paragraph into one unbreakable block: pages ended early, and a
/// paragraph taller than a page failed its whole chapter. Line boxes never overlap, so pages
/// break between lines, as in CREngine. Glyphs still draw in full; only page membership and
/// the page edges use this band.
pub(crate) fn line_page_band(metrics: &parley::LineMetrics) -> (f32, f32) {
    let top = metrics.content_block_min_coord.max(metrics.block_min_coord);
    let bottom = metrics.content_block_max_coord.min(metrics.block_max_coord);
    if bottom > top {
        (top, bottom)
    } else {
        // A degenerate line box (for example `line-height: 0`) keeps the glyph area.
        (
            metrics.content_block_min_coord,
            metrics.content_block_max_coord,
        )
    }
}

fn visible_rows(range: &Range<f32>, settings: Settings) -> usize {
    (range.end - range.start)
        .ceil()
        .clamp(1.0, settings.text_height() as f32) as usize
}

fn paint_text_run(
    glyphs: &mut GlyphCache,
    page: &mut [u8],
    settings: Settings,
    columns: &Range<usize>,
    (x, y): (f32, f32),
    run: &parley::GlyphRun<'_, PaintBrush>,
    block_background: Option<u8>,
) {
    let stride = settings.width as usize;
    let visible_height = page.len() / stride;
    if !run.style().brush.painted {
        return;
    }
    // The paragraph's own fill already covers its box; painting it again per
    // run would carry it past the box with a justified line's trailing space.
    if let Some(gray) = run
        .style()
        .brush
        .background
        .filter(|&gray| Some(gray) != block_background)
    {
        let metrics = run.run().font_metrics();
        let baseline = y + run.baseline();
        let limit = columns.len() as f32;
        let left = columns.start + (x + run.offset()).floor().clamp(0.0, limit) as usize;
        let right =
            columns.start + (x + run.offset() + run.advance()).ceil().clamp(0.0, limit) as usize;
        let top = (baseline - metrics.ascent)
            .floor()
            .clamp(0.0, visible_height as f32) as usize;
        let bottom = (baseline + metrics.descent)
            .ceil()
            .clamp(0.0, visible_height as f32) as usize;
        if left < right && top < bottom {
            for row in top..bottom {
                page[row * stride + left..row * stride + right].fill(gray);
            }
        }
    }
    // Glyph ink can overhang its advance (italics lean past the line end), so
    // glyphs clip at the page rather than the text column: the overhang reaches
    // the empty margin as in KOReader. Backgrounds and decorations keep the
    // column clip. The origin moves with the wider clip, so positions are kept.
    glyphs.draw_run(
        page,
        stride,
        &(0..stride),
        (x + columns.start as f32, y),
        run,
        settings.text_contrast,
        settings.font_gamma_index,
    );
    let decoration = run.style().brush.decoration;
    if decoration != TextDecoration::default() {
        let metrics = run.run().font_metrics();
        let thickness = metrics.underline_size.round().clamp(1.0, 12.0);
        let baseline = y + run.baseline();
        let rows = [
            decoration
                .underline
                .then_some(baseline - metrics.underline_offset),
            decoration
                .overline
                .then_some(baseline - metrics.ascent + thickness),
            decoration
                .strike
                .then_some(baseline - run.run().font_size() * 2.0 / 7.0),
        ];
        let limit = columns.len() as f32;
        let x0 = columns.start + (x + run.offset()).floor().clamp(0.0, limit) as usize;
        let x1 =
            columns.start + (x + run.offset() + run.advance()).ceil().clamp(0.0, limit) as usize;
        for y in rows.into_iter().flatten() {
            let start = y.round().clamp(0.0, visible_height as f32) as usize;
            let end = (y.round() + thickness).clamp(0.0, visible_height as f32) as usize;
            for row in start..end {
                let brush = run.style().brush;
                let ink = brush.link_ink.or_else(|| {
                    if settings.text_contrast {
                        None
                    } else {
                        brush.text_ink
                    }
                });
                page[row * stride + x0..row * stride + x1].fill(ink.unwrap_or(48));
            }
        }
    }
}

#[derive(Clone, Copy, Default)]
struct LineIndent {
    common: u32,
    amount: f32,
    hanging: bool,
}

impl LineIndent {
    #[cfg(test)]
    fn resolve(style: &Style, content_width: u32, width: u32, font: f32, marker: u32) -> Self {
        Self::with_grid_inner(style, content_width, width, font, marker, None, None)
    }

    fn resolve_with_settings(
        style: &Style,
        content_width: u32,
        width: u32,
        settings: Settings,
        marker: u32,
    ) -> Self {
        Self::with_grid_inner(
            style,
            content_width,
            width,
            settings.font_size,
            marker,
            None,
            Some(&settings),
        )
    }

    fn with_grid_settings(
        style: &Style,
        content_width: u32,
        width: u32,
        settings: Settings,
        marker: u32,
        unit: Option<u32>,
    ) -> Self {
        Self::with_grid_inner(
            style,
            content_width,
            width,
            settings.font_size,
            marker,
            unit,
            Some(&settings),
        )
    }

    fn with_grid_inner(
        style: &Style,
        content_width: u32,
        width: u32,
        font: f32,
        marker: u32,
        unit: Option<u32>,
        settings: Option<&Settings>,
    ) -> Self {
        // Keep enough of the column for a word or glyph, even for malformed
        // publisher lengths. An outdent at the reading margin uses the first
        // available column and shifts the other lines inward (as CREngine does
        // when page overflow is disabled). This also protects adjacent cells.
        let limit = (width as f32 - font.min(width as f32 / 2.0)).max(0.0);
        let indent_font = unit.map_or(font, |unit| unit as f32);
        // On the CJK grid an em is one grid cell, so resolve against the cell
        // even when reader settings would otherwise supply the font size.
        let settings = settings.filter(|_| unit.is_none());
        let requested = settings.map_or_else(
            || style.text_indent.pixels(content_width, indent_font),
            |settings| {
                style
                    .text_indent
                    .pixels_with_settings(content_width, settings)
            },
        );
        let css = if requested < 0.0 {
            settings.map_or_else(
                || style.text_indent.box_pixels(content_width, indent_font),
                |settings| {
                    style
                        .text_indent
                        .box_pixels_with_settings(content_width, settings)
                },
            )
        } else {
            requested
        };
        let css = unit.map_or(css, |unit| cjk_width::grid_indent(css, width, unit));
        let css = css.clamp(-limit, limit);
        let (first, rest) = if style.text_indent.hanging {
            (0.0, marker as f32 + css)
        } else {
            (css, marker as f32)
        };
        let outside = first.min(rest).min(0.0);
        let first = (first - outside).clamp(0.0, limit);
        let rest = (rest - outside).clamp(0.0, limit);
        Self {
            common: first.min(rest).round() as u32,
            amount: (first - rest).abs(),
            hanging: rest > first,
        }
    }
}

#[cfg(test)]
fn layout_paragraph(
    context: &mut LayoutContext<PaintBrush>,
    fonts: &mut FontContext,
    block: &Block,
    width: u32,
    settings: Settings,
    styles: &[Style],
) -> (Layout<PaintBrush>, Vec<RubyOverlay>) {
    let input = LayoutBlock::identity(block);
    let indent = LineIndent::resolve(&styles[block.element], width, width, settings.font_size, 0);
    layout_with_images(
        context,
        fonts,
        &input,
        width - indent.common,
        settings,
        styles,
        &[],
        indent,
        &crate::user_hyphenation::Rules::default(),
        None,
    )
}

fn layout_with_images(
    context: &mut LayoutContext<PaintBrush>,
    fonts: &mut FontContext,
    block: &LayoutBlock<'_>,
    width: u32,
    settings: Settings,
    styles: &[Style],
    images: &[parley::InlineBox],
    indent: LineIndent,
    user_rules: &crate::user_hyphenation::Rules,
    contour: Option<crate::float_layout::Contour>,
) -> (Layout<PaintBrush>, Vec<RubyOverlay>) {
    layout_with_images_and_alignment_ranges(
        context,
        fonts,
        block,
        width,
        settings,
        styles,
        images,
        indent,
        user_rules,
        contour,
        &[],
    )
}

fn layout_with_images_and_alignment_ranges(
    context: &mut LayoutContext<PaintBrush>,
    fonts: &mut FontContext,
    block: &LayoutBlock<'_>,
    width: u32,
    settings: Settings,
    styles: &[Style],
    images: &[parley::InlineBox],
    indent: LineIndent,
    user_rules: &crate::user_hyphenation::Rules,
    contour: Option<crate::float_layout::Contour>,
    alignment_ranges: &[AlignmentRange],
) -> (Layout<PaintBrush>, Vec<RubyOverlay>) {
    layout_with_images_and_alignment_and_indent_ranges(
        context,
        fonts,
        block,
        width,
        settings,
        styles,
        images,
        indent,
        user_rules,
        contour,
        alignment_ranges,
        &[],
    )
}

/// First-line indent ranges for a joined multi-block float: one range per
/// styled run, carrying a paragraph's own indent on the run that starts it.
#[allow(clippy::too_many_arguments)]
fn joined_float_indent_ranges(
    block: &LayoutBlock<'_>,
    source: &Source,
    styles: &[Style],
    first_block: usize,
    breaks: &[usize],
    slots: &[(usize, usize)],
    indent_base: u32,
    settings: &Settings,
) -> Vec<IndentRange> {
    let indent_of = |source_block: usize| {
        source.blocks.get(source_block).map_or(0.0, |block| {
            let indent = &styles[block.element].text_indent;
            if indent.hanging {
                0.0
            } else {
                indent
                    .box_pixels_with_settings(indent_base, settings)
                    .max(0.0)
            }
        })
    };
    let paragraph_start = |offset: usize| {
        if offset == 0 {
            Some(first_block)
        } else {
            breaks
                .iter()
                .zip(slots)
                .find(|(separator, _)| **separator + 1 == offset)
                .map(|(_, (_, next))| *next)
        }
    };
    let mut started = std::collections::HashSet::new();
    block
        .styled_text
        .iter()
        .map(|run| {
            let amount = paragraph_start(run.bytes.start)
                .filter(|_| started.insert(run.bytes.start))
                .map_or(0.0, indent_of);
            IndentRange {
                range: run.bytes.clone(),
                amount,
                left_inset: 0.0,
                right_inset: 0.0,
                options: parley::IndentOptions::default(),
            }
        })
        .collect()
}

pub(super) fn layout_with_images_and_alignment_and_indent_ranges(
    context: &mut LayoutContext<PaintBrush>,
    fonts: &mut FontContext,
    block: &LayoutBlock<'_>,
    width: u32,
    settings: Settings,
    styles: &[Style],
    images: &[parley::InlineBox],
    indent: LineIndent,
    user_rules: &crate::user_hyphenation::Rules,
    contour: Option<crate::float_layout::Contour>,
    alignment_ranges: &[AlignmentRange],
    indent_ranges: &[IndentRange],
) -> (Layout<PaintBrush>, Vec<RubyOverlay>) {
    let automatic = crate::hyphenation::with_user_rules_text(
        block.text,
        &block.styled_text,
        styles,
        settings,
        user_rules,
    );
    let mut layout = make_paragraph_with_alignment_and_indent_ranges(
        context,
        fonts,
        block,
        Some(width),
        settings,
        styles,
        &[],
        images,
        alignment_ranges,
        indent_ranges,
        false,
        indent,
        &automatic,
        contour,
    );
    // Some embedded fonts have ascenders and descenders taller than the publisher's
    // line advance. A long paragraph can then have no page break between full lines.
    let fit_font_metrics = overlaps_entire_page(&layout, settings.text_height() as f32);
    if fit_font_metrics {
        drop(layout);
        layout = make_paragraph_with_alignment_and_indent_ranges(
            context,
            fonts,
            block,
            Some(width),
            settings,
            styles,
            &[],
            images,
            alignment_ranges,
            indent_ranges,
            true,
            indent,
            &automatic,
            contour,
        );
    }
    let mut candidates = Vec::new();
    for ruby in block.ruby.iter() {
        if ruby.bytes.len() > MAX_RUBY_BASE_BYTES {
            continue;
        }
        let Some((_, line, base_top, base_bottom)) = base_geometry(&layout, &ruby.bytes) else {
            continue;
        };
        // The rt element owns its own font declarations; its ID was retained
        // in the source projection without adding anything to canonical text.
        let style = &styles[ruby.element];
        let annotation = make_annotation(
            context,
            fonts,
            &ruby.annotation,
            ruby.language,
            style,
            settings,
        );
        let Some(annotation_line) = annotation.get(0) else {
            continue;
        };
        if annotation.len() != 1
            || !annotation.width().is_finite()
            || annotation.width() > width as f32
        {
            continue;
        }
        if annotation_line.items().any(|item| match item {
            PositionedLayoutItem::GlyphRun(run) => {
                run.positioned_glyphs().any(|glyph| glyph.id == 0)
            }
            PositionedLayoutItem::InlineBox(_) => true,
        }) {
            continue;
        }
        let ink = annotation_line.metrics();
        let height = ink.content_block_max_coord - ink.content_block_min_coord;
        let base = layout.get(line).unwrap();
        let base_glyph_height = (base_bottom - base_top).max(0.0);
        let line_height = base.metrics().line_height.max(base_glyph_height) + 2.0 * (height + 4.0);
        if line_height > settings.text_height() as f32 {
            continue;
        }
        candidates.push(RubyCandidate {
            bytes: ruby.bytes.clone(),
            layout: annotation,
            line_height,
            painted: ruby.painted,
            background: if ruby.painted {
                ruby.background
                    .or_else(|| style.background.filter(|_| style.flow.painted))
            } else {
                None
            },
            // Our simple ruby extraction has one annotation row per base;
            // CRE's first alternating row is over the base.
            under: style.ruby_position == RubyPosition::Under,
        });
    }
    if candidates.is_empty() {
        return (layout, Vec::new());
    }
    drop(layout);
    let layout = make_paragraph(
        context,
        fonts,
        block,
        Some(width),
        settings,
        styles,
        &candidates,
        images,
        fit_font_metrics,
        indent,
        &automatic,
        contour,
    );
    let mut overlays: Vec<RubyOverlay> = Vec::new();
    for candidate in candidates {
        let Some((base, index, base_top, base_bottom)) = base_geometry(&layout, &candidate.bytes)
        else {
            continue;
        };
        let ink = *candidate.layout.get(0).unwrap().metrics();
        let annotation_width = candidate.layout.width();
        let line = layout.get(index).unwrap();
        let metrics = line.metrics();
        let height = ink.content_block_max_coord - ink.content_block_min_coord;
        let (top, bottom) = if candidate.under {
            let top = base_bottom + 2.0;
            (top, top + height)
        } else {
            let bottom = base_top - 2.0;
            (bottom - height, bottom)
        };
        if top < metrics.block_min_coord
            || bottom > metrics.block_max_coord
            || annotation_width > width as f32
        {
            continue;
        }
        let Some(x) = ruby_position(
            base,
            annotation_width,
            width as f32,
            index,
            candidate.painted,
            top,
            bottom,
            &overlays,
        ) else {
            continue;
        };
        overlays.push(RubyOverlay {
            line: index,
            x,
            y: top - ink.content_block_min_coord,
            top,
            bottom,
            layout: candidate.layout,
            painted: candidate.painted,
            background: candidate.background,
        });
    }
    overlays.sort_by_key(|overlay| overlay.line);
    (layout, overlays)
}

fn base_geometry(
    layout: &Layout<PaintBrush>,
    bytes: &Range<usize>,
) -> Option<(BoundingBox, usize, f32, f32)> {
    let start = Cursor::from_byte_index(layout, bytes.start, Affinity::Downstream);
    let end = Cursor::from_byte_index(layout, bytes.end, Affinity::Upstream);
    if start.index() != bytes.start || end.index() != bytes.end {
        return None;
    }
    let mut result = None;
    let mut multiple = false;
    Selection::new(start, end).geometry_with(layout, |bounds, line| {
        multiple |= result.replace((bounds, line)).is_some();
    });
    let (mut bounds, row) = result?;
    let line = layout.get(row)?;
    let text = line.text_range();
    if multiple || text.start > bytes.start || bytes.end > text.end {
        return None;
    }
    let mut top = line.metrics().content_block_min_coord;
    let mut bottom = line.metrics().content_block_max_coord;
    let mut glyph_top = f32::INFINITY;
    let mut glyph_bottom = f32::NEG_INFINITY;
    // Selection can include a preceding inline box at the first selected
    // cluster. Use only the base text glyphs for ruby placement, while still
    // trimming artwork away from the horizontal base bounds.
    for item in line.items() {
        match item {
            PositionedLayoutItem::InlineBox(art) => {
                let left = f64::from(art.x);
                let right = f64::from(art.x + art.width);
                if left < bounds.x1 && right > bounds.x0 {
                    // Cursor selection geometry can begin a fraction of a
                    // pixel before an inline image at the same source
                    // boundary. Treat a one-pixel edge sliver as rounding,
                    // then exclude the artwork from the ruby base bounds.
                    if left <= bounds.x0 + 1.0 {
                        bounds.x0 = right;
                    } else if right >= bounds.x1 - 1.0 {
                        bounds.x1 = left;
                    } else {
                        return None;
                    }
                }
            }
            PositionedLayoutItem::GlyphRun(glyphs) => {
                let run = glyphs.run();
                let text = run.text_range();
                if text.start < bytes.end && bytes.start < text.end {
                    glyph_top = glyph_top.min(glyphs.baseline() - run.font_metrics().ascent);
                    glyph_bottom = glyph_bottom.max(glyphs.baseline() + run.font_metrics().descent);
                }
            }
        }
    }
    if glyph_top.is_finite() {
        top = glyph_top;
    }
    if glyph_bottom.is_finite() {
        bottom = glyph_bottom;
    }
    (bounds.width() > 0.0).then_some((bounds, row, top, bottom))
}

/// Rasterize typographic bullets geometrically so a book font lacking U+25E6 cannot show tofu.
fn draw_bullet(
    page: &mut [u8],
    stride: usize,
    left: f32,
    top: f32,
    diameter: f32,
    kind: crate::list_marker::MarkerKind,
) {
    use crate::list_marker::MarkerKind;
    let radius = diameter * 0.5;
    let inner = (radius - (diameter * 0.16).max(1.0)).max(0.0);
    for y in
        top.floor().max(0.0) as usize..((top + diameter).ceil() as usize).min(page.len() / stride)
    {
        for x in left.floor().max(0.0) as usize..((left + diameter).ceil() as usize).min(stride) {
            let mut hits = 0;
            for dy in [0.25, 0.75] {
                for dx in [0.25, 0.75] {
                    let px = x as f32 + dx - left;
                    let py = y as f32 + dy - top;
                    let distance = (px - radius).powi(2) + (py - radius).powi(2);
                    let inside = match kind {
                        MarkerKind::Square => {
                            px >= 0.0 && px < diameter && py >= 0.0 && py < diameter
                        }
                        MarkerKind::Circle => {
                            distance <= radius * radius && distance >= inner * inner
                        }
                        _ => distance <= radius * radius,
                    };
                    hits += u16::from(inside);
                }
            }
            let pixel = &mut page[y * stride + x];
            *pixel = (u16::from(*pixel) * (4 - hits) / 4) as u8;
        }
    }
}

/// Element indices are in document order, so a nested list can inherit its parent's complete inset.
fn list_insets(
    source: &Source,
    styles: &[Style],
    settings: Settings,
    flow: &ChapterFlow,
    context: &mut LayoutContext<PaintBrush>,
    fonts: &mut FontContext,
) -> HashMap<usize, (f32, f32)> {
    let font_size = settings.font_size;
    let mut groups = std::collections::BTreeMap::new();
    for block in &source.blocks {
        if let Some(item) = block.list_item.filter(|item| item.first) {
            let style = &styles[item.element];
            let (_, _, width) =
                groups
                    .entry(item.group)
                    .or_insert((item.parent_group, item.depth, 0.0_f32));
            if style.marker_position == crate::list_marker::MarkerPosition::Outside
                && let Some(label) = flow
                    .ordinal(item)
                    .and_then(|ordinal| style.marker.label(ordinal))
            {
                let size = if settings.logical_font_size.is_some() {
                    settings.styled_font(style.size_scale)
                } else {
                    font_size * style.size_scale
                };
                // CREngine sizes the marker gutter from the widest marker's
                // real width; the painted marker is followed by an EN SPACE.
                let measured =
                    marker_layout(context, fonts, &label, style, settings, size).full_width();
                let estimate = if measured.is_finite() && measured > 0.0 {
                    measured + size * 0.5
                } else {
                    size * (0.76 * label.chars().count() as f32 + 0.46)
                };
                *width = width.max(estimate);
            }
        }
    }
    let mut result = HashMap::new();
    for (group, (parent, depth, width)) in groups {
        let inherited = parent.map_or(0.0, |id| {
            result
                .get(&id)
                .map(|(inherited, own)| inherited + own)
                .unwrap_or(font_size * 1.3 * (depth - 1) as f32)
        });
        result.insert(group, (inherited, width));
    }
    result
}

fn marker_layout(
    context: &mut LayoutContext<PaintBrush>,
    fonts: &mut FontContext,
    text: &str,
    style: &Style,
    settings: Settings,
    size: f32,
) -> Layout<PaintBrush> {
    let mut builder = context.ranged_builder(fonts, text, 1.0, true);
    let font_weights = style.font_weights.clone();
    let weight_spacing = move |font: &parley::FontData, requested: f32, size: f32| {
        crate::font_synthesis::strength(font, requested, size, &font_weights)
    };
    builder.set_font_weight_spacing(Some(&weight_spacing));
    let cjk_spacing = cjk_width::policy(text, settings.cjk_width_percent);
    if let Some(policy) = &cjk_spacing {
        builder.set_cluster_spacing(Some(policy));
    }
    let family: FontFamily<'_> = if settings.override_fonts {
        GenericFamily::Serif.into()
    } else {
        style.font_family.layout()
    };
    builder.push_default(StyleProperty::FontFamily(family));
    builder.push_default(StyleProperty::FontSize(size));
    if let Some(axes) = optical_axes(style, settings, size) {
        builder.push_default(StyleProperty::FontVariations(axes.as_slice().into()));
    }
    builder.push_default(StyleProperty::FontWeight(FontWeight::new(
        crate::font_render::font_weight(
            if settings.bold_text && style.font_weight < FontWeight::BOLD {
                FontWeight::BOLD.value()
            } else {
                style.font_weight.value()
            },
            settings.font_weight_delta,
        ),
    )));
    builder.push_default(StyleProperty::FontStyle(style.font_style));
    let mut layout = builder.build(text);
    layout.break_all_lines(None);
    layout
}

fn effective_letter_spacing(style: &Style, settings: Settings) -> f32 {
    let publisher = style.letter_spacing.pixels_with_settings(0, &settings);
    let publisher = if publisher.is_finite() {
        publisher.clamp(-1.0, 128.0)
    } else {
        0.0
    };
    // Match the existing reader control's safe negative tracking floor.
    (settings.letter_spacing + publisher).max(-1.0)
}

fn effective_word_spacing(style: &Style, settings: Settings) -> f32 {
    let publisher = style.word_spacing.pixels_with_settings(0, &settings);
    let publisher = if publisher.is_finite() {
        publisher.clamp(0.0, 128.0)
    } else {
        0.0
    };
    let legacy = if settings.percent_word_spacing.is_none() {
        settings.word_spacing
    } else {
        0.0
    };
    legacy + publisher
}

fn optical_axes(style: &Style, settings: Settings, pixels: f32) -> Option<[FontVariation; 1]> {
    if !style.optical_sizing || settings.render_dpi < 100 || !pixels.is_finite() || pixels <= 0.0 {
        return None;
    }
    let points = pixels * 72.0 / f32::from(settings.render_dpi);
    points
        .is_finite()
        .then(|| [FontVariation::new(Tag::new(b"opsz"), points)])
}

fn make_annotation(
    context: &mut LayoutContext<PaintBrush>,
    fonts: &mut FontContext,
    text: &str,
    language: Option<Language>,
    style: &Style,
    settings: Settings,
) -> Layout<PaintBrush> {
    let mut builder = context.ranged_builder(fonts, text, 1.0, true);
    let font_weights = style.font_weights.clone();
    let weight_spacing = move |font: &parley::FontData, requested: f32, size: f32| {
        crate::font_synthesis::strength(font, requested, size, &font_weights)
    };
    builder.set_font_weight_spacing(Some(&weight_spacing));
    let cjk_spacing = cjk_width::policy(text, settings.cjk_width_percent);
    if let Some(policy) = &cjk_spacing {
        builder.set_cluster_spacing(Some(policy));
    }
    apply_kerning(&mut builder, settings.effective_font_kerning_mode());
    if !style.common_ligatures
        || style.ligature_extras != LigatureExtras::default()
        || style.variant_caps != VariantCaps::Normal
        || style.variant_numeric != VariantNumeric::default()
        || style.variant_east_asian != VariantEastAsian::default()
        || style.variant_position != VariantPosition::Normal
        || style.variant_historical
    {
        let features = shaping_with_variants(
            settings.effective_font_kerning_mode(),
            style.common_ligatures,
            style.ligature_extras,
            style.variant_caps,
            style.variant_numeric,
            style.variant_east_asian,
            style.variant_position,
            style.variant_historical,
        );
        builder.push_default(StyleProperty::FontFeatures(features.as_slice().into()));
    }
    let family: FontFamily<'_> = if settings.override_fonts {
        GenericFamily::Serif.into()
    } else {
        style.font_family.layout()
    };
    builder.push_default(StyleProperty::FontFamily(family));
    let spacing = effective_letter_spacing(style, settings);
    if spacing != 0.0 {
        builder.push_default(StyleProperty::LetterSpacing(spacing));
    }
    builder.push_default(StyleProperty::Locale(language));
    builder.push_default(StyleProperty::FontStyle(style.font_style));
    builder.push_default(StyleProperty::FontWeight(FontWeight::new(
        crate::font_render::font_weight(
            if settings.bold_text {
                style.font_weight.value().max(FontWeight::BOLD.value())
            } else {
                style.font_weight.value()
            },
            settings.font_weight_delta,
        ),
    )));
    let scale = if style.ruby_size_explicit {
        style.size_scale
    } else {
        style.size_scale * 0.48
    };
    let annotation_size = if settings.logical_font_size.is_some() {
        settings.styled_font(scale)
    } else {
        (settings.font_size * scale).clamp(8.0, 84.0)
    };
    builder.push_default(StyleProperty::FontSize(annotation_size));
    if let Some(axes) = optical_axes(style, settings, annotation_size) {
        builder.push_default(StyleProperty::FontVariations(axes.as_slice().into()));
    }
    let mut layout = builder.build(text);
    layout.break_all_lines(None);
    layout
}

fn overlaps_entire_page(layout: &Layout<PaintBrush>, page_height: f32) -> bool {
    if layout.len() < 2 {
        return false;
    }
    let mut start = 0.0;
    let mut end = f32::NEG_INFINITY;
    for line in layout.lines() {
        // Merge exactly as the paginator does: by pagination band, not glyph area.
        let (top, bottom) = line_page_band(line.metrics());
        if top >= end {
            start = top;
            end = bottom;
        } else {
            end = end.max(bottom);
            if end - start > page_height {
                return true;
            }
        }
    }
    false
}

fn virtual_plain_geometry(
    style: &Style,
    width: u32,
    settings: Settings,
    allow_background: bool,
) -> bool {
    !style.flow.suppressed
        && style.flow.painted
        && style.float_side.is_none()
        && style.clear == Default::default()
        && style.padding == [crate::book_style::CssLength::default(); 2]
        && style.vertical_padding == [crate::book_style::CssLength::default(); 2]
        && style.vertical_margin == [crate::book_style::CssLength::default(); 2]
        && style.horizontal_margin.iter().all(|margin| {
            matches!(margin,
            crate::book_style::BoxMargin::Length(length) if *length == Default::default())
        })
        && style.page_breaks == Default::default()
        && style.borders.is_none()
        && style.image_width.is_none()
        && style.image_height.is_none()
        && style.min_width.is_none()
        && style.min_height.is_none()
        && style.text_indent.pixels_with_settings(width, &settings) == 0.0
        && !style.text_indent.hanging
        && style.generated.is_none()
        && style.first_letter.is_none()
        && style.first_line.is_none()
        && (allow_background || style.background.is_none())
}

/// Shape a whitespace-only preformatted candidate without adding it to the
/// canonical block vector. Unsupported placement/style returns no projection.
fn virtual_raw_paragraph(
    source: &Source,
    block: &crate::source::Block,
    flow: &ChapterFlow,
    styles: &[Style],
    context: &mut LayoutContext<PaintBrush>,
    fonts: &mut FontContext,
    settings: Settings,
    rules: &crate::user_hyphenation::Rules,
    y: f32,
    width: u32,
) -> Option<(Paragraph, Vec<Line>, f32)> {
    let element = source.elements.get(block.element)?;
    let style = styles.get(block.element)?;
    if element.tag != "pre"
        || !y.is_finite()
        || width == 0
        || style.display != crate::book_style::flow::Display::Block
        || style.writing_mode != crate::book_style::WritingMode::Horizontal
        || !virtual_plain_geometry(style, width, settings, true)
    {
        return None;
    }
    // Only transparent, ordinary block ancestors can be flattened into the
    // current column without changing canonical pagination or box geometry.
    let mut parent = element.parent?;
    for depth in 0..=32 {
        let ancestor = source.elements.get(parent)?;
        let ancestor_style = styles.get(parent)?;
        if !matches!(
            ancestor.tag.as_str(),
            "body" | "div" | "section" | "article" | "main"
        ) || !virtual_plain_geometry(ancestor_style, width, settings, false)
            || (ancestor.tag != "body"
                && ancestor_style.display != crate::book_style::flow::Display::Block)
        {
            return None;
        }
        if ancestor.tag == "body" {
            break;
        }
        if depth == 32 {
            return None;
        }
        parent = ancestor.parent?;
    }
    let view = flow.view(source, block).ok()?;
    let input = flow.layout_block(source, block).ok()?;
    let plan = inline_blocks::raw_whitespace::Plan::new(&input, &view, styles)?;
    let prepared = plan.shape(
        context,
        fonts,
        &input,
        width,
        settings,
        styles,
        LineIndent::default(),
        rules,
    )?;
    let (layout, text, positions, binding, raw_pre_line) = prepared.into_page_parts(block)?;
    if layout.len() == 0 || layout.len() != positions.len() {
        return None;
    }
    let origin = y - layout
        .lines()
        .next()
        .map_or(0.0, |line| line.metrics().content_block_min_coord.min(0.0));
    let mut bottom = origin + layout.height();
    let mut lines = Vec::with_capacity(layout.len());
    for (line, position) in layout.lines().zip(positions) {
        let (band_top, band_bottom) = line_page_band(line.metrics());
        let top = origin + band_top;
        let end = origin + band_bottom;
        if !top.is_finite() || !end.is_finite() || end < top {
            return None;
        }
        bottom = bottom.max(end);
        lines.push(Line {
            block: block.key,
            bytes: 0..0,
            spans: None,
            additional_sources: None,
            raw_whitespace: Some(position),
            top,
            bottom: end,
            page_extension: [0.0; 2],
            missing_glyphs: 0,
        });
    }
    if !bottom.is_finite() || bottom > settings.chapter_height_limit() {
        return None;
    }
    Some((
        Paragraph {
            column: 0.0..width as f32,
            signed_margin: false,
            max_bottom: bottom,
            key: block.key,
            x: 0.0,
            y: origin,
            text_bottom: bottom,
            bottom,
            background: style.background,
            fitted: None,
            layout,
            ruby: Vec::new(),
            flow: None,
            inline_text: Some(text),
            raw_binding: Some(binding),
            raw_pre_line,
            joined_note: None,
        },
        lines,
        bottom,
    ))
}

fn make_paragraph(
    context: &mut LayoutContext<PaintBrush>,
    fonts: &mut FontContext,
    block: &LayoutBlock<'_>,
    width: Option<u32>,
    settings: Settings,
    styles: &[Style],
    ruby: &[RubyCandidate],
    images: &[parley::InlineBox],
    fit_font_metrics: bool,
    indent: LineIndent,
    automatic: &crate::user_hyphenation::Opportunities,
    contour: Option<crate::float_layout::Contour>,
) -> Layout<PaintBrush> {
    make_paragraph_with_alignment_ranges(
        context,
        fonts,
        block,
        width,
        settings,
        styles,
        ruby,
        images,
        &[],
        fit_font_metrics,
        indent,
        automatic,
        contour,
    )
}

fn make_paragraph_with_alignment_ranges(
    context: &mut LayoutContext<PaintBrush>,
    fonts: &mut FontContext,
    block: &LayoutBlock<'_>,
    width: Option<u32>,
    settings: Settings,
    styles: &[Style],
    ruby: &[RubyCandidate],
    images: &[parley::InlineBox],
    alignment_ranges: &[AlignmentRange],
    fit_font_metrics: bool,
    indent: LineIndent,
    automatic: &crate::user_hyphenation::Opportunities,
    contour: Option<crate::float_layout::Contour>,
) -> Layout<PaintBrush> {
    make_paragraph_with_alignment_and_indent_ranges(
        context,
        fonts,
        block,
        width,
        settings,
        styles,
        ruby,
        images,
        alignment_ranges,
        &[],
        fit_font_metrics,
        indent,
        automatic,
        contour,
    )
}

fn make_paragraph_with_alignment_and_indent_ranges(
    context: &mut LayoutContext<PaintBrush>,
    fonts: &mut FontContext,
    block: &LayoutBlock<'_>,
    width: Option<u32>,
    settings: Settings,
    styles: &[Style],
    ruby: &[RubyCandidate],
    images: &[parley::InlineBox],
    alignment_ranges: &[AlignmentRange],
    indent_ranges: &[IndentRange],
    fit_font_metrics: bool,
    indent: LineIndent,
    automatic: &crate::user_hyphenation::Opportunities,
    contour: Option<crate::float_layout::Contour>,
) -> Layout<PaintBrush> {
    first_line::layout(
        block,
        &styles[block.element],
        width.is_some() && images.is_empty(),
        |pass| {
            shape_paragraph(
                context,
                fonts,
                block,
                width,
                settings,
                styles,
                ruby,
                images,
                alignment_ranges,
                indent_ranges,
                fit_font_metrics,
                indent,
                automatic,
                contour,
                pass,
            )
        },
    )
}

// Some scripts and languages need contextual case mapping (for example Greek
// final sigma). Only use a whole-paragraph result when every source scalar and
// grapheme boundary remains exactly representable in the display text.
fn contextual_transformed(block: &LayoutBlock<'_>, styles: &[Style]) -> Option<Option<String>> {
    let transform = styles.get(block.element)?.text_transform;
    if !matches!(
        transform,
        TextTransform::Uppercase | TextTransform::Lowercase
    ) {
        return None;
    }
    let mut previous_end = 0;
    for run in block.styled_text.iter() {
        if run.bytes.start < previous_end
            || run.bytes.end > block.text.len()
            || run.bytes.start > run.bytes.end
            || !block.text.is_char_boundary(run.bytes.start)
            || !block.text.is_char_boundary(run.bytes.end)
            || styles.get(run.element)?.text_transform != transform
            || run.language.or(block.language) != block.language
        {
            return None;
        }
        previous_end = run.bytes.end;
    }
    let parsed_language = match block.language {
        Some(language) => language.as_str().parse(),
        None => "und".parse(),
    };
    let Ok(language) = parsed_language else {
        return Some(None);
    };
    let mapper = icu_casemap::CaseMapper::new();
    let visual = match transform {
        TextTransform::Uppercase => mapper.uppercase_to_string(block.text, &language),
        TextTransform::Lowercase => mapper.lowercase_to_string(block.text, &language),
        _ => return None,
    };
    if visual == block.text {
        return Some(None);
    }
    if visual.len() != block.text.len()
        || !block
            .text
            .char_indices()
            .map(|(offset, _)| offset)
            .eq(visual.char_indices().map(|(offset, _)| offset))
    {
        return Some(None);
    }
    let graphemes = icu_segmenter::GraphemeClusterSegmenter::new();
    if !graphemes
        .segment_str(block.text)
        .eq(graphemes.segment_str(&visual))
    {
        return Some(None);
    }
    Some(Some(visual.into_owned()))
}

// Pseudo and generated styles use the same layout byte ranges as the existing
// first-line passes and source projection. ASCII keeps casing one-to-one.
fn pseudo_ascii_transformed(
    block: &LayoutBlock<'_>,
    styles: &[Style],
    pass: first_line::Pass,
) -> Option<String> {
    if !block.text.is_ascii() {
        return None;
    }
    let locale_sensitive = |language: Option<Language>| {
        language.is_some_and(|language| {
            [
                "tr", "tur", "az", "aze", "crh", "lt", "lit", "nl", "nld", "dut",
            ]
            .iter()
            .any(|tag| language.language().eq_ignore_ascii_case(tag))
        })
    };
    if locale_sensitive(block.language)
        || block.styled_text.iter().any(|run| {
            locale_sensitive(run.language) || run.language.or(block.language) != block.language
        })
    {
        return None;
    }
    let base = styles.get(block.element)?;
    let first_end = pass.styled_end(block.text);
    if first_end > block.text.len() || !block.text.is_char_boundary(first_end) {
        return None;
    }
    let mut modes = vec![base.text_transform; block.text.len()];
    let mut covered = vec![false; block.text.len()];
    if let Some(line) = base.first_line.as_ref().filter(|_| first_end > 0) {
        modes[..first_end].fill(line.apply(base).text_transform);
    }
    let first_style = |style: &Style| {
        style
            .first_line
            .as_deref()
            .filter(|line| line.host == block.element)
            .map(|line| line.apply(style))
    };
    let mut previous_end = 0;
    for run in block.styled_text.iter() {
        if run.bytes.start < previous_end
            || run.bytes.start > run.bytes.end
            || run.bytes.end > modes.len()
        {
            return None;
        }
        let style = styles.get(run.element)?;
        modes[run.bytes.clone()].fill(style.text_transform);
        covered[run.bytes.clone()].fill(true);
        let first_part = run.bytes.start..run.bytes.end.min(first_end);
        if !first_part.is_empty() {
            let transformed = first_style(style).map_or(style.text_transform, |s| s.text_transform);
            modes[first_part].fill(transformed);
        }
        previous_end = run.bytes.end;
    }
    let mut generated_end = 0;
    let mut source_run = 0;
    for generated in block.generated {
        if generated.bytes.start < generated_end
            || generated.bytes.start > generated.bytes.end
            || generated.bytes.end > modes.len()
        {
            return None;
        }
        while block
            .styled_text
            .get(source_run)
            .is_some_and(|run| run.bytes.end <= generated.bytes.start)
        {
            source_run += 1;
        }
        if block
            .styled_text
            .get(source_run)
            .is_some_and(|run| run.bytes.start < generated.bytes.end)
        {
            return None;
        }
        modes[generated.bytes.clone()].fill(generated.style.text_transform);
        covered[generated.bytes.clone()].fill(true);
        let first_part = generated.bytes.start..generated.bytes.end.min(first_end);
        if !first_part.is_empty() {
            let transformed = generated
                .host
                .and_then(|owner| styles.get(owner))
                .and_then(|owner| owner.first_line.as_deref())
                .filter(|line| line.host == block.element)
                .map(|line| line.apply(generated.style).text_transform)
                .unwrap_or(generated.style.text_transform);
            modes[first_part].fill(transformed);
        }
        generated_end = generated.bytes.end;
    }
    if block
        .text
        .bytes()
        .zip(&covered)
        .any(|(byte, covered)| byte.is_ascii_alphabetic() && !*covered)
    {
        return None;
    }
    if let Some(letter) = &block.first_letter {
        if letter.bytes.start > letter.bytes.end || letter.bytes.end > modes.len() {
            return None;
        }
        if block.generated.iter().any(|generated| {
            generated.bytes.start < letter.bytes.end && letter.bytes.start < generated.bytes.end
        }) {
            return None;
        }
        let style = styles.get(letter.owner)?;
        modes[letter.bytes.clone()].fill(letter.rule.apply(style).text_transform);
        let first_part = letter.bytes.start..letter.bytes.end.min(first_end);
        if !first_part.is_empty() {
            let first = first_style(style);
            modes[first_part].fill(
                letter
                    .rule
                    .apply(first.as_ref().unwrap_or(style))
                    .text_transform,
            );
        }
    }
    if modes.iter().all(|mode| *mode == TextTransform::None) {
        return None;
    }
    let mut starts = vec![false; modes.len()];
    if modes.contains(&TextTransform::Capitalize) {
        for range in crate::selection::word_ranges(block.text) {
            if let Some(start) = starts.get_mut(range.start) {
                *start = true;
            }
        }
    }
    let mut text = block.text.as_bytes().to_vec();
    for (index, byte) in text.iter_mut().enumerate() {
        *byte = match modes[index] {
            TextTransform::None => *byte,
            TextTransform::Uppercase => byte.to_ascii_uppercase(),
            TextTransform::Lowercase => byte.to_ascii_lowercase(),
            TextTransform::Capitalize if starts[index] => byte.to_ascii_uppercase(),
            TextTransform::Capitalize => *byte,
            TextTransform::FullWidth => *byte,
        };
    }
    String::from_utf8(text).ok()
}

// A same-length visual copy keeps every canonical byte boundary intact. Avoid
// synthetic/projection paths until a general many-to-many mapping is available.
fn bounded_transformed(
    block: &LayoutBlock<'_>,
    styles: &[Style],
    pass: first_line::Pass,
) -> Option<String> {
    bounded_transformed_with(block, styles, pass, false)
}

/// `offsets_checked`: the caller accepts only a result that keeps every byte
/// offset, so projected runs and pictures (placed by offset) are safe.
fn bounded_transformed_with(
    block: &LayoutBlock<'_>,
    styles: &[Style],
    pass: first_line::Pass,
    offsets_checked: bool,
) -> Option<String> {
    if block.text.len() > MAX_TEXT_BYTES
        || (!offsets_checked
            && !matches!(
                &block.styled_text,
                crate::flow_view::StyledRuns::Original(_)
            )
            && block.generated.is_empty())
        || !offsets_checked && !block.images.is_empty()
        || !block.ruby.is_empty()
        || !block.bidi_controls.is_empty()
    {
        return None;
    }
    if !block.generated.is_empty()
        || block.first_letter.is_some()
        || styles.get(block.element)?.first_line.is_some()
    {
        return pseudo_ascii_transformed(block, styles, pass);
    }
    if let Some(result) = contextual_transformed(block, styles) {
        // A whole-block mapping that would move offsets (a ligature capitalised
        // to two letters) leaves the offset-preserving pass to map scalars one
        // by one instead.
        if result.is_some() || !offsets_checked {
            return result;
        }
    }
    let locale_sensitive = |language: Option<Language>| {
        language.is_some_and(|language| {
            [
                "tr", "tur", "az", "aze", "crh", "lt", "lit", "nl", "nld", "dut",
            ]
            .iter()
            .any(|tag| language.language().eq_ignore_ascii_case(tag))
        })
    };
    if locale_sensitive(block.language)
        || block
            .styled_text
            .iter()
            .any(|run| locale_sensitive(run.language))
    {
        return None;
    }
    let default = styles.get(block.element)?.text_transform;
    if default == TextTransform::None
        && block.styled_text.iter().all(|run| {
            styles
                .get(run.element)
                .is_some_and(|style| style.text_transform == TextTransform::None)
        })
    {
        return None;
    }
    if !block.text.is_ascii() {
        use icu_properties::{CodePointMapData, props::GeneralCategory};
        let category = CodePointMapData::<GeneralCategory>::new();
        if block.text.chars().any(|ch| {
            matches!(
                category.get(ch),
                GeneralCategory::NonspacingMark
                    | GeneralCategory::SpacingMark
                    | GeneralCategory::EnclosingMark
            )
        }) {
            return None;
        }
    }
    let needs_words = default == TextTransform::Capitalize
        || block.styled_text.iter().any(|run| {
            styles
                .get(run.element)
                .is_some_and(|style| style.text_transform == TextTransform::Capitalize)
        });
    let mut starts = vec![false; if needs_words { block.text.len() } else { 0 }];
    if needs_words {
        for range in crate::selection::word_ranges(block.text) {
            if let Some(start) = starts.get_mut(range.start) {
                *start = true;
            }
        }
    }
    let original = block.text.as_bytes();
    let mut previous_end = 0;
    for run in block.styled_text.iter() {
        if run.bytes.start < previous_end
            || run.bytes.end > original.len()
            || run.bytes.start > run.bytes.end
            || !block.text.is_char_boundary(run.bytes.start)
            || !block.text.is_char_boundary(run.bytes.end)
            || styles.get(run.element).is_none()
        {
            return None;
        }
        previous_end = run.bytes.end;
    }
    let mut result = original.to_vec();
    let mut run_index = 0;
    for (index, ch) in block.text.char_indices() {
        while block
            .styled_text
            .get(run_index)
            .is_some_and(|run| run.bytes.end <= index)
        {
            run_index += 1;
        }
        let transform = match block.styled_text.get(run_index) {
            Some(run) if run.bytes.contains(&index) => styles.get(run.element)?.text_transform,
            _ => default,
        };
        if transform == TextTransform::None {
            continue;
        }
        // Keep each changed scalar in its supported script repertoire. Other
        // scripts, combining sequences and locale-sensitive forms need richer
        // mapping than this one-to-one visual copy can provide.
        let repertoire = |value: char| {
            if value.is_ascii() {
                Some(0)
            } else if ('\u{00a0}'..='\u{024f}').contains(&value) {
                Some(1)
            } else if ('\u{0400}'..='\u{052f}').contains(&value) {
                Some(2)
            } else {
                None
            }
        };
        if transform != TextTransform::FullWidth
            && !ch.is_ascii()
            && repertoire(ch).is_none()
            && !ch.is_whitespace()
            && !matches!(
                ch,
                '\u{2013}'
                    | '\u{2014}'
                    | '\u{2018}'
                    | '\u{2019}'
                    | '\u{201c}'
                    | '\u{201d}'
                    | '\u{2026}'
            )
        {
            // The offset-preserving pass keeps such a scalar as it is (a
            // ligature such as U+FB01 in an uppercase heading), as CREngine's
            // one-to-one case mapping does, instead of dropping the transform.
            if offsets_checked {
                continue;
            }
            return None;
        }
        let uppercase = match transform {
            TextTransform::None => continue,
            TextTransform::Uppercase => true,
            TextTransform::Lowercase => false,
            TextTransform::Capitalize if starts[index] => true,
            TextTransform::Capitalize => continue,
            TextTransform::FullWidth => continue,
        };
        let mut converted = if uppercase {
            ch.to_uppercase().collect::<Vec<_>>()
        } else {
            ch.to_lowercase().collect::<Vec<_>>()
        }
        .into_iter();
        let first = converted.next()?;
        if converted.next().is_some()
            || first.len_utf8() != ch.len_utf8()
            || (first != ch && (repertoire(ch).is_none() || repertoire(ch) != repertoire(first)))
        {
            if offsets_checked {
                continue;
            }
            return None;
        }
        let mut buf = [0; 4];
        let encoded = first.encode_utf8(&mut buf).as_bytes();
        result[index..index + encoded.len()].copy_from_slice(encoded);
    }

    String::from_utf8(result).ok()
}

struct ExpandedText {
    text: String,
    source_text_node_ranges: Vec<Range<usize>>,
    styled_text_ranges: Vec<Range<usize>>,
    automatic_breaks: Vec<usize>,
}

/// Preserve KOReader-style case transformations when a Unicode scalar expands
/// to multiple visual scalars, while projecting source-node, styled-run, and
/// dictionary-break boundaries into the expanded layout string. Keep this path
/// to a plain paragraph with one case transform so unsupported ranges stay canonical.
fn bounded_expanded_case(
    block: &LayoutBlock<'_>,
    styles: &[Style],
    automatic: &crate::user_hyphenation::Opportunities,
) -> Option<ExpandedText> {
    if block.text.len() > MAX_TEXT_BYTES
        || block.text.is_ascii()
        || block.text.chars().any(|character| {
            matches!(
                character,
                '\u{00ad}' | '\u{00a0}' | '\u{2011}' | '\t' | '\n' | '\r'
            )
        })
        || !matches!(
            &block.styled_text,
            crate::flow_view::StyledRuns::Original(_)
        )
        || !block.pseudo_edges.is_empty()
        || !block.generated.is_empty()
        || !block.images.is_empty()
        || !block.ruby.is_empty()
        || !block.bidi_controls.is_empty()
        || !block.text_backgrounds.is_empty()
        || !block.locked_spacing_ranges.is_empty()
        || block.first_line
        || block.first_letter.is_some()
    {
        return None;
    }
    let style = styles.get(block.element)?;
    let transform = style.text_transform;
    if !matches!(
        transform,
        TextTransform::Uppercase | TextTransform::Lowercase | TextTransform::Capitalize
    ) || style.preformatted_spaces
        || style.writing_mode != crate::book_style::WritingMode::Horizontal
        || style.first_line.is_some()
        || block.styled_text.iter().any(|run| {
            run.language.or(block.language) != block.language
                || run.preserve_whitespace != (style.white_space == WhiteSpace::BreakSpaces)
                || styles.get(run.element).is_none_or(|run_style| {
                    run_style.text_transform != transform
                        || run_style.preformatted_spaces
                        || run_style.writing_mode != crate::book_style::WritingMode::Horizontal
                        || run_style.white_space != style.white_space
                        || run_style.first_line.is_some()
                        || run_style.flow.painted != style.flow.painted
                })
        })
    {
        return None;
    }
    let language = match block.language {
        Some(language) => language.as_str().parse(),
        None => "und".parse(),
    };
    let Ok(language) = language else {
        return None;
    };
    let locale_sensitive = block.language.is_some_and(|language| {
        [
            "tr", "tur", "az", "aze", "crh", "lt", "lit", "nl", "nld", "dut",
        ]
        .iter()
        .any(|tag| language.language().eq_ignore_ascii_case(tag))
    });
    if transform == TextTransform::Capitalize && locale_sensitive {
        return None;
    }
    let mut capitalize_starts = vec![false; block.text.len()];
    if transform == TextTransform::Capitalize {
        for range in crate::selection::word_ranges(block.text) {
            if let Some(start) = capitalize_starts.get_mut(range.start) {
                *start = true;
            }
        }
    }
    let mut text = String::with_capacity(block.text.len());
    let mut source_to_layout = vec![usize::MAX; block.text.len() + 1];
    let mut expanded_scalar = false;
    let mapper = icu_casemap::CaseMapper::new();
    for (source_start, character) in block.text.char_indices() {
        let source_end = source_start + character.len_utf8();
        source_to_layout[source_start] = text.len();
        let before = text.len();
        let scalar_transform = match transform {
            TextTransform::Uppercase => TextTransform::Uppercase,
            TextTransform::Lowercase => TextTransform::Lowercase,
            TextTransform::Capitalize if capitalize_starts[source_start] => {
                TextTransform::Uppercase
            }
            TextTransform::Capitalize => TextTransform::None,
            TextTransform::FullWidth => return None,
            TextTransform::None => return None,
        };
        if scalar_transform == TextTransform::None {
            text.push(character);
            source_to_layout[source_end] = text.len();
            continue;
        }
        let mut encoded = [0; 4];
        let source_scalar = character.encode_utf8(&mut encoded);
        let mapped = match scalar_transform {
            TextTransform::Uppercase => mapper.uppercase_to_string(source_scalar, &language),
            TextTransform::Lowercase => mapper.lowercase_to_string(source_scalar, &language),
            _ => return None,
        };
        text.push_str(mapped.as_ref());
        let visual_scalar_count = text[before..].chars().count();
        expanded_scalar |= visual_scalar_count > 1;
        source_to_layout[source_end] = text.len();
    }
    if !expanded_scalar || text.len() > MAX_TEXT_BYTES {
        return None;
    }
    if transform != TextTransform::Capitalize {
        let whole_text = match transform {
            TextTransform::Uppercase => mapper.uppercase_to_string(block.text, &language),
            TextTransform::Lowercase => mapper.lowercase_to_string(block.text, &language),
            _ => return None,
        };
        if whole_text.as_ref() != text.as_str() {
            return None;
        }
    }

    let map_boundary = |source: usize| {
        source_to_layout
            .get(source)
            .copied()
            .filter(|&mapped| mapped != usize::MAX)
    };
    let source_ranges = block.source_text_node_ranges?;
    let mut source_text_node_ranges = Vec::with_capacity(source_ranges.len());
    let mut previous_end = 0;
    for range in source_ranges {
        if range.start > range.end
            || range.end > block.text.len()
            || range.start < previous_end
            || !block.text.is_char_boundary(range.start)
            || !block.text.is_char_boundary(range.end)
        {
            return None;
        }
        previous_end = range.end;
        if range.is_empty() {
            continue;
        }
        source_text_node_ranges.push(map_boundary(range.start)?..map_boundary(range.end)?);
    }
    if source_text_node_ranges.is_empty() {
        return None;
    }
    let mut styled_text_ranges = Vec::new();
    let mut previous_end = 0;
    for run in block.styled_text.iter() {
        if run.bytes.start > run.bytes.end
            || run.bytes.end > block.text.len()
            || run.bytes.start < previous_end
            || !block.text.is_char_boundary(run.bytes.start)
            || !block.text.is_char_boundary(run.bytes.end)
        {
            return None;
        }
        previous_end = run.bytes.end;
        styled_text_ranges.push(map_boundary(run.bytes.start)?..map_boundary(run.bytes.end)?);
    }
    let automatic_breaks = automatic
        .breaks
        .iter()
        .map(|&offset| map_boundary(offset))
        .collect::<Option<Vec<_>>>()?;
    Some(ExpandedText {
        text,
        source_text_node_ranges,
        styled_text_ranges,
        automatic_breaks,
    })
}

fn shape_paragraph(
    context: &mut LayoutContext<PaintBrush>,
    fonts: &mut FontContext,
    block: &LayoutBlock<'_>,
    width: Option<u32>,
    settings: Settings,
    styles: &[Style],
    ruby: &[RubyCandidate],
    images: &[parley::InlineBox],
    alignment_ranges: &[AlignmentRange],
    indent_ranges: &[IndentRange],
    fit_font_metrics: bool,
    indent: LineIndent,
    automatic: &crate::user_hyphenation::Opportunities,
    contour: Option<crate::float_layout::Contour>,
    pass: first_line::Pass,
) -> Layout<PaintBrush> {
    let style = &styles[block.element];
    let language = block.language;
    let trusted_words = if settings.trust_soft_hyphens && block.text.contains('\u{ad}') {
        crate::selection::word_ranges(&block.text)
            .filter(|range| block.text[range.clone()].contains('\u{ad}'))
            .take(4096)
            .collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    // Build only visual break boundaries; never replace source characters.
    // Runs that cannot be mapped exactly are left on the normal line rules.
    let mut relaxed_nonbreaking = Vec::new();
    'runs: for run in block.styled_text.iter() {
        let Some(run_style) = styles.get(run.element) else {
            continue;
        };
        if !run_style.loose_nonbreaking || run_style.inline_nowrap {
            continue;
        }
        let Some(text) = block.text.get(run.bytes.clone()) else {
            continue;
        };
        for (offset, ch) in text.char_indices() {
            if matches!(ch, '\u{00a0}' | '\u{2011}') {
                let boundary = run.bytes.start + offset + ch.len_utf8();
                if boundary < block.text.len() {
                    relaxed_nonbreaking.push(boundary);
                    if relaxed_nonbreaking.len() > 4096 {
                        relaxed_nonbreaking.clear();
                        break 'runs;
                    }
                }
            }
        }
    }
    relaxed_nonbreaking.sort_unstable();
    relaxed_nonbreaking.dedup();
    let expanded_text = if images.is_empty() {
        bounded_expanded_case(block, styles, automatic)
    } else {
        None
    };
    // A case transform that keeps every byte offset is safe whatever maps onto
    // those offsets: inline boxes (an uppercase contents entry with a floated
    // page number) or runs projected around a hidden element (a heading that
    // holds an EPUB page marker).
    let offset_preserving = || {
        bounded_transformed_with(block, styles, pass, true).filter(|visual| {
            visual.len() == block.text.len()
                && block
                    .text
                    .char_indices()
                    .all(|(offset, _)| visual.is_char_boundary(offset))
        })
    };
    let visual_text = if images.is_empty() {
        expanded_text
            .as_ref()
            .map(|expanded| expanded.text.clone())
            .or_else(|| bounded_transformed(block, styles, pass))
            .or_else(offset_preserving)
    } else {
        offset_preserving()
    };
    let layout_text = visual_text.as_deref().unwrap_or(block.text);
    let mapped_alignment_ranges = if alignment_ranges.len() == block.styled_text.len() {
        if let Some(expanded) = &expanded_text {
            alignment_ranges
                .iter()
                .zip(&expanded.styled_text_ranges)
                .map(|(alignment, range)| AlignmentRange {
                    range: range.clone(),
                    alignment: alignment.alignment,
                    last_line_alignment: alignment.last_line_alignment,
                })
                .collect::<Vec<_>>()
        } else if alignment_ranges.iter().all(|range| {
            range.range.start <= range.range.end
                && layout_text.is_char_boundary(range.range.start)
                && layout_text.is_char_boundary(range.range.end)
        }) {
            alignment_ranges.to_vec()
        } else {
            Vec::new()
        }
    } else {
        Vec::new()
    };
    let mapped_indent_ranges = if indent_ranges.len() == block.styled_text.len() {
        if let Some(expanded) = &expanded_text {
            indent_ranges
                .iter()
                .zip(&expanded.styled_text_ranges)
                .map(|(indent, range)| IndentRange {
                    range: range.clone(),
                    amount: indent.amount,
                    left_inset: indent.left_inset,
                    right_inset: indent.right_inset,
                    options: indent.options,
                })
                .collect::<Vec<_>>()
        } else if layout_text.len() == block.text.len()
            && block
                .text
                .char_indices()
                .map(|(offset, _)| offset)
                .eq(layout_text.char_indices().map(|(offset, _)| offset))
            && indent_ranges.iter().all(|range| {
                range.range.start <= range.range.end
                    && layout_text.is_char_boundary(range.range.start)
                    && layout_text.is_char_boundary(range.range.end)
            })
        {
            indent_ranges.to_vec()
        } else {
            Vec::new()
        }
    } else {
        Vec::new()
    };
    let automatic_breaks = expanded_text
        .as_ref()
        .map_or(automatic.breaks.as_slice(), |expanded| {
            expanded.automatic_breaks.as_slice()
        });
    let preformatted_runs: Vec<_> = block
        .styled_text
        .iter()
        .filter(|run| styles[run.element].preformatted_spaces)
        .map(|run| run.bytes.clone())
        .collect();
    let protected_word_spacing_runs = merge_byte_ranges(
        preformatted_runs
            .iter()
            .cloned()
            .chain(block.locked_spacing_ranges.iter().cloned())
            .collect(),
    );
    let protected_justification_runs = merge_byte_ranges(
        block
            .styled_text
            .iter()
            .filter(|run| {
                let run_style = &styles[run.element];
                run_style.preformatted_spaces
                    || run_style.writing_mode != crate::book_style::WritingMode::Horizontal
            })
            .map(|run| run.bytes.clone())
            .chain(block.locked_spacing_ranges.iter().cloned())
            .collect(),
    );
    let protected_collision_runs: Vec<_> = block
        .styled_text
        .iter()
        .filter(|run| {
            styles[run.element].writing_mode != crate::book_style::WritingMode::Horizontal
        })
        .map(|run| run.bytes.clone())
        .chain(block.locked_spacing_ranges.iter().cloned())
        .collect();
    // Transformations may change byte positions, so only pass boundaries when
    // the layout is using the unchanged visible source text.
    let suppressed_soft_breaks = if visual_text.is_none() {
        short_words::suppressed(block, styles)
    } else {
        Vec::new()
    };
    let line_break_substitutions = if visual_text.is_none() {
        cre_loose_breaks::substitutions(block, styles, style)
    } else {
        Vec::new()
    };
    let repeated_hyphens = if visual_text.is_none() {
        short_words::repeated_hyphens(block, styles)
    } else {
        Vec::new()
    };
    let mut builder = context.ranged_builder(fonts, layout_text, 1.0, true);
    builder.set_bidi_controls(&block.bidi_controls);
    builder.set_relaxed_nonbreaking(&relaxed_nonbreaking);
    builder.set_line_break_substitutions(&line_break_substitutions);
    builder.set_suppressed_soft_breaks(&suppressed_soft_breaks);
    builder.set_duplicate_hyphens(&repeated_hyphens);
    let font_weights = style.font_weights.clone();
    let weight_spacing = move |font: &parley::FontData, requested: f32, size: f32| {
        crate::font_synthesis::strength(font, requested, size, &font_weights)
    };
    builder.set_font_weight_spacing(Some(&weight_spacing));
    builder.set_automatic_hyphens(automatic_breaks);
    builder.set_trusted_soft_hyphen_words(&trusted_words);
    let mut inline_box_offsets = images.iter().map(|image| image.index).collect::<Vec<_>>();
    inline_box_offsets.sort_unstable();
    inline_box_offsets.dedup();
    let inter_script_spacing_policy = |byte_start: usize, source: &str, _advance: f32, em: f32| {
        cjk_width::inter_script_spacing(
            layout_text,
            byte_start,
            source,
            em,
            &protected_justification_runs,
            &inline_box_offsets,
        )
    };
    if settings.effective_font_kerning_mode() != crate::FontKerningMode::Off
        && layout_text.chars().any(cjk_width::eligible)
    {
        builder.set_cluster_spacing_at(Some(&inter_script_spacing_policy));
    }
    let cjk_spacing = cjk_width::policy(layout_text, settings.cjk_width_percent);
    if let Some(policy) = &cjk_spacing {
        builder.set_cluster_spacing(Some(policy));
    }
    apply_kerning(&mut builder, settings.effective_font_kerning_mode());
    if !style.common_ligatures
        || style.ligature_extras != LigatureExtras::default()
        || style.variant_caps != VariantCaps::Normal
        || style.variant_numeric != VariantNumeric::default()
        || style.variant_east_asian != VariantEastAsian::default()
        || style.variant_position != VariantPosition::Normal
        || style.variant_historical
    {
        let features = shaping_with_variants(
            settings.effective_font_kerning_mode(),
            style.common_ligatures,
            style.ligature_extras,
            style.variant_caps,
            style.variant_numeric,
            style.variant_east_asian,
            style.variant_position,
            style.variant_historical,
        );
        builder.push_default(StyleProperty::FontFeatures(features.as_slice().into()));
    }
    let soft_hyphen = |offset| {
        let index = automatic
            .custom_words
            .partition_point(|range| range.end <= offset);
        if automatic
            .custom_words
            .get(index)
            .is_some_and(|range| range.contains(&offset))
        {
            return if automatic
                .matching_soft_hyphens
                .binary_search(&offset)
                .is_ok()
            {
                SoftHyphenAction::Draw
            } else {
                SoftHyphenAction::Suppress
            };
        }
        let index = block
            .styled_text
            .partition_point(|text| text.bytes.end <= offset);
        let style = block
            .styled_text
            .get(index)
            .filter(|text| text.bytes.contains(&offset))
            .map_or(style, |text| &styles[text.element]);
        if style.word_break == WordBreak::BreakAll || style.line_break == Some(LineBreak::Anywhere)
        {
            SoftHyphenAction::LeaveBoundary
        } else if style.hyphens != crate::book_style::Hyphens::None
            && !settings.disable_soft_hyphens
        {
            SoftHyphenAction::Draw
        } else {
            SoftHyphenAction::Suppress
        }
    };
    if block.text.contains('\u{ad}') {
        builder.set_soft_hyphen_policy(Some(&soft_hyphen));
    }
    let family: FontFamily<'_> = if settings.override_fonts {
        GenericFamily::Serif.into()
    } else {
        style.font_family.layout()
    };
    builder.push_default(StyleProperty::FontFamily(family));
    let line_height = |style: &Style| {
        if let Some(minimum) = style.line_height_minimum {
            let minimum = minimum
                .for_dpi(settings.render_dpi)
                .pixels_with_settings(0, &settings)
                .max(0.0);
            return LineHeight::MinimumAbsolute {
                minimum,
                scale: settings.line_height_scale().clamp(0.5, 3.0),
            };
        }
        if let Some(height) = style
            .line_height_relative
            .and_then(|height| height.pixels(settings))
        {
            return LineHeight::Absolute(height);
        }
        let default_spacing = Settings::default().line_height;
        let publisher = style.line_height.unwrap_or_else(|| {
            style
                .normal_line_height_percent
                .map_or(default_spacing, |percent| f32::from(percent) / 100.0)
        });
        let minimum_spacing = if settings.line_spacing_percent.is_some()
            || style.line_height.is_none() && style.normal_line_height_percent.is_some()
        {
            0.5
        } else {
            1.0
        };
        let spacing = (publisher * settings.line_height_scale()).clamp(minimum_spacing, 3.0);
        if fit_font_metrics {
            LineHeight::MetricsRelative((spacing / default_spacing).max(1.05))
        } else {
            LineHeight::FontSizeRelative(spacing)
        }
    };
    let font_size = |style: &Style| style.font_pixels(settings);
    let letter_spacing = |style: &Style| effective_letter_spacing(style, settings);
    let word_spacing = |style: &Style| effective_word_spacing(style, settings);
    let weight = |style: &Style| {
        FontWeight::new(crate::font_render::font_weight(
            if settings.bold_text && style.font_weight < FontWeight::BOLD {
                FontWeight::BOLD.value()
            } else {
                style.font_weight.value()
            },
            settings.font_weight_delta,
        ))
    };
    builder.push_default(StyleProperty::LineHeight(line_height(style)));
    // An emergency break keeps a placed word within a narrow reading column.
    // Intrinsic table sizing must still see the word's whole natural width.
    if width.is_some() {
        builder.push_default(StyleProperty::OverflowWrap(OverflowWrap::Anywhere));
    }
    builder.push_default(StyleProperty::FontSize(font_size(style)));
    let base_optical = optical_axes(style, settings, font_size(style));
    if let Some(axes) = base_optical {
        builder.push_default(StyleProperty::FontVariations(axes.as_slice().into()));
    }
    if word_spacing(style) != 0.0 {
        builder.push_default(StyleProperty::WordSpacing(word_spacing(style)));
    }
    if letter_spacing(style) != 0.0 {
        builder.push_default(StyleProperty::LetterSpacing(letter_spacing(style)));
    }
    builder.push_default(StyleProperty::Brush(PaintBrush {
        decoration: style.decoration,
        link_ink: style.link_ink,
        text_ink: if style.monochrome_text {
            None
        } else {
            style.text_ink
        },
        background: style.background.filter(|_| style.flow.painted),
        painted: style.flow.painted,
    }));
    builder.push_default(StyleProperty::FontWeight(weight(style)));
    builder.push_default(StyleProperty::FontStyle(style.font_style));
    builder.push_default(StyleProperty::Locale(language));
    // This cannot restore whitespace removed during source extraction. ODT's
    // explicit whitespace runs keep their existing break-spaces behavior.
    let base_break_spaces = style.white_space == WhiteSpace::BreakSpaces;
    if base_break_spaces {
        builder.push_default(StyleProperty::WhiteSpaceCollapse(
            parley::WhiteSpaceCollapse::BreakSpaces,
        ));
    }
    for run in block.styled_text.iter() {
        let break_spaces =
            run.preserve_whitespace || styles[run.element].white_space == WhiteSpace::BreakSpaces;
        if break_spaces != base_break_spaces {
            builder.push(
                StyleProperty::WhiteSpaceCollapse(if break_spaces {
                    parley::WhiteSpaceCollapse::BreakSpaces
                } else {
                    parley::WhiteSpaceCollapse::Preserve
                }),
                run.bytes.clone(),
            );
        }
    }

    let line_break_for = |style: &Style, language| {
        style
            .line_break
            .filter(|_| !style.inline_nowrap)
            .unwrap_or_else(|| line_break(language))
    };
    let word_break_for = |style: &Style| {
        if style.inline_nowrap {
            WordBreak::Normal
        } else {
            style.word_break
        }
    };
    let paragraph_line_break = line_break_for(style, language);
    let paragraph_word_break = word_break_for(style);
    builder.push_default(StyleProperty::LineBreak(paragraph_line_break));
    builder.push_default(StyleProperty::WordBreak(paragraph_word_break));
    if style.inline_nowrap {
        builder.push_default(StyleProperty::TextWrapMode(TextWrapMode::NoWrap));
    }
    let mut has_nowrap = style.inline_nowrap;
    builder.set_base_direction(style.direction);
    let letter = block.first_letter.as_ref();
    let letter_run = letter.map(|run| {
        let language = block
            .styled_text
            .iter()
            .find(|text| text.bytes.contains(&run.bytes.start))
            .and_then(|text| text.language)
            .or(language);
        (
            run.bytes.clone(),
            &styles[run.owner],
            language,
            Some(run.owner),
            Some(run.rule),
        )
    });
    let projected_styled_runs = block
        .styled_text
        .iter()
        .enumerate()
        .map(|(index, text)| {
            let bytes = expanded_text
                .as_ref()
                .and_then(|expanded| expanded.styled_text_ranges.get(index))
                .cloned()
                .unwrap_or_else(|| text.bytes.clone());
            (text, bytes)
        })
        .collect::<Vec<_>>();
    let ordinary = projected_styled_runs.iter().flat_map(|(text, bytes)| {
        let style = &styles[text.element];
        let first = letter.map_or(bytes.end, |run| bytes.end.min(run.bytes.start));
        let after = letter.map_or(bytes.end, |run| bytes.start.max(run.bytes.end));
        [bytes.start..first, after..bytes.end]
            .into_iter()
            .filter(|range| !range.is_empty())
            .map(move |range| (range, style, text.language, Some(text.element), None))
    });
    let runs = ordinary
        .chain(
            block
                .generated
                .iter()
                .map(|run| (run.bytes.clone(), run.style, language, run.host, None)),
        )
        .chain(letter_run);
    let mut emit_run = |bytes: Range<usize>, run: &Style, run_language, base: &Style| {
        let background = if run.flow.painted {
            run.background
                .or_else(|| {
                    block
                        .text_backgrounds
                        .iter()
                        .find(|overlay| {
                            overlay.bytes.start <= bytes.start && bytes.end <= overlay.bytes.end
                        })
                        .map(|overlay| overlay.gray)
                })
                .or_else(|| base.background.filter(|_| base.flow.painted))
        } else {
            None
        };
        if run_language != language {
            builder.push(StyleProperty::Locale(run_language), bytes.clone());
        }
        let run_line_break = line_break_for(run, run_language);
        if run_line_break != paragraph_line_break {
            builder.push(StyleProperty::LineBreak(run_line_break), bytes.clone());
        }
        if run.decoration != base.decoration
            || run.link_ink != base.link_ink
            || (if run.monochrome_text {
                None
            } else {
                run.text_ink
            }) != (if base.monochrome_text {
                None
            } else {
                base.text_ink
            })
            || background != base.background.filter(|_| base.flow.painted)
            || run.flow.painted != base.flow.painted
        {
            builder.push(
                StyleProperty::Brush(PaintBrush {
                    decoration: run.decoration,
                    link_ink: run.link_ink,
                    text_ink: if run.monochrome_text {
                        None
                    } else {
                        run.text_ink
                    },
                    background,
                    painted: run.flow.painted,
                }),
                bytes.clone(),
            );
        }
        if run.text_rise != style.text_rise {
            builder.push(
                StyleProperty::VerticalAlign(run.text_rise.from_block_at(style, settings)),
                bytes.clone(),
            );
        }
        let run_word_break = word_break_for(run);
        if run_word_break != paragraph_word_break {
            builder.push(StyleProperty::WordBreak(run_word_break), bytes.clone());
        }
        if run.inline_nowrap != style.inline_nowrap {
            let mode = if run.inline_nowrap {
                TextWrapMode::NoWrap
            } else {
                TextWrapMode::Wrap
            };
            builder.push(StyleProperty::TextWrapMode(mode), bytes.clone());
            has_nowrap |= run.inline_nowrap;
        }
        if !settings.override_fonts && run.font_family != base.font_family {
            builder.push(
                StyleProperty::FontFamily(run.font_family.layout()),
                bytes.clone(),
            );
        }
        if run.size_scale != base.size_scale {
            builder.push(StyleProperty::FontSize(font_size(run)), bytes.clone());
        }
        if optical_axes(run, settings, font_size(run)).map(|axes| axes[0].value)
            != optical_axes(base, settings, font_size(base)).map(|axes| axes[0].value)
        {
            match optical_axes(run, settings, font_size(run)) {
                Some(axes) => builder.push(
                    StyleProperty::FontVariations(axes.as_slice().into()),
                    bytes.clone(),
                ),
                None => builder.push(
                    StyleProperty::FontVariations(parley::FontVariations::empty()),
                    bytes.clone(),
                ),
            }
        }
        if run.line_height != base.line_height
            || run.line_height_relative != base.line_height_relative
            || run.line_height_minimum != base.line_height_minimum
            || run.normal_line_height_percent != base.normal_line_height_percent
        {
            builder.push(StyleProperty::LineHeight(line_height(run)), bytes.clone());
        }
        if letter_spacing(run) != letter_spacing(base) {
            builder.push(
                StyleProperty::LetterSpacing(letter_spacing(run)),
                bytes.clone(),
            );
        }
        if word_spacing(run) != word_spacing(base) {
            builder.push(StyleProperty::WordSpacing(word_spacing(run)), bytes.clone());
        }
        if run.font_weight != base.font_weight {
            builder.push(StyleProperty::FontWeight(weight(run)), bytes.clone());
        }
        if run.font_style != base.font_style {
            builder.push(StyleProperty::FontStyle(run.font_style), bytes.clone());
        }
        if run.common_ligatures != base.common_ligatures
            || run.ligature_extras != base.ligature_extras
            || run.variant_caps != base.variant_caps
            || run.variant_numeric != base.variant_numeric
            || run.variant_east_asian != base.variant_east_asian
            || run.variant_position != base.variant_position
            || run.variant_historical != base.variant_historical
        {
            let features = shaping_with_variants(
                settings.effective_font_kerning_mode(),
                run.common_ligatures,
                run.ligature_extras,
                run.variant_caps,
                run.variant_numeric,
                run.variant_east_asian,
                run.variant_position,
                run.variant_historical,
            );
            builder.push(
                StyleProperty::FontFeatures(features.as_slice().into()),
                bytes.clone(),
            );
        }
    };
    let first_end = pass.styled_end(block.text);
    let first_base = style
        .first_line
        .as_ref()
        .filter(|_| first_end > 0)
        .map(|line| line.apply(style));
    if let Some(first) = &first_base {
        emit_run(0..first_end, first, language, style);
    }
    for (bytes, run, run_language, owner, letter_rule) in runs {
        // Overlay bounds are source-layout bounds. Split an otherwise uniform
        // shaped run at each boundary so a wrapper background can style only
        // its own text even when adjacent source blocks share the same font.
        let mut boundaries = block
            .text_backgrounds
            .iter()
            .flat_map(|overlay| [overlay.bytes.start, overlay.bytes.end])
            .filter(|&offset| bytes.start < offset && offset < bytes.end)
            .collect::<Vec<_>>();
        boundaries.sort_unstable();
        boundaries.dedup();
        let mut range_start = bytes.start;
        for range_end in boundaries.into_iter().chain(std::iter::once(bytes.end)) {
            let mut bytes = range_start..range_end;
            range_start = range_end;
            if let Some(first) = &first_base
                && bytes.start < first_end
            {
                let line = owner
                    .and_then(|element| styles[element].first_line.as_deref())
                    .filter(|line| line.host == block.element);
                let alternate = line.map(|line| line.apply(run));
                let alternate = alternate.as_ref().unwrap_or(run);
                let letter = letter_rule.map(|rule| rule.apply(alternate));
                let end = bytes.end.min(first_end);
                emit_run(
                    bytes.start..end,
                    letter.as_ref().unwrap_or(alternate),
                    run_language,
                    first,
                );
                bytes.start = end;
            }
            if !bytes.is_empty() {
                let letter = letter_rule.map(|rule| rule.apply(run));
                emit_run(bytes, letter.as_ref().unwrap_or(run), run_language, style);
            }
        }
    }
    for range in block.locked_spacing_ranges {
        builder.push(StyleProperty::WordSpacing(0.0), range.clone());
    }
    for annotation in ruby {
        builder.push(
            StyleProperty::LineHeight(LineHeight::Absolute(annotation.line_height)),
            annotation.bytes.clone(),
        );
    }
    if block.ruby.keep_bases_together {
        for annotation in block
            .ruby
            .iter()
            .filter(|annotation| annotation.bytes.len() <= MAX_RUBY_BASE_BYTES)
        {
            // A joined note can move the whole ruby base to the next line.
            // Preserve the emergency breaks for a base wider than the page.
            builder.push(
                StyleProperty::TextWrapMode(TextWrapMode::NoWrap),
                annotation.bytes,
            );
            has_nowrap = true;
        }
    }
    for image in images {
        builder.push_inline_box(image.clone());
    }
    let mut layout = builder.build(layout_text);
    // Use CRE's whole-pixel advances for ordinary reflow. The vendored layout
    // carries that mode through positioned glyphs, keeping paint, selection,
    // and line admission on the same geometry. Exact breaks, custom breaking
    // rules, and preformatted text retain their own admission behavior.
    // Decide it before any early return, so a layout measured for its content
    // widths (no width given) uses the advances its lines will.
    let custom_break_override = style.inline_nowrap
        || style.word_break == WordBreak::BreakAll
        || style.line_break == Some(LineBreak::Anywhere)
        || block.styled_text.iter().any(|run| {
            styles.get(run.element).is_some_and(|run_style| {
                run_style.inline_nowrap
                    || run_style.word_break == WordBreak::BreakAll
                    || run_style.line_break == Some(LineBreak::Anywhere)
            })
        });
    let cre_pixel_advances = cre_pixel_fit_enabled(
        pass.exact_break().is_some(),
        custom_break_override,
        style.preformatted_spaces || !preformatted_runs.is_empty(),
    );
    layout.set_cre_pixel_content_widths(cre_pixel_advances);
    let cjk_characters = cjk_width::character_ranges(layout_text);
    layout.set_cluster_cjk_characters(layout_text, &cjk_characters);
    // Canonical ranges may drive source-sensitive passes only when the visual
    // text keeps every source character boundary. The expanded-uppercase path
    // has a separate explicit map for text-node and dictionary-break edges.
    let same_source_boundaries = layout_text.len() == block.text.len()
        && block
            .text
            .char_indices()
            .map(|(offset, _)| offset)
            .eq(layout_text.char_indices().map(|(offset, _)| offset));
    let source_offsets_stable = if visual_text.is_none() {
        layout_text == block.text
    } else {
        same_source_boundaries
            && block.generated.is_empty()
            && block.first_letter.is_none()
            && !block.first_line
            && styles[block.element].first_line.is_none()
    };
    let curly_quote_candidates =
        if source_offsets_stable && block.text.chars().any(cjk_width::eligible) {
            cjk_width::curly_quote_ranges(&block.text)
        } else {
            Vec::new()
        };
    let fullwidth_curly_quotes = layout.filter_shaped_atom_ranges_by_minimum_em_advance(
        layout_text,
        &curly_quote_candidates,
        cjk_width::FULLWIDTH_QUOTE_MIN_EM_PERCENT,
    );
    // CRE marks CJK punctuation as flexible only when kerning is enabled.
    // Keep both glyph-width reduction and flexible-punctuation gap rules behind
    // the same setting, while retaining shaped wide quotes as CJK characters.
    let flexible_cjk_width_enabled =
        settings.effective_font_kerning_mode() != crate::FontKerningMode::Off;
    let cjk_justification = if source_offsets_stable {
        cjk_width::justification_candidates_with_curly_quotes(
            &block.text,
            block.language,
            &block.styled_text,
            &protected_justification_runs,
            &fullwidth_curly_quotes,
            flexible_cjk_width_enabled,
        )
    } else {
        Vec::new()
    };
    layout.set_cluster_justification_ranges(layout_text, &cjk_justification);
    layout.set_cluster_justification_disabled_ranges(layout_text, block.locked_spacing_ranges);
    let shrinkable_curly_quotes = if flexible_cjk_width_enabled {
        fullwidth_curly_quotes.clone()
    } else {
        Vec::new()
    };
    if style.steady_line_heights
        && !fit_font_metrics
        && images.is_empty()
        && block.images.is_empty()
        && ruby.is_empty()
        && block.ruby.is_empty()
        && block.generated.is_empty()
        && block.first_letter.is_none()
        && style.first_line.is_none()
    {
        layout.set_confine_shifted_text(true);
    }
    if has_nowrap {
        layout.set_wrap_nowrap_on_overflow(true);
    }
    // A `<br>` that ends the block opens no empty line, as in CSS and CREngine.
    layout.set_collapse_trailing_break(true);
    // Spaces inside preformatted runs keep their width (see the break below).
    if indent.amount > 0.0 {
        layout.set_text_indent(
            indent.amount,
            parley::IndentOptions {
                hanging: indent.hanging,
                each_line: false,
            },
        );
    }
    let Some(width) = width else { return layout };
    // Publisher styles must be disabled or proven absent from the complete
    // source; user CSS is strictly validated. Commit nothing unless every
    // shaped atom maps exactly and each unwrapped line fits this viewport.
    if style.simple_default_tab_stops
        && style.preformatted_spaces
        && matches!(
            style.white_space,
            WhiteSpace::Pre | WhiteSpace::PreWrap | WhiteSpace::BreakSpaces
        )
        && matches!(
            settings.alignment,
            crate::TextAlignment::Publisher | crate::TextAlignment::Start
        )
        && style
            .alignment
            .is_none_or(|alignment| matches!(alignment, Alignment::Start | Alignment::Left))
        && style.last_line_alignment.is_none()
        && matches!(pass, first_line::Pass::Ordinary)
        && contour.is_none()
        && images.is_empty()
        && block.images.is_empty()
        && ruby.is_empty()
        && block.ruby.is_empty()
        && block.generated.is_empty()
        && block.bidi_controls.is_empty()
        && block.first_letter.is_none()
        && style.first_line.is_none()
        && visual_text.is_none()
        && indent.common == 0
        && indent.amount == 0.0
    {
        let fixed_steps = if block.styled_text.is_empty() {
            match style.tab_size {
                crate::book_style::TabSize::Length(length) => Some(vec![(
                    0..layout_text.len(),
                    length
                        .for_dpi(settings.render_dpi)
                        .pixels_with_settings(width, &settings),
                )]),
                crate::book_style::TabSize::Spaces(_) => None,
            }
        } else if block.styled_text.iter().all(|run| {
            matches!(
                styles[run.element].tab_size,
                crate::book_style::TabSize::Length(_)
            )
        }) {
            block
                .styled_text
                .iter()
                .map(|run| {
                    let crate::book_style::TabSize::Length(length) = styles[run.element].tab_size
                    else {
                        return None;
                    };
                    Some((
                        run.bytes.clone(),
                        length
                            .for_dpi(settings.render_dpi)
                            .pixels_with_settings(width, &settings),
                    ))
                })
                .collect::<Option<Vec<_>>>()
        } else {
            None
        };
        let css_steps = if block.styled_text.is_empty()
            || block
                .styled_text
                .iter()
                .all(|run| styles[run.element].tab_size == style.tab_size)
            || fixed_steps.is_some()
        {
            None
        } else {
            block
                .styled_text
                .iter()
                .map(|run| {
                    let size = match styles[run.element].tab_size {
                        crate::book_style::TabSize::Spaces(spaces) => {
                            parley::TabStopSize::Spaces(spaces)
                        }
                        crate::book_style::TabSize::Length(length) => parley::TabStopSize::Length(
                            length
                                .for_dpi(settings.render_dpi)
                                .pixels_with_settings(width, &settings),
                        ),
                    };
                    Some((run.bytes.clone(), size))
                })
                .collect::<Option<Vec<_>>>()
        };
        if let Some(fixed_steps) = fixed_steps {
            let _ = layout.set_tab_stops_with_ranges(layout_text, width as f32, &fixed_steps);
        } else if let Some(css_steps) = css_steps {
            let _ = layout.set_tab_stops_with_css_ranges(layout_text, width as f32, &css_steps);
        } else if block
            .styled_text
            .iter()
            .all(|run| styles[run.element].tab_size == style.tab_size)
        {
            match style.tab_size {
                crate::book_style::TabSize::Spaces(spaces) => {
                    let _ = layout.set_simple_tab_stops(layout_text, width as f32, spaces);
                }
                crate::book_style::TabSize::Length(length) => {
                    let step = length
                        .for_dpi(settings.render_dpi)
                        .pixels_with_settings(width, &settings);
                    let _ = layout.set_tab_stops_with_step(layout_text, width as f32, step);
                }
            }
        }
    }
    let exact = pass.exact_break();
    let measuring = matches!(pass, first_line::Pass::Measure);
    let breaking = contour.is_some() || exact.is_some() || measuring;
    // Percentage-scaled spaces must be present for the first fit pass: CRE scales
    // space widths before it admits words to a line. The measure pass uses the
    // same spacing policy so first-line styling measures the same boundary.
    let run_breaks = |layout: &mut Layout<PaintBrush>, cre_pixel_advances: bool| {
        if !breaking {
            let mut breaker = layout.break_lines();
            breaker.state_mut().set_fit_tolerance(0.0);
            breaker
                .state_mut()
                .set_cre_pixel_advances(cre_pixel_advances);
            breaker.break_remaining(width as f32);
            return;
        }
        let mut breaker = layout.break_lines();
        breaker.state_mut().set_layout_max_advance(width as f32);
        breaker.state_mut().set_fit_tolerance(0.0);
        breaker
            .state_mut()
            .set_cre_pixel_advances(cre_pixel_advances);
        if let Some(boundary) = exact {
            breaker.require_first_break(boundary.end, boundary.reason, boundary.hyphen);
        }
        let strut = match line_height(style) {
            LineHeight::FontSizeRelative(ratio) => ratio * font_size(style),
            LineHeight::Absolute(pixels) => pixels,
            // A metrics-relative retry uses the same nominal font sizes.
            LineHeight::MetricsRelative(ratio) => {
                ratio * font_size(style) * Settings::default().line_height
            }
            LineHeight::MinimumAbsolute { minimum, scale } => {
                (minimum.max(font_size(style) * Settings::default().line_height)) * scale
            }
        };
        while !breaker.is_done() {
            let start = breaker.committed_y();
            let (y, x, advance) = contour.map_or((start, 0., width as f32), |contour| {
                contour.for_line(start, strut)
            });
            let state = breaker.state_mut();
            state.set_fit_tolerance(0.0);
            state.set_line_y(y);
            state.set_line_x(x);
            state.set_line_max_advance(advance);
            breaker.break_next();
            if measuring {
                break;
            }
        }
        breaker.finish();
    };
    // With no stored word-spacing pair, lay out with Medium (95% scaling, 75% minimum):
    // the default the reading settings already show, and KOReader's default
    // (`DCREREADER_CONFIG_WORD_SPACING_MEDIUM`). The former fallback, CREngine's bare
    // 100%/50%, let justified lines squeeze spaces to half width. A legacy additive
    // spacing value keeps that older path.
    let percent_word_spacing = settings
        .percent_word_spacing
        .or((settings.word_spacing == 0.0 && !style.preformatted_spaces)
            .then_some(crate::WordSpacePercent::MEDIUM));
    if percent_word_spacing.is_none() && !style.preformatted_spaces {
        layout.set_word_spacing_percent_with_condensible_wraps(
            layout_text,
            100,
            50,
            &preformatted_runs,
            &[],
            &protected_word_spacing_runs,
        );
    }
    if !style.preformatted_spaces && flexible_cjk_width_enabled && expanded_text.is_none() {
        let adjustments = cjk_width::punctuation_adjustments_with_curly_quotes(
            layout_text,
            block.language,
            &block.styled_text,
            &protected_word_spacing_runs,
            &shrinkable_curly_quotes,
        );
        layout.set_cluster_shrink_percent_with_adjustment_modes(
            layout_text,
            &adjustments,
            &protected_word_spacing_runs,
        );
    }
    layout.set_text_indent_ranges(&mapped_indent_ranges);
    if let Some(pair) = percent_word_spacing {
        layout.set_word_spacing_percent_with_condensible_wraps(
            layout_text,
            pair.scaling,
            pair.minimum,
            &preformatted_runs,
            &[],
            &protected_word_spacing_runs,
        );
    }
    run_breaks(&mut layout, cre_pixel_advances);
    if matches!(pass, first_line::Pass::Measure) {
        return layout;
    }
    let collision_source_text_nodes = if let Some(expanded) = &expanded_text {
        Some(expanded.source_text_node_ranges.as_slice())
    } else if block.source_text_node_ranges_layout_aligned || source_offsets_stable {
        block.source_text_node_ranges
    } else {
        None
    };
    if let Some(text_node_ranges) = collision_source_text_nodes {
        let font_weights = style.font_weights.clone();
        let font_weight_strength = |font: &parley::FontData, requested: f32, size: f32| {
            crate::font_synthesis::strength(font, requested, size, &font_weights)
        };
        let hinting_engine = match settings.font_hinting {
            crate::FontHinting::Off => None,
            crate::FontHinting::Native => Some(skrifa::outline::Engine::Interpreter),
            crate::FontHinting::Auto => Some(skrifa::outline::Engine::Auto(None)),
        };
        // Collision masks use horizontal font outlines. Keep vertical-writing
        // runs as separators; pass preformatted spans separately so CRE's
        // per-word boundary rule can still correct mixed-style boundaries.
        layout.correct_word_boundary_collisions_with_preformatted(
            layout_text,
            text_node_ranges,
            &protected_collision_runs,
            &preformatted_runs,
            settings.effective_font_kerning_mode() != crate::FontKerningMode::Off,
            font_weight_strength,
            hinting_engine,
        );
    }
    if settings.hanging_punctuation
        && contour.is_none()
        && images.is_empty()
        && !style.preformatted_spaces
        && style.flow.painted
        && width.saturating_add(indent.common) == settings.text_width()
    {
        let rtl = layout.is_rtl();
        let cap = |px| (px as f32 * 0.8).floor();
        layout.set_hanging_punctuation(
            layout_text,
            [cap(settings.left_margin()), cap(settings.right_margin())],
            &|range, edge, discretionary| {
                if style.preformatted_spaces || !style.flow.painted {
                    return (0, false);
                }
                let Some(char) = layout_text[range].chars().next() else {
                    return (0, false);
                };
                crate::hanging_punctuation::edge_rule(char, edge, rtl, discretionary)
            },
        );
    }
    let alignment = match settings.alignment {
        crate::TextAlignment::Publisher => style.alignment.unwrap_or(Alignment::Start),
        crate::TextAlignment::Start => Alignment::Start,
        crate::TextAlignment::Center => Alignment::Center,
        crate::TextAlignment::Justify => Alignment::Justify,
        crate::TextAlignment::FootnoteJustify => style.alignment.unwrap_or(if layout.is_rtl() {
            Alignment::Start
        } else {
            Alignment::Justify
        }),
    };
    layout.align_with_word_expansion_and_ranges(
        alignment,
        AlignmentOptions {
            last_line_alignment: if matches!(settings.alignment, crate::TextAlignment::Publisher) {
                style.last_line_alignment
            } else {
                None
            },
            ..AlignmentOptions::default()
        },
        layout_text,
        settings.word_expansion,
        &can_expand_word_atom,
        &mapped_alignment_ranges,
    );
    layout
}

fn cre_pixel_fit_enabled(
    exact_breaks: bool,
    custom_break_override: bool,
    preformatted: bool,
) -> bool {
    !exact_breaks && !custom_break_override && !preformatted
}

fn merge_byte_ranges(mut ranges: Vec<std::ops::Range<usize>>) -> Vec<std::ops::Range<usize>> {
    ranges.retain(|range| !range.is_empty());
    ranges.sort_by_key(|range| range.start);
    let mut merged: Vec<std::ops::Range<usize>> = Vec::with_capacity(ranges.len());
    for range in ranges {
        match merged.last_mut() {
            Some(last) if range.start <= last.end => last.end = last.end.max(range.end),
            _ => merged.push(range),
        }
    }
    merged
}

/// Whether the active float changes this line's horizontal interval. Word-fit
/// tolerance and saved-wrap condensing belong only to these lines; a paragraph
/// can continue below or beside a float after the contour has ended.
fn float_contour_restricts_line(inline_min: f32, inline_max: f32, full_width: f32) -> bool {
    inline_min.is_finite()
        && inline_max.is_finite()
        && full_width.is_finite()
        && full_width > 0.0
        && (inline_min > 0.01 || inline_max < full_width - 0.01)
}

// Track alphabetic and numeric atoms in supported nonjoining scripts. Keep
// ligatures together and leave connected writing, spaces and ideographs alone.
fn can_expand_word_atom(atom: &str) -> bool {
    use icu_properties::CodePointMapData;
    use icu_properties::props::Script;
    atom.chars().next().is_some_and(|first| {
        if first.is_ascii() {
            return first.is_ascii_alphanumeric();
        }
        first.is_numeric()
            || (first.is_alphabetic()
                && matches!(
                    CodePointMapData::<Script>::new().get(first),
                    Script::Latin | Script::Greek | Script::Cyrillic | Script::Hebrew
                ))
    })
}

fn line_break(language: Option<Language>) -> LineBreak {
    // Parley's normal breaks enable locale-tailored CJK punctuation. Preserve its strict default
    // for undeclared language and other scripts.
    if language.is_some_and(|language| matches!(language.language(), "ja" | "zh")) {
        LineBreak::Normal
    } else {
        LineBreak::Strict
    }
}

struct ImageSizing {
    width: u32,
    output_width: u32,
    height: u32,
    requested_width: Option<f64>,
    requested_height: Option<f64>,
    max_width: Option<f64>,
    max_height: Option<f64>,
    min_width: Option<f64>,
    min_height: Option<f64>,
    cross_axis_constraints: bool,
    render_dpi: u16,
    box_constraints_valid: bool,
    /// The requested width and the height limit form a box the image fits in
    /// with its aspect kept (an SVG viewport sized as a share of the page).
    fit_box: bool,
}

#[derive(Debug, PartialEq, Eq, Hash)]
struct ImageKey<'a> {
    path: &'a str,
    requested: [Option<u64>; 2],
    maximum: [Option<u64>; 2],
    minimum_width: Option<u64>,
    minimum_height: Option<u64>,
    cross_axis_constraints: bool,
    viewport: (u32, u32, u32),
    render_dpi: u16,
    math_font_size: Option<u32>,
    background: Option<u8>,
}

#[cfg(test)]
mod dpi_tests {
    use super::*;

    #[test]
    fn image_maxima_match_stock_auto_and_definite_axis_rules() {
        use crate::book_style::ImageLength;

        let source = Source::parse(r#"<html><body><p><img src="x"/></p></body></html>"#).unwrap();
        let image = &source.blocks[0].images[0];
        let style = Style {
            image_max_width: Some(ImageLength::Pixels(160.0)),
            image_max_height: Some(ImageLength::Pixels(75.0)),
            ..Style::default()
        };
        let fit = |style: &Style| ImageSizing::new(image, Settings::default(), style, false, 1000);
        assert_eq!(fit(&style).target(400, 200), (150, 75));
        assert_eq!(fit(&style).target(60, 30), (60, 30));
        assert_eq!(
            fit(&Style {
                image_width: Some(ImageLength::Pixels(300.0)),
                ..style.clone()
            })
            .target(400, 200),
            (160, 75)
        );
        assert_eq!(
            fit(&Style {
                image_height: Some(ImageLength::Pixels(200.0)),
                image_max_height: None,
                ..style.clone()
            })
            .target(400, 200),
            (160, 200)
        );
        assert_eq!(
            fit(&Style {
                image_height: Some(ImageLength::Pixels(200.0)),
                ..style.clone()
            })
            .target(400, 200),
            (150, 75)
        );
        assert_eq!(
            fit(&Style {
                image_width: Some(ImageLength::Pixels(300.0)),
                image_height: Some(ImageLength::Pixels(200.0)),
                ..style.clone()
            })
            .target(400, 200),
            (160, 75)
        );
        assert_eq!(
            fit(&Style {
                image_max_height: Some(ImageLength::Fraction(0.03)),
                ..style.clone()
            })
            .target(400, 200),
            (160, 80)
        );
        assert_ne!(
            fit(&style).key("x", None),
            fit(&Style::default()).key("x", None)
        );
        assert_ne!(
            fit(&style).key("x", Some(208)),
            fit(&style).key("x", Some(240))
        );
        let inline = ImageSizing::new(
            image,
            Settings {
                height: 300,
                ..Settings::default()
            },
            &style,
            true,
            70,
        );
        assert_eq!(inline.target(400, 200), (70, 35));
    }

    #[test]
    fn dpi_scales_intrinsic_and_html_images_but_not_relative_constraints_and_bounds_every_target() {
        let source = Source::parse(
            r#"<html><body><p><img src="x" width="144" height="96"/></p></body></html>"#,
        )
        .unwrap();
        let image = &source.blocks[0].images[0];
        for dpi in crate::RENDER_DPI_PRESETS {
            let settings = Settings {
                render_dpi: dpi,
                ..Settings::default()
            };
            let scale = if dpi == 0 { 1. } else { f64::from(dpi) / 96. };
            let mut sizing = ImageSizing::new(image, settings, &Style::default(), false, 1000);
            assert_eq!(
                sizing.target(144, 96),
                ((144. * scale).round() as u32, (96. * scale).round() as u32)
            );
            let previous_key = sizing.key("x", None);
            sizing.requested_width = None;
            sizing.requested_height = None;
            assert_eq!(
                sizing.target(144, 96),
                ((144. * scale).round() as u32, (96. * scale).round() as u32)
            );
            assert_ne!(sizing.key("x", None), previous_key);
            assert!(sizing.target(100_000, 100_000).0 <= 1000);
            assert!(sizing.target(1, 100_000).0 >= 1);
            let style = Style {
                image_width: Some(crate::book_style::ImageLength::Fraction(0.25)),
                image_height: Some(crate::book_style::ImageLength::Auto),
                ..Style::default()
            };
            let relative = ImageSizing::new(image, settings, &style, false, 1000);
            assert_eq!(relative.target(144, 96), (250, 167));
            let style = Style {
                image_width: Some(crate::book_style::ImageLength::Em(2.)),
                image_height: Some(crate::book_style::ImageLength::Auto),
                ..Style::default()
            };
            assert_eq!(
                ImageSizing::new(image, settings, &style, false, 1000).target(144, 96),
                (84, 56)
            );
        }
        let old = ImageSizing::new(image, Settings::default(), &Style::default(), false, 1000);
        let scaled = ImageSizing::new(
            image,
            Settings {
                render_dpi: 212,
                ..Settings::default()
            },
            &Style::default(),
            false,
            1000,
        );
        assert_ne!(old.key("x", None), scaled.key("x", None));
    }

    #[test]
    fn floated_image_percent_height_is_ignored_without_a_definite_container() {
        use crate::book_style::ImageLength;

        let source = Source::parse(r#"<html><body><p><img src="x"/></p></body></html>"#).unwrap();
        let image = &source.blocks[0].images[0];
        let style = Style {
            image_height: Some(ImageLength::Fraction(0.25)),
            ..Style::default()
        };
        let settings = Settings {
            height: 800,
            ..Settings::default()
        };
        let sizing = ImageSizing::new_with_float_width(
            image,
            settings,
            &style,
            false,
            400,
            100,
            crate::float_layout::BoxEdges::default(),
            None,
        );

        assert_eq!(sizing.target(96, 48), (100, 50));
    }
}

impl ImageSizing {
    fn key<'a>(&self, path: &'a str, background: Option<u8>) -> ImageKey<'a> {
        ImageKey {
            path,
            requested: [
                self.requested_width.map(f64::to_bits),
                self.requested_height.map(f64::to_bits),
            ],
            maximum: [
                self.max_width.map(f64::to_bits),
                self.max_height.map(f64::to_bits),
            ],
            minimum_width: self.min_width.map(f64::to_bits),
            minimum_height: self.min_height.map(f64::to_bits),
            cross_axis_constraints: self.cross_axis_constraints || self.fit_box,
            viewport: (self.width, self.output_width, self.height),
            render_dpi: self.render_dpi,
            math_font_size: None,
            background,
        }
    }

    fn new(
        image: &EmbeddedImage,
        settings: Settings,
        style: &Style,
        inline: bool,
        width: u32,
    ) -> Self {
        Self::new_with_width(image, settings, style, inline, width, None)
    }

    fn new_with_width(
        image: &EmbeddedImage,
        settings: Settings,
        style: &Style,
        inline: bool,
        width: u32,
        forced_width: Option<u32>,
    ) -> Self {
        Self::new_with_width_and_box_insets(
            image,
            settings,
            style,
            inline,
            width,
            forced_width,
            None,
            false,
            None,
        )
    }

    fn new_with_float_width(
        image: &EmbeddedImage,
        settings: Settings,
        style: &Style,
        inline: bool,
        width: u32,
        forced_width: u32,
        edges: crate::float_layout::BoxEdges,
        percentage_height: Option<u32>,
    ) -> Self {
        let box_insets = (style.box_sizing == crate::book_style::BoxSizing::BorderBox)
            .then_some((edges.horizontal(), edges.vertical()));
        let mut sizing = Self::new_with_width_and_box_insets(
            image,
            settings,
            style,
            inline,
            width,
            Some(forced_width),
            box_insets,
            percentage_height.is_none(),
            percentage_height,
        );
        sizing.output_width = width
            .max(forced_width)
            .min(MAX_IMAGE_PIXELS.min(u32::MAX as usize) as u32);
        sizing
    }

    fn new_with_width_and_box_insets(
        image: &EmbeddedImage,
        settings: Settings,
        style: &Style,
        inline: bool,
        width: u32,
        forced_width: Option<u32>,
        box_insets: Option<(u32, u32)>,
        ignore_percentage_height: bool,
        percentage_height: Option<u32>,
    ) -> Self {
        // Inline artwork shares its line with a font strut below the baseline.
        let height = if inline {
            settings
                .text_height()
                .saturating_sub((settings.font_size * 2.0).ceil() as u32)
                .max(1)
        } else {
            settings.text_height()
        };
        let font_size = style.font_pixels(settings);
        let html_scale = if settings.render_dpi == 0 {
            1.
        } else {
            f32::from(settings.render_dpi) / 96.
        };
        // An SVG cover whose viewport is the whole page fits the page as
        // CREngine draws it: as wide as the text area, then scaled down to
        // the page height with its aspect kept.
        let fit_page = image.fit_page
            && !inline
            && style.image_width.is_none()
            && style.image_height.is_none();
        // A viewport sized as a share of the page fits that box: its share of
        // the text width, scaled down to its share of the page height.
        let page_fraction = image
            .page_fraction
            .filter(|_| !inline && style.image_width.is_none() && style.image_height.is_none());
        let mut requested_width = forced_width.map(f64::from).or_else(|| {
            if fit_page {
                return Some(f64::from(width));
            }
            if let Some((share, _)) = page_fraction {
                return Some(f64::from(width) * f64::from(share));
            }
            style.image_width.map_or_else(
                || image.width.map(|px| f64::from(px * html_scale)),
                |value| value.pixels(width, font_size).map(f64::from),
            )
        });
        requested_width = requested_width.filter(|v| v.is_finite());
        // CREngine applies a percentage height only against a definite
        // containing height (lvrend.cpp `getStyledImageSize`); otherwise it is
        // auto, so `<img style="height:100%">` on a cover keeps its natural
        // size rather than filling the page.
        let mut requested_height = if (ignore_percentage_height || percentage_height.is_none())
            && matches!(
                style.image_height,
                Some(crate::book_style::ImageLength::Fraction(_))
            ) {
            None
        } else {
            style
                .image_height
                .map_or_else(
                    || image.height.map(|px| px * html_scale),
                    |value| {
                        let available =
                            if matches!(value, crate::book_style::ImageLength::Fraction(_)) {
                                percentage_height.unwrap_or(height)
                            } else {
                                height
                            };
                        value.pixels(available, font_size)
                    },
                )
                .filter(|v| v.is_finite())
                .map(f64::from)
        };
        let mut max_width = style
            .image_max_width
            .and_then(|value| value.pixels(width, font_size))
            .filter(|v| v.is_finite() && *v > 0.0)
            .map(f64::from);
        // Keep the viewport as the raster-output bound. A percentage CSS
        // height is resolved separately only when float planning supplies a
        // definite containing-block basis.
        let mut max_height = style
            .image_max_height
            .filter(|value| {
                !matches!(value, crate::book_style::ImageLength::Fraction(_))
                    || percentage_height.is_some()
            })
            .and_then(|value| {
                let available = if matches!(value, crate::book_style::ImageLength::Fraction(_)) {
                    percentage_height.unwrap_or(height)
                } else {
                    height
                };
                value.pixels(available, font_size)
            })
            .filter(|v| v.is_finite() && *v > 0.0)
            .map(f64::from);
        if let Some((_, share)) = page_fraction {
            let limit = f64::from(height) * f64::from(share);
            max_height = Some(max_height.map_or(limit, |value| value.min(limit)));
        }
        // Cross-axis or inverted constraints need the full replaced-element
        // algorithm; keep those cases on the existing image path.
        let mut resolved_min_width = style
            .image_min_width
            .map(|value| value.pixels_with_settings(width, &settings))
            .filter(|value| value.is_finite() && *value > 0.0)
            .map(f64::from);
        let mut resolved_min_height = match style.min_height {
            Some(ImageLength::Pixels(value) | ImageLength::Physical(value))
                if value.is_finite() && value > 0.0 =>
            {
                Some(f64::from(value))
            }
            Some(ImageLength::Em(value) | ImageLength::RootEm(value))
                if value.is_finite() && value > 0.0 =>
            {
                let pixels = value * font_size;
                (pixels.is_finite() && pixels > 0.0).then_some(f64::from(pixels))
            }
            Some(ImageLength::Fraction(value)) if percentage_height.is_some() => {
                let pixels = value * percentage_height.unwrap_or_default() as f32;
                (pixels.is_finite() && pixels > 0.0).then_some(f64::from(pixels))
            }
            _ => None,
        };
        let min_height_active = style.min_height.is_some_and(|value| {
            !matches!(value, ImageLength::Auto)
                && (!matches!(value, ImageLength::Fraction(_)) || percentage_height.is_some())
        });
        let max_height_active = style.image_max_height.is_some_and(|value| {
            !matches!(value, ImageLength::Auto)
                && (!matches!(value, ImageLength::Fraction(_)) || percentage_height.is_some())
        });
        let max_width_active = style
            .image_max_width
            .is_some_and(|value| !matches!(value, ImageLength::Auto));
        let mut box_constraints_valid = true;
        if let Some((horizontal_insets, vertical_insets)) = box_insets {
            let horizontal_insets = f64::from(horizontal_insets);
            let vertical_insets = f64::from(vertical_insets);
            // Forced float widths already describe the image content box.
            // Other definite dimensions and CSS bounds describe its border box.
            if forced_width.is_none()
                && (style
                    .image_width
                    .is_some_and(|value| !matches!(value, crate::book_style::ImageLength::Auto))
                    || style.image_width.is_none() && image.width.is_some())
            {
                requested_width = requested_width.and_then(|value| {
                    let content = value - horizontal_insets;
                    let valid = content.is_finite() && content > 0.0;
                    box_constraints_valid &= valid;
                    valid.then_some(content)
                });
            }
            if style
                .image_height
                .is_some_and(|value| !matches!(value, crate::book_style::ImageLength::Auto))
                || style.image_height.is_none() && image.height.is_some()
            {
                requested_height = requested_height.and_then(|value| {
                    let content = value - vertical_insets;
                    let valid = content.is_finite() && content > 0.0;
                    box_constraints_valid &= valid;
                    valid.then_some(content)
                });
            }
            max_width = max_width.map(|value| {
                let content = value - horizontal_insets;
                box_constraints_valid &= content.is_finite() && content > 0.0;
                content
            });
            max_height = max_height.map(|value| {
                let content = value - vertical_insets;
                box_constraints_valid &= content.is_finite() && content > 0.0;
                content
            });
            resolved_min_width =
                resolved_min_width.map(|value| (value - horizontal_insets).max(0.0));
            resolved_min_height =
                resolved_min_height.map(|value| (value - vertical_insets).max(0.0));
        }
        // Do not admit partial constraint sets: an unresolved declaration must
        // retain the previous sizing behavior, not expose an earlier limit.
        let resolved = |specified: bool, value: Option<f64>| !specified || value.is_some();
        let cross_axis_constraints =
            (style.image_min_width.is_some() && max_height_active
                || min_height_active && max_width_active
                || style.image_min_width.is_some() && min_height_active)
                && resolved(style.image_min_width.is_some(), resolved_min_width)
                && resolved(min_height_active, resolved_min_height)
                && resolved(max_width_active, max_width)
                && resolved(max_height_active, max_height)
                && (ignore_percentage_height
                    || percentage_height.is_some()
                    || !matches!(style.image_height, Some(ImageLength::Fraction(_))))
                && (style.image_width.is_none_or(|value| {
                    matches!(value, ImageLength::Auto | ImageLength::FitContent)
                }) || requested_width.is_some())
                && (style.image_height.is_none_or(|value| {
                    matches!(value, ImageLength::Auto | ImageLength::FitContent)
                }) || ignore_percentage_height
                    && matches!(style.image_height, Some(ImageLength::Fraction(_)))
                    || requested_height.is_some())
                && resolved_min_width
                    .zip(max_width)
                    .is_none_or(|(min, max)| min <= max)
                && resolved_min_height
                    .zip(max_height)
                    .is_none_or(|(min, max)| min <= max)
                && requested_width.is_none_or(|value| value.is_finite() && value > 0.0)
                && requested_height.is_none_or(|value| value.is_finite() && value > 0.0);
        let min_width = resolved_min_width.filter(|minimum| {
            cross_axis_constraints
                || (!max_height_active
                    && !min_height_active
                    && match style.image_max_width {
                        None | Some(ImageLength::Auto) => true,
                        Some(_) => max_width.is_some_and(|maximum| *minimum <= maximum),
                    })
        });
        // A percentage height participates only when float planning supplied
        // a definite containing-block height. Otherwise it remains ignored.
        let min_height = if cross_axis_constraints {
            resolved_min_height
        } else if !max_width_active && style.image_min_width.is_none() {
            resolved_min_height
        } else {
            None
        }
        .filter(|minimum| {
            !max_height_active || max_height.is_some_and(|maximum| *minimum <= maximum)
        });
        Self {
            width,
            output_width: width,
            height,
            requested_width,
            requested_height,
            max_width,
            max_height,
            min_width,
            min_height,
            cross_axis_constraints,
            render_dpi: settings.render_dpi,
            box_constraints_valid,
            fit_box: page_fraction.is_some(),
        }
    }

    fn target(&self, original_w: u32, original_h: u32) -> (u32, u32) {
        let intrinsic_scale = if self.render_dpi == 0 {
            1.
        } else {
            f64::from(self.render_dpi) / 96.
        };
        let ratio = f64::from(original_w) / f64::from(original_h);
        let max_width = self.max_width.unwrap_or(f64::INFINITY);
        let max_height = self.max_height.unwrap_or(f64::INFINITY);
        let (mut w, mut h) = if self.cross_axis_constraints {
            self.cross_axis_target(original_w, original_h, ratio, intrinsic_scale)
        } else {
            match (self.requested_width, self.requested_height) {
                // If the width is definite, the height cap does not change it.
                (Some(width), None) if self.fit_box => {
                    let width = width.min(max_width);
                    let height = width / ratio;
                    if height > max_height {
                        (max_height * ratio, max_height)
                    } else {
                        (width, height)
                    }
                }
                (Some(width), height) => {
                    let width = width.min(max_width);
                    let height = height.unwrap_or(width / ratio).min(max_height);
                    (width, height)
                }
                (None, Some(height)) => {
                    let height = height.min(max_height);
                    ((height * ratio).min(max_width), height)
                }
                (None, None) => {
                    let width = f64::from(original_w) * intrinsic_scale;
                    let height = width / ratio;
                    let scale = (max_width / width).min(max_height / height).min(1.0);
                    (width * scale, height * scale)
                }
            }
        };
        if !self.cross_axis_constraints
            && let Some(minimum) = self.min_width
            && w < minimum
        {
            w = minimum;
            if self.requested_height.is_none() {
                h = w / ratio;
            }
        }
        if !self.cross_axis_constraints
            && let Some(minimum) = self.min_height
            && h < minimum
        {
            h = minimum;
            if self.requested_width.is_none() {
                w = h * ratio;
            }
        }
        let scale = (f64::from(self.output_width) / w)
            .min(f64::from(self.height) / h)
            .min(1.0);
        (
            (w * scale).round().clamp(1.0, f64::from(self.output_width)) as u32,
            (h * scale).round().clamp(1.0, f64::from(self.height)) as u32,
        )
    }

    // CRE's replaced-element rules distinguish authored dimensions from
    // intrinsic dimensions and can distort the ratio for opposing limits.
    fn cross_axis_target(
        &self,
        original_w: u32,
        original_h: u32,
        ratio: f64,
        intrinsic_scale: f64,
    ) -> (f64, f64) {
        let min_w = self.min_width.unwrap_or(0.0);
        let min_h = self.min_height.unwrap_or(0.0);
        let max_w = self.max_width.unwrap_or(f64::INFINITY);
        let max_h = self.max_height.unwrap_or(f64::INFINITY);
        if self.requested_width.is_some() || self.requested_height.is_some() {
            let mut w = self
                .requested_width
                .unwrap_or_else(|| self.requested_height.unwrap() * ratio)
                .min(max_w)
                .max(min_w);
            let mut h = self.requested_height.unwrap_or(w / ratio);
            if h > max_h {
                h = max_h;
                if self.requested_width.is_none() {
                    w = (h * ratio).min(max_w).max(min_w);
                }
            }
            if h < min_h {
                h = min_h;
                if self.requested_width.is_none() {
                    w = (h * ratio).min(max_w).max(min_w);
                }
            }
            return (w, h);
        }

        let w = f64::from(original_w) * intrinsic_scale;
        let h = f64::from(original_h) * intrinsic_scale;
        if w > max_w {
            if h > max_h {
                if max_w <= max_h * w / h {
                    (max_w, (max_w * h / w).max(min_h))
                } else {
                    ((max_h * w / h).max(min_w), max_h)
                }
            } else if h < min_h {
                (max_w, min_h)
            } else {
                (max_w, (max_w * h / w).max(min_h))
            }
        } else if h > max_h {
            if w < min_w {
                (min_w, max_h)
            } else {
                ((max_h * w / h).max(min_w), max_h)
            }
        } else if w < min_w {
            if h < min_h && min_w <= min_h * w / h {
                ((min_h * w / h).min(max_w), min_h)
            } else {
                (min_w, (min_w * h / w).min(max_h))
            }
        } else if h < min_h {
            ((min_h * w / h).min(max_w), min_h)
        } else {
            (w, h)
        }
    }
}

/// Resolve the same bounded replaced-image target used by the raster loader,
/// with a separately probed intrinsic size for float planning.
pub(crate) fn floated_image_target_size(
    image: &EmbeddedImage,
    settings: Settings,
    style: &Style,
    width: u32,
    intrinsic: (u32, u32),
    edges: crate::float_layout::BoxEdges,
    percentage_height: Option<u32>,
) -> Option<(u32, u32)> {
    let sizing = if style.box_sizing == crate::book_style::BoxSizing::BorderBox {
        ImageSizing::new_with_width_and_box_insets(
            image,
            settings,
            style,
            false,
            width,
            None,
            Some((edges.horizontal(), edges.vertical())),
            percentage_height.is_none(),
            percentage_height,
        )
    } else {
        ImageSizing::new_with_width_and_box_insets(
            image,
            settings,
            style,
            false,
            width,
            None,
            None,
            percentage_height.is_none(),
            percentage_height,
        )
    };
    if !sizing.box_constraints_valid {
        return None;
    }
    let target = sizing.target(intrinsic.0, intrinsic.1);
    (target.0 > 0 && target.1 > 0).then_some(target)
}

pub(crate) fn load_vertical_page_image(
    book: &mut Book,
    chapter_href: &str,
    image: &EmbeddedImage,
    settings: Settings,
    style: &Style,
    background: Option<u8>,
    math_font: Option<(&[u8], u32)>,
    cache_pixels: usize,
) -> Option<(String, GrayImage, (u32, u32))> {
    let sizing = ImageSizing::new(image, settings, style, false, settings.text_width());
    load_image(
        book,
        chapter_href,
        image,
        settings,
        sizing,
        style.font_pixels(settings),
        math_font,
        cache_pixels,
        style.background.or(background),
    )
}

fn load_image(
    book: &mut Book,
    chapter_href: &str,
    image: &EmbeddedImage,
    settings: Settings,
    sizing: ImageSizing,
    math_font_size: f32,
    math_font: Option<(&[u8], u32)>,
    cache_pixels: usize,
    background: Option<u8>,
) -> Option<(String, GrayImage, (u32, u32))> {
    let width = sizing.width;
    let height = sizing.height;
    let target = |original_w, original_h| sizing.target(original_w, original_h);
    let styled_size = (sizing.requested_width.is_some()
        || sizing.requested_height.is_some()
        || sizing.max_width.is_some()
        || sizing.max_height.is_some()
        || sizing.min_width.is_some()
        || sizing.min_height.is_some()
        || !matches!(sizing.render_dpi, 0 | 96))
    .then_some(&target as &dyn Fn(u32, u32) -> (u32, u32));
    let filter = if settings.smooth_images {
        // KOReader calls its higher quality path "Best". Lanczos3 is a
        // sharper reconstruction filter than the previous bilinear path.
        FilterType::Lanczos3
    } else {
        FilterType::Nearest
    };
    let preview_size = |w: u32, h: u32| {
        let scale = ((cache_pixels as f64) / (u64::from(w) * u64::from(h)) as f64)
            .sqrt()
            .min(1.0);
        let cw = ((w as f64 * scale) as u32)
            .clamp(1, w)
            .min(cache_pixels as u32);
        let ch = ((h as f64 * scale) as u32)
            .clamp(1, h)
            .min((cache_pixels / cw as usize) as u32);
        (cw, ch)
    };
    let cache_vector = |path, pixels: GrayImage| {
        let display = pixels.dimensions();
        let (cw, ch) = preview_size(display.0, display.1);
        let preview = if (cw, ch) == display {
            pixels
        } else {
            image::imageops::resize(&pixels, cw, ch, filter)
        };
        Some((path, preview, display))
    };
    if let Some(mathml) = &image.mathml {
        let svg = crate::mathml::render_to_svg_with_font(mathml, math_font_size, math_font).ok()?;
        let art = svg_image::rasterize_with_background(
            svg.as_bytes(),
            width,
            height,
            MAX_IMAGE_PIXELS,
            styled_size,
            background.unwrap_or(255),
        )
        .ok()?;
        return cache_vector(image.href.clone(), art);
    }
    if let Some(xml) = &image.inline_svg {
        let (art, _) = svg_image::render_inline_with_background(
            book,
            chapter_href,
            xml,
            width,
            height,
            MAX_IMAGE_PIXELS,
            styled_size,
            background.unwrap_or(255),
        )
        .ok()?;
        return cache_vector(image.href.clone(), art);
    }
    let image_href = &image.href;
    let embedded = image_href.starts_with("data:");
    let path = if embedded {
        svg_image::data_image_key(image_href)?
    } else {
        Book::resolve(chapter_href, image_href).ok()?
    };
    if embedded && image_href.starts_with("data:image/svg+xml") {
        let svg = svg_image::svg_data_document(image_href).ok()?;
        let art = svg_image::rasterize_with_background(
            &svg,
            width,
            height,
            MAX_IMAGE_PIXELS,
            styled_size,
            background.unwrap_or(255),
        )
        .ok()?;
        return cache_vector(path, art);
    }
    if !embedded && svg_image::is_package_svg(&path) {
        if image_href
            .split_once('#')
            .is_some_and(|(_, fragment)| !fragment.is_empty())
        {
            return None;
        }
        let bytes = book
            .resource_limited(&path, svg_image::MAX_SVG_BYTES)
            .ok()?;
        let (art, _) = svg_image::render_inline_with_background(
            book,
            &path,
            std::str::from_utf8(&bytes).ok()?,
            width,
            height,
            MAX_IMAGE_PIXELS,
            styled_size,
            background.unwrap_or(255),
        )
        .ok()?;
        return cache_vector(path, art);
    }
    let mut bytes = if embedded {
        svg_image::svg_data_image(image_href, svg_image::MAX_SVG_BYTES).ok()?
    } else {
        book.resource(&path).ok()?
    };
    let raster_name = if embedded {
        image_href.as_str()
    } else {
        path.as_str()
    };
    if let Some(converted) = supported_extra_raster_as_png(&bytes, raster_name).ok()? {
        bytes = converted;
    }
    let (w, h) = crate::epub_raster_dimensions(&bytes).ok()?;
    // A decode is transient. The cache retains only the display-sized grayscale preview.
    if u64::from(w) * u64::from(h) > MAX_IMAGE_PIXELS as u64 {
        return None;
    }
    if let Some(oriented) = oriented_jpeg(&bytes).ok()? {
        let (oriented_w, oriented_h) = oriented.dimensions();
        let display = target(oriented_w, oriented_h);
        let stored = preview_size(display.0, display.1);
        let pixels = if stored == (oriented_w, oriented_h) {
            oriented
        } else {
            image::imageops::resize(&oriented, stored.0, stored.1, filter)
        };
        return Some((path, pixels, display));
    }
    let display = target(w, h);
    let stored = preview_size(display.0, display.1);
    let mut image = if crate::gif_image::has_signature(&bytes) {
        DynamicImage::ImageLuma8(crate::gif_image::gray(&bytes).ok()?)
    } else {
        image_reader(&bytes).ok()?.decode().ok()?
    };
    if stored != (w, h) {
        image = image.resize_exact(stored.0, stored.1, filter);
    }
    Some((
        path,
        grayscale_image_on(image, background.unwrap_or(255)),
        display,
    ))
}

// Only EXIF-oriented JPEGs take this route. All identity-orientation images
// keep their existing decoding and scaling behavior. Rotate after grayscale
// conversion so the additional orientation buffer is bounded to one byte per
// source pixel instead of retaining another full RGB image.
fn oriented_jpeg(bytes: &[u8]) -> Result<Option<GrayImage>> {
    use image::metadata::Orientation;

    if !bytes.starts_with(b"\xff\xd8\xff") {
        return Ok(None);
    }
    let mut decoder = image_reader(bytes)?.into_decoder()?;
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    if orientation == Orientation::NoTransforms {
        return Ok(None);
    }
    let (width, height) = decoder.dimensions();
    if !crate::comic::image_dimensions_valid(width, height)
        || decoder.total_bytes() > 24 * 1024 * 1024
    {
        return Err("The EPUB JPEG exceeds Reader's decoded image limit".into());
    }
    let gray = grayscale_image(DynamicImage::from_decoder(decoder)?);
    let mut oriented = DynamicImage::ImageLuma8(gray);
    oriented.apply_orientation(orientation);
    Ok(Some(oriented.into_luma8()))
}

// Keep the original package bytes and href unchanged; conversion is local to
// illustration consumers and uses the bounded still-WebP and TIFF decoders.
fn supported_extra_raster_as_png(bytes: &[u8], name: &str) -> Result<Option<Vec<u8>>> {
    if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        let converted = crate::comic::ImagePage::webp_as_png(bytes)?;
        if converted.len() as u64 > crate::comic::MAX_WEBP_BYTES {
            return Err("The converted WebP illustration exceeds Reader's size limit".into());
        }
        return Ok(Some(converted));
    }
    if bytes.starts_with(b"II*\0") || bytes.starts_with(b"MM\0*") {
        use image::ImageEncoder;
        const MAX_TIFF_ILLUSTRATION: usize = 8 * 1024 * 1024;
        if bytes.len() > MAX_TIFF_ILLUSTRATION {
            return Err("The TIFF illustration exceeds Reader's size limit".into());
        }
        let gray = crate::tiff_image::decode(bytes)?;
        let mut converted = Vec::new();
        image::codecs::png::PngEncoder::new(&mut converted).write_image(
            &gray,
            gray.width(),
            gray.height(),
            image::ExtendedColorType::L8,
        )?;
        if converted.len() > MAX_TIFF_ILLUSTRATION {
            return Err("The converted TIFF illustration exceeds Reader's size limit".into());
        }
        return Ok(Some(converted));
    }
    let normalized_name = if let Some(media) = name
        .strip_prefix("data:")
        .and_then(|data| data.split([';', ',']).next())
    {
        match media {
            "image/x-tga" | "image/tga" => "image.tga",
            "image/jxr" | "image/vnd.ms-photo" => "image.jxr",
            "image/jp2" | "image/jpeg2000" => "image.jp2",
            "image/x-icon" | "image/vnd.microsoft.icon" => "image.ico",
            "image/x-qoi" => "image.qoi",
            "application/x-farbfeld" | "image/farbfeld" => "image.ff",
            _ => "image.bin",
        }
    } else {
        name
    };
    crate::comic::ImagePage::additional_raster_as_png(bytes, normalized_name)
}

pub(crate) fn original_illustration(bytes: &[u8]) -> Result<ImagePage> {
    original_illustration_named(bytes, "")
}

pub(crate) fn original_illustration_named(bytes: &[u8], name: &str) -> Result<ImagePage> {
    let converted = supported_extra_raster_as_png(bytes, name)?;
    let bytes = converted.as_deref().unwrap_or(bytes);
    if crate::gif_image::has_signature(bytes) {
        return ImagePage::decode_gif(bytes);
    }
    if let Some(gray) = oriented_jpeg(bytes)? {
        return ImagePage::from_grayscale(gray.width(), gray.height(), gray.into_raw());
    }
    let gray = match image_reader(bytes) {
        Ok(reader) => {
            crate::epub_raster_dimensions(bytes)?;
            grayscale_image(reader.decode()?)
        }
        Err(_) => svg_image::rasterize(
            bytes,
            svg_image::MAX_SVG_SIDE,
            svg_image::MAX_SVG_SIDE,
            svg_image::MAX_SVG_PIXELS,
        )?,
    };
    ImagePage::from_grayscale(gray.width(), gray.height(), gray.into_raw())
}

fn grayscale_image(image: DynamicImage) -> GrayImage {
    grayscale_image_on(image, 255)
}

fn grayscale_image_on(image: DynamicImage, background: u8) -> GrayImage {
    if let DynamicImage::ImageLuma8(gray) = image {
        return gray;
    }
    let luma = image.into_luma_alpha8();
    GrayImage::from_fn(luma.width(), luma.height(), |x, y| {
        let [tone, opacity] = luma.get_pixel(x, y).0.map(u16::from);
        Luma([((tone * opacity + u16::from(background) * (255 - opacity) + 127) / 255) as u8])
    })
}

impl Illustration {
    fn origin_signed(&self, start: f32, columns: &Range<usize>) -> (i32, i32) {
        let column_start = columns.start as i64;
        let left = self.x.map_or_else(
            || column_start + (columns.len() as i64 - i64::from(self.display.0)) / 2,
            |x| column_start + i64::from(x),
        );
        (
            left.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
            (self.y - start).round() as i32,
        )
    }

    fn origin(&self, start: f32, columns: &Range<usize>) -> (usize, i32) {
        let (left, top) = self.origin_signed(start, columns);
        (left.max(0) as usize, top)
    }

    fn draw(&self, page: &mut [u8], range: &Range<f32>, stride: usize, columns: &Range<usize>) {
        if !self.painted {
            return;
        }
        let (x, top) = self.origin_signed(range.start, columns);
        let height = (page.len() / stride) as i32;
        let first = (-top).max(0);
        let last = (height - top).min(self.display.1 as i32);
        let width = i64::from(self.display.0);
        let image_left = i64::from(x);
        let visible_left = image_left.max(0).min(stride as i64);
        let visible_right = (image_left + width).max(0).min(stride as i64);
        if first >= last || visible_left >= visible_right {
            return;
        }
        let stored = self.pixels.width() as usize;
        for row in first..last {
            let source_row = row as u32 * self.pixels.height() / self.display.1;
            let source = &self.pixels.as_raw()[source_row as usize * stored..][..stored];
            let row_start = (top + row) as usize * stride;
            let start = row_start + visible_left as usize;
            let end = row_start + visible_right as usize;
            let dest = &mut page[start..end];
            if image_left >= 0 && visible_right == image_left + width && width as usize == stored {
                dest.copy_from_slice(source);
            } else {
                let source_offset = (visible_left - image_left).max(0) as usize;
                for (offset, out) in dest.iter_mut().enumerate() {
                    let image_x = source_offset + offset;
                    *out = source[image_x * stored / width as usize];
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::book_style::BookStyle;

    #[test]
    fn illustration_clips_a_negative_x_by_sampling_the_visible_source_region() {
        let pixels = GrayImage::from_raw(4, 1, vec![10, 40, 80, 160]).unwrap();
        let art = Illustration {
            block: 0,
            source_index: 0,
            mathml: false,
            display_math: false,
            painted: true,
            full_line: false,
            path: None,
            link: None,
            label: String::new(),
            x: Some(-2),
            y: 0.0,
            render_line: None,
            pixels: Arc::new(pixels),
            display: (4, 1),
        };
        let mut page = vec![255; 4];
        art.draw(&mut page, &(0.0..1.0), 4, &(0..4));
        assert_eq!(page, [80, 160, 255, 255]);

        let right_clipped = Illustration { x: Some(2), ..art };
        let mut page = vec![255; 4];
        right_clipped.draw(&mut page, &(0.0..1.0), 4, &(0..4));
        assert_eq!(page, [255, 255, 10, 40]);
    }

    #[test]
    fn additional_epub_rasters_use_the_package_extension_or_data_uri_mime_hint() {
        const TGA: &[u8] = &[
            0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2, 0, 1, 0, 24, 0, 0, 0, 0, 255, 255, 255,
        ];
        let original = TGA.to_vec();
        let package = supported_extra_raster_as_png(TGA, "EPUB/images/plate.tga")
            .unwrap()
            .unwrap();
        let embedded = supported_extra_raster_as_png(TGA, "data:image/x-tga;base64,fixture")
            .unwrap()
            .unwrap();
        assert_eq!(package, embedded);
        let decoded = ImagePage::decode(&package).unwrap();
        assert_eq!(decoded.page_size(), (2.0, 1.0));
        assert_eq!(decoded.fit(2, 1, 0).unwrap(), vec![0, 255]);
        let opened = original_illustration_named(TGA, "EPUB/images/plate.tga").unwrap();
        assert_eq!(opened.page_size(), (2.0, 1.0));
        assert_eq!(opened.fit(2, 1, 0).unwrap(), vec![0, 255]);
        assert_eq!(TGA, original.as_slice());

        let mut standard = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageLuma8(image::GrayImage::from_pixel(1, 1, image::Luma([0])))
            .write_to(&mut standard, image::ImageFormat::Png)
            .unwrap();
        assert!(
            supported_extra_raster_as_png(standard.get_ref(), "EPUB/images/plate.png")
                .unwrap()
                .is_none()
        );
    }

    // Pinned CREngine (`ldomNode::getNodeListMarker`) follows an outside
    // bullet, and the dot of a numbered marker, with an EN SPACE: half an em
    // between the marker and the item text. Seen side by side with the pinned
    // KOReader runtime on an unstyled EPUB (2026-12-18).
    #[test]
    fn outside_markers_leave_an_en_space_before_the_item_text_as_in_cre() {
        let fonts = [crate::test_fixture("fonts/NotoSans-Regular.ttf")];
        let settings = Settings {
            width: 610,
            height: 900,
            font_size: 30.0,
            margin: 30,
            ..Settings::default()
        };
        let fixture = crate::test_fixture("field-notes-epub3.epub");
        let probe = crate::Probe::from_book_content(
            Book::open(&fixture).unwrap(),
            crate::Engine::Parley,
            &fonts,
            settings,
            0,
            Some(
                "<html><body><ul><li>Pilot boat</li></ul><ol><li>Check the moorings.</li></ol></body></html>"
                    .into(),
            ),
        )
        .unwrap();
        let crate::Renderer::Parley(engine) = &probe.renderer else {
            panic!()
        };
        assert_eq!(engine.markers.len(), 2);
        for (marker, text) in [("Pilot boat", 0), ("Check the moorings", 1)]
            .map(|(text, marker)| (&engine.markers[marker], text))
        {
            let paragraph = engine
                .paragraphs
                .iter()
                .find(|p| p.key == probe.matches(text)[0].block)
                .unwrap();
            let right = match &marker.paint {
                MarkerPaint::Shape(_) => marker.x + (marker.bottom - marker.top),
                MarkerPaint::Text { layout, .. } => marker.x + layout.width(),
            };
            let gap = paragraph.x - right;
            assert!(
                (gap - settings.font_size * 0.5).abs() <= 2.0,
                "{text}: gap {gap} for a {} px font",
                settings.font_size
            );
        }
    }

    #[test]
    fn authored_lists_paint_marker_gutters_and_keep_search_selection_and_source_anchors() {
        let original = include_str!("../tests/fixtures/publisher-lists.xhtml");
        let fonts = [crate::test_fixture("fonts/NotoSans-Regular.ttf")];
        let settings = Settings {
            width: 610,
            height: 900,
            font_size: 29.0,
            margin: 30,
            ..Settings::default()
        };
        let fixture = crate::test_fixture("field-notes-epub3.epub");
        let open = |s: &str| {
            crate::Probe::from_book_content(
                Book::open(&fixture).unwrap(),
                crate::Engine::Parley,
                &fonts,
                settings,
                0,
                Some(s.to_owned()),
            )
            .unwrap()
        };
        let mut probe = open(original);
        let altered = original.replace("start=\"8\"", "start=\"7\"");
        let mut alternate = open(&altered);
        assert_ne!(probe.capture(0).unwrap(), alternate.capture(0).unwrap());
        assert_eq!(probe.coverage().0, probe.coverage().1);
        assert_eq!(probe.matches("13. Record").len(), 1);
        assert!(probe.matches("8. Carry").is_empty());
        let crate::Renderer::Parley(engine) = &probe.renderer else {
            panic!()
        };
        // First item, next item, two inner bullets and the two reversed alphabetical items.
        // Continued paragraph, author-supplied ordinal and CSS-suppressed list are unmarked.
        assert_eq!(engine.markers.len(), 6);
        let first = &engine.paragraphs[1];
        let nested = engine
            .paragraphs
            .iter()
            .find(|p| p.key == probe.matches("Yellow flag")[0].block)
            .unwrap();
        assert!(first.x > 25.0 && nested.x > first.x);
        assert_eq!(engine.paragraphs[2].x, first.x);
        let start = probe.matches("lantern")[0].clone();
        let end = crate::Anchor {
            raw_caret: None,
            offset: start.offset + "lantern".len(),
            ..start.clone()
        };
        let selection = probe.select_range(&start, &end).unwrap();
        let page = probe.page_for(&start).unwrap();
        let rect = probe.selection_rects(page, &selection)[0];
        assert_eq!(
            probe
                .word_at(
                    page,
                    (rect.x + rect.width / 2) as f32,
                    (rect.y + rect.height / 2) as f32
                )
                .unwrap()
                .text,
            "lantern"
        );
        assert!(
            probe
                .word_at(
                    page,
                    settings.side_margin() as f32 + first.x / 3.0,
                    (rect.y + rect.height / 2) as f32
                )
                .is_none()
        );
        let moved = crate::Probe::from_book_content(
            Book::open(&fixture).unwrap(),
            crate::Engine::Parley,
            &fonts,
            Settings {
                font_size: 40.0,
                ..settings
            },
            0,
            Some(original.to_owned()),
        )
        .unwrap();
        assert!(moved.page_for(&selection.start).is_some());
        assert_eq!(
            moved
                .select_range(&selection.start, &selection.end)
                .unwrap()
                .text,
            selection.text
        );
    }

    // The pinned CREngine stock inside-marker renderer (`lvrend.cpp`) places the
    // marker on the first line of the item. The canonical text, anchors, search
    // and selection stay those of the outside-marker layout.
    #[test]
    fn inside_list_markers_share_the_first_line_without_changing_source_anchors() {
        let inside_markup = r#"<html><body>
          <ol style="list-style-position:inside">
            <li>First item stays selectable and wraps onto a second line in this narrow reading column.</li>
            <li>Second item remains a separate source block.</li>
          </ol>
        </body></html>"#;
        let outside_markup = inside_markup.replace("inside", "outside");
        let fonts = [crate::test_fixture("fonts/NotoSans-Regular.ttf")];
        let settings = Settings {
            width: 380,
            height: 720,
            font_size: 30.0,
            margin: 24,
            base_stylesheet: crate::BaseStylesheet::None,
            ..Settings::default()
        };
        let fixture = crate::test_fixture("field-notes-epub3.epub");
        let open = |markup: &str| {
            crate::Probe::from_book_content(
                Book::open(&fixture).unwrap(),
                crate::Engine::Parley,
                &fonts,
                settings,
                0,
                Some(markup.to_owned()),
            )
            .unwrap()
        };
        let mut inside = open(&inside_markup);
        let mut outside = open(&outside_markup);
        let inside_hits = inside.matches("First item");
        let outside_hits = outside.matches("First item");
        assert_eq!(inside_hits.len(), 1);
        assert_eq!(inside_hits.len(), outside_hits.len());
        let inside_hit = inside_hits[0].clone();
        let outside_hit = outside_hits[0].clone();

        assert_eq!(inside.coverage().0, inside.coverage().1);
        assert_eq!(outside.coverage().0, outside.coverage().1);
        assert_eq!(inside_hit.chapter, outside_hit.chapter);
        assert_eq!(inside_hit.offset, outside_hit.offset);

        let crate::Renderer::Parley(inside_chapter) = &inside.renderer else {
            panic!()
        };
        let crate::Renderer::Parley(outside_chapter) = &outside.renderer else {
            panic!()
        };
        assert_eq!(inside_chapter.markers.len(), 2);
        assert_eq!(outside_chapter.markers.len(), 2);

        let first = inside_chapter
            .paragraphs
            .iter()
            .find(|paragraph| paragraph.key == inside_hit.block)
            .unwrap();
        assert!(
            first
                .layout
                .inline_boxes()
                .any(|item| item.id == INLINE_LIST_MARKER_ID)
        );
        let first_outside = outside_chapter
            .paragraphs
            .iter()
            .find(|paragraph| paragraph.key == outside_hit.block)
            .unwrap();
        assert!(
            !first_outside
                .layout
                .inline_boxes()
                .any(|item| item.id == INLINE_LIST_MARKER_ID)
        );

        assert_ne!(inside.capture(0).unwrap(), outside.capture(0).unwrap());
        let mut end = inside_hit.clone();
        end.offset += "First item".len();
        let selection = inside.select_range(&inside_hit, &end).unwrap();
        assert_eq!(selection.text, "First item");
        assert!(inside.page_for(&inside_hit).is_some());
    }

    // Measured in installed KOReader v2026.07.1 with the same markup
    // (scripts/koreader-list-marker-inside-check.lua): the inside marker's first line starts at
    // x=63 and the wrapped lines start at x=59, left of the marker. The outside marker's wrapped
    // lines start at x=99, right of it. Reader's raster must show the same order.
    #[test]
    fn inside_marker_wrapped_lines_start_left_of_the_marker_as_in_koreader() {
        let fonts = [crate::test_fixture("fonts/NotoSans-Regular.ttf")];
        let settings = Settings {
            width: 380,
            height: 720,
            font_size: 30.0,
            margin: 24,
            base_stylesheet: crate::BaseStylesheet::None,
            ..Settings::default()
        };
        let fixture = crate::test_fixture("field-notes-epub3.epub");
        let markup = |position: &str| {
            format!(
                r#"<html><body><ol style="list-style-position:{position}"><li>First item stays selectable and wraps onto a second line in this narrow reading column.</li><li>Second item remains a separate source block.</li></ol></body></html>"#
            )
        };
        // Left edge of each text row band, top to bottom, from the page raster.
        let bands = |position: &str| {
            let mut probe = crate::Probe::from_book_content(
                Book::open(&fixture).unwrap(),
                crate::Engine::Parley,
                &fonts,
                settings,
                0,
                Some(markup(position)),
            )
            .unwrap();
            let pixels = probe.capture(0).unwrap();
            let width = settings.width as usize;
            let mut bands: Vec<(usize, usize)> = Vec::new();
            let mut open: Option<usize> = None;
            for y in 0..settings.height as usize {
                let row = &pixels[y * width..(y + 1) * width];
                let inked = row.iter().any(|&gray| gray < 192);
                match (inked, open) {
                    (true, None) => open = Some(y),
                    (false, Some(top)) => {
                        bands.push((top, y));
                        open = None;
                    }
                    _ => {}
                }
            }
            bands
                .into_iter()
                .map(|(top, bottom)| {
                    (top..bottom)
                        .flat_map(|y| {
                            pixels[y * width..(y + 1) * width]
                                .iter()
                                .position(|&gray| gray < 192)
                        })
                        .min()
                        .unwrap()
                })
                .collect::<Vec<usize>>()
        };
        let inside = bands("inside");
        let outside = bands("outside");
        assert!(
            inside.len() >= 2 && outside.len() >= 2,
            "{inside:?} {outside:?}"
        );
        assert!(inside[1] < inside[0], "inside lines: {inside:?}");
        assert!(outside[1] > outside[0], "outside lines: {outside:?}");
    }

    #[test]
    fn rtl_list_markers_remain_outside_source_text_and_bullets_survive_missing_font_symbols() {
        let markup = r#"<html><body><ol dir="rtl"><li>East wind</li></ol><ul><li>North</li></ul></body></html>"#;
        let fonts = [crate::test_fixture("fonts/NotoSans-Regular.ttf")];
        let settings = Settings {
            width: 580,
            height: 580,
            font_size: 30.0,
            margin: 25,
            base_stylesheet: crate::BaseStylesheet::None,
            ..Settings::default()
        };
        let fixture = crate::test_fixture("field-notes-epub3.epub");
        let probe = crate::Probe::from_book_content(
            Book::open(&fixture).unwrap(),
            crate::Engine::Parley,
            &fonts,
            settings,
            0,
            Some(markup.to_owned()),
        )
        .unwrap();
        let crate::Renderer::Parley(engine) = &probe.renderer else {
            panic!()
        };
        let text = &engine.paragraphs[0];
        assert!(text.layout.is_rtl());
        assert_eq!(text.x, 0.0);
        assert!(engine.markers[0].x > settings.text_width() as f32 * 0.75);
        for (kind, center, corner) in [
            (crate::list_marker::MarkerKind::Disc, 0, 255),
            (crate::list_marker::MarkerKind::Circle, 255, 255),
            (crate::list_marker::MarkerKind::Square, 0, 0),
        ] {
            let mut image = vec![255; 14 * 14];
            draw_bullet(&mut image, 14, 2.0, 2.0, 10.0, kind);
            assert_eq!(image[7 * 14 + 7], center);
            assert_eq!(image[2 * 14 + 2], corner);
            assert!(image[2 * 14 + 7] < 128);
        }
    }

    #[test]
    fn publisher_paragraph_indents_preserve_source_hits_search_and_saved_positions() {
        let original = include_str!("../tests/fixtures/paragraph-indents.xhtml");
        let settings = Settings {
            width: 600,
            height: 800,
            font_size: 32.0,
            margin: 24,
            base_stylesheet: crate::BaseStylesheet::None,
            ..Settings::default()
        };
        let fonts = [crate::test_fixture("fonts/NotoSans-Regular.ttf")];
        let book = crate::test_fixture("field-notes-epub3.epub");
        let open = |publisher_styles| {
            crate::Probe::from_book_content(
                Book::open(&book).unwrap(),
                crate::Engine::Parley,
                &fonts,
                Settings {
                    publisher_styles,
                    ..settings
                },
                0,
                Some(original.to_owned()),
            )
            .unwrap()
        };
        let mut styled = open(true);
        let mut plain = open(false);
        assert_ne!(styled.capture(0).unwrap(), plain.capture(0).unwrap());
        assert_eq!(styled.coverage(), plain.coverage());
        assert_eq!(styled.coverage().0, styled.coverage().1);
        for (id, word, first, rest) in [
            ("tide", "tide", 48.0, 0.0),
            ("pier", "pier", 0.0, 0.0),
            ("signal", "signal", 55.2, 0.0),
            ("weather", "Weather", 0.0, 32.0),
        ] {
            let saved = plain.fragment(id).unwrap();
            assert_eq!(styled.fragment(id).unwrap(), saved);
            assert!(styled.page_for(&saved).is_some());
            assert_eq!(plain.matches(word), styled.matches(word));
            let start = styled.matches(word).remove(0);
            let end = crate::Anchor {
                raw_caret: None,
                offset: start.offset + word.len(),
                ..start.clone()
            };
            let selection = styled.select_range(&start, &end).unwrap();
            assert_eq!(selection.text, word);
            let page = styled.page_for(&start).unwrap();
            let rect = styled.selection_rects(page, &selection)[0];
            assert_eq!(
                styled
                    .word_at(
                        page,
                        (rect.x + rect.width / 2) as f32,
                        (rect.y + rect.height / 2) as f32
                    )
                    .unwrap()
                    .text,
                word
            );
            let crate::Renderer::Parley(engine) = &styled.renderer else {
                panic!()
            };
            let p = engine
                .paragraphs
                .iter()
                .find(|p| p.key == start.block)
                .unwrap();
            for (line, expected) in [(0, first), (1, rest), (2, rest)] {
                let x = p.x + p.layout.get(line).unwrap().metrics().offset;
                assert!(
                    (x - expected).abs() <= 0.6,
                    "{id} line {line} starts at {x}, expected {expected}"
                );
            }
        }
    }

    #[test]
    fn signed_paragraph_indents_follow_the_cascade_and_stay_inside_the_column() {
        let filler =
            "Harbour lights reflected off the quiet water while the boat was waiting. ".repeat(6);
        let markup = format!(
            r#"<html style="font-size:1.5em"><body style="font-size:1em; text-indent:2em">
            <p style="font-size:0.5em">{filler}</p>
            <p style="text-indent:initial">{filler}</p>
            <p style="text-indent:1rem">{filler}</p>
            <p style="text-indent:0; text-indent:inherit">{filler}</p>
            <p style="text-indent:-1em">{filler}</p>
            <p style="text-indent:hanging -1em">{filler}</p>
            <p style="text-indent:1pt !important; text-indent:0">{filler}</p>
            <p style="text-indent:12px; text-indent:3foo">{filler}</p>
            <p style="text-indent:40000%">{filler}</p>
            <p dir="rtl" style="text-indent:24px">{filler}</p>
        </body></html>"#
        );
        let fonts = [crate::test_fixture("fonts/NotoSans-Regular.ttf")];
        let book = crate::test_fixture("field-notes-epub3.epub");
        let settings = Settings {
            width: 600,
            height: 800,
            font_size: 32.0,
            margin: 24,
            base_stylesheet: crate::BaseStylesheet::None,
            ..Settings::default()
        };
        let p = crate::Probe::from_book_content(
            Book::open(&book).unwrap(),
            crate::Engine::Parley,
            &fonts,
            settings,
            0,
            Some(markup),
        )
        .unwrap();
        assert_eq!(p.coverage().0, p.coverage().1);
        let crate::Renderer::Parley(engine) = &p.renderer else {
            panic!()
        };
        assert_eq!(engine.paragraphs.len(), 10);
        for (p, (first, rest)) in engine.paragraphs.iter().zip([
            (96.0, 0.0),
            (0.0, 0.0),
            (48.0, 0.0),
            (96.0, 0.0),
            (0.0, 48.0),
            (48.0, 0.0),
            (96.0 / 72.0, 0.0),
            (12.0, 0.0),
            (520.0, 0.0),
        ]) {
            for (line, expected) in [(0, first), (1, rest)] {
                assert!(
                    (p.layout.get(line).unwrap().metrics().offset + p.x - expected).abs() <= 0.6,
                    "line {line} expected {expected}"
                );
            }
        }
        let rtl = &engine.paragraphs[9];
        assert!(rtl.layout.is_rtl());
        for (line, inset) in [(0, 24.0), (1, 0.0)] {
            let m = rtl.layout.get(line).unwrap();
            let right = m.metrics().offset + m.metrics().advance;
            assert!(
                (right + inset - settings.text_width() as f32).abs() < 1.0,
                "rtl line {line} ends at {right}"
            );
        }
    }

    #[test]
    fn tight_publisher_leading_preserves_long_paragraphs_and_every_page_anchor() {
        let words = "Light from the harbour reached the shore. ".repeat(90);
        let markup = format!("<html><body><p style='line-height: 1'>{words}</p></body></html>");
        let settings = Settings {
            width: 540,
            height: 490,
            font_size: 38.0,
            margin: 28,
            ..Settings::default()
        };
        let fonts = [crate::test_fixture("fonts/NotoSans-Regular.ttf")];
        let path = crate::test_fixture("field-notes-epub3.epub");
        let mut probe = crate::Probe::from_book_content(
            Book::open(&path).unwrap(),
            crate::Engine::Parley,
            &fonts,
            settings,
            0,
            Some(markup),
        )
        .unwrap();
        assert!(probe.page_count() > 5);
        let (visible, total) = probe.coverage();
        assert!(total > 2_000);
        assert_eq!(visible, total);
        for page in 0..probe.page_count() {
            let anchor = probe.page_anchor(page).unwrap();
            assert_eq!(probe.page_for(&anchor), Some(page));
            assert!(probe.capture(page).unwrap().iter().any(|&gray| gray < 180));
        }
    }

    #[test]
    fn terminal_breaks_keep_end_anchors_on_the_last_painted_page() {
        let path = crate::test_fixture("field-notes-epub3.epub");
        let fonts = [crate::test_fixture("fonts/NotoSans-Regular.ttf")];
        let settings = Settings {
            width: 240,
            height: 200,
            font_size: 22.,
            margin: 10,
            ..Settings::default()
        };
        let markup = format!(
            "<html><body><p>First.<br/>{}<span id='last'>Last.</span>{}<span id='end'/></p></body></html>",
            "Body line.<br/>".repeat(8),
            "<br/>".repeat(17)
        );
        let mut probe = crate::Probe::from_book_content(
            Book::open(&path).unwrap(),
            crate::Engine::Parley,
            &fonts,
            settings,
            0,
            Some(markup),
        )
        .unwrap();
        let last = probe.page_count() - 1;
        assert!(last > 0);
        assert_eq!(probe.page_for(&probe.fragment("last").unwrap()), Some(last));
        assert_eq!(probe.page_for(&probe.fragment("end").unwrap()), Some(last));
        for page in 0..=last {
            assert!(probe.capture(page).unwrap().iter().any(|&gray| gray < 180));
            assert_eq!(
                probe.page_for(&probe.page_anchor(page).unwrap()),
                Some(page)
            );
        }
        let blank = crate::Probe::from_book_content(
            Book::open(&path).unwrap(),
            crate::Engine::Parley,
            &fonts,
            settings,
            0,
            Some("<html><body><p> </p></body></html>".into()),
        )
        .unwrap();
        assert_eq!(blank.page_count(), 1);
    }

    #[test]
    fn word_expansion_keeps_line_breaks_and_selection_geometry() {
        use parley::Cluster;

        let path = crate::test_fixture("field-notes-epub3.epub");
        let fonts = [crate::test_fixture("fonts/NotoSans-Regular.ttf")];
        let markup = "<html><body><p>Tide pools drift. Longshorewatch observes the moon. Sparse notes.</p></body></html>";
        let run = |word_expansion| {
            crate::Probe::from_book_content(
                Book::open(&path).unwrap(),
                crate::Engine::Parley,
                &fonts,
                Settings {
                    width: 420,
                    height: 460,
                    margin: 0,
                    font_size: 38.0,
                    alignment: crate::TextAlignment::Justify,
                    word_expansion,
                    disable_soft_hyphens: true,
                    automatic_hyphenation: false,
                    ..Settings::default()
                },
                0,
                Some(markup.into()),
            )
            .unwrap()
        };
        let compare = |probe: &crate::Probe| {
            let Renderer::Parley(engine) = &probe.renderer else {
                unreachable!()
            };
            let paragraph = &engine.paragraphs[0];
            let layout = &paragraph.layout;
            let text = &probe.source.blocks[0].text;
            let first_word = 0.."Tide".len();
            let cluster = |at| Cluster::from_byte_index(layout, at).unwrap().advance();
            let gaps = (cluster(1), cluster(first_word.end));
            let lines: Vec<_> = layout.lines().map(|line| line.text_range()).collect();
            let last = lines.last().unwrap().clone();
            let last_advances: Vec<_> = text[last.clone()]
                .char_indices()
                .map(|(offset, _)| cluster(last.start + offset))
                .collect();
            let choice = probe
                .select_range(
                    &probe.anchor(paragraph.key, first_word.start),
                    &probe.anchor(paragraph.key, first_word.end),
                )
                .unwrap();
            let rect = probe.selection_rects(0, &choice)[0];
            let selected = probe
                .word_at(
                    0,
                    (rect.x + rect.width / 2) as f32,
                    (rect.y + rect.height / 2) as f32,
                )
                .unwrap();
            assert_eq!(selected.text, "Tide");
            (gaps, lines, last_advances, choice, rect.width)
        };
        let mut spaced = run(15);
        let mut baseline = run(0);
        let ((base_letter, base_space), base_lines, base_last, before, base_width) =
            compare(&baseline);
        let ((wide_letter, narrow_space), expanded_lines, expanded_last, after, expanded_width) =
            compare(&spaced);
        assert_eq!(base_lines, expanded_lines);
        assert_eq!(base_last, expanded_last);
        assert_eq!(before, after);
        assert!(wide_letter > base_letter && wide_letter - base_letter <= 5.0);
        assert!(narrow_space < base_space && expanded_width > base_width);
        assert_ne!(baseline.capture(0).unwrap(), spaced.capture(0).unwrap());
        assert!(can_expand_word_atom("fí"));
        assert!(!can_expand_word_atom("ن") && !can_expand_word_atom("天"));
    }

    #[test]
    fn fractional_leading_extending_beyond_the_last_page_restores_the_last_visible_line() {
        let path = crate::test_fixture("field-notes-epub3.epub");
        let fonts = [crate::test_fixture("fonts/NotoSans-Regular.ttf")];
        let markup = "<html><body><p>First line.<br/>Second line.<br/>Third line.<br/><span id='last'>Fourth line.</span></p></body></html>";
        let settings = Settings {
            width: 280,
            height: 240,
            margin: 0,
            font_size: 25.,
            line_height: 1.8,
            ..Settings::default()
        };
        let mut probe = crate::Probe::from_book_content(
            Book::open(&path).unwrap(),
            crate::Engine::Parley,
            &fonts,
            settings,
            0,
            Some(markup.into()),
        )
        .unwrap();
        let crate::Renderer::Parley(chapter) = &probe.renderer else {
            unreachable!()
        };
        let paint_end = chapter.last_paint_bottom(&probe.source);
        let nominal_end = chapter.paragraphs.last().unwrap().bottom;
        let height = paint_end.ceil();
        assert!(height < nominal_end);
        let mut pages = crate::Pagination::new(&probe.lines, height, nominal_end).unwrap();
        assert_eq!(pages.len(), 2);
        pages.trim_unpainted_tail(paint_end);
        assert_eq!(pages.len(), 1);
        probe.pages = pages;
        assert_eq!(probe.page_for(&probe.fragment("last").unwrap()), Some(0));
        assert!(probe.capture(0).unwrap().iter().any(|&gray| gray < 180));
    }

    #[test]
    fn trailing_shaded_breaks_remain_visible() {
        let path = crate::test_fixture("field-notes-epub3.epub");
        let fonts = [crate::test_fixture("fonts/NotoSans-Regular.ttf")];
        let settings = Settings {
            width: 240,
            height: 200,
            font_size: 22.,
            margin: 10,
            ..Settings::default()
        };
        let markup = format!(
            "<html><body><p style='background-color:#aaa'>Start.{}<span id='end'/></p></body></html>",
            "<br/>".repeat(17)
        );
        let mut probe = crate::Probe::from_book_content(
            Book::open(&path).unwrap(),
            crate::Engine::Parley,
            &fonts,
            settings,
            0,
            Some(markup),
        )
        .unwrap();
        let last = probe.page_count() - 1;
        assert!(last > 0);
        assert!(probe.capture(last).unwrap().iter().any(|&gray| gray < 220));
    }

    #[test]
    fn text_contrast_darkens_glyphs_without_reflowing_the_page() {
        let book = crate::test_fixture("long-chapter.epub");
        let fonts = [crate::test_fixture("fonts/Silkscreen-Regular.ttf")];
        let settings = Settings::default();
        let mut normal =
            crate::Probe::open(&book, crate::Engine::Parley, &fonts, settings, 0).unwrap();
        let mut darker = crate::Probe::open(
            &book,
            crate::Engine::Parley,
            &fonts,
            Settings {
                text_contrast: true,
                ..settings
            },
            0,
        )
        .unwrap();
        assert_eq!(normal.page_count(), darker.page_count());
        assert_eq!(normal.page_anchor(0), darker.page_anchor(0));
        let normal = normal.capture(0).unwrap();
        let darker = darker.capture(0).unwrap();
        assert!(darker.iter().zip(&normal).all(|(new, old)| new <= old));
        assert!(darker.iter().zip(&normal).any(|(new, old)| new < old));
    }

    #[test]
    fn new_spacing_presets_change_text_advances_with_the_same_source_offsets() {
        let source =
            Source::parse("<html><body><p>Two words for spacing.</p></body></html>").unwrap();
        let mut book = Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
        let href = book.chapters[0].href.clone();
        let mut fonts =
            crate::font_context(&[crate::test_fixture("fonts/Silkscreen-Regular.ttf")]).unwrap();
        let styles =
            BookStyle::load(&mut book, &href, &source, &mut fonts).compute(&source.elements);
        let mut context = LayoutContext::new();
        let mut sample = |settings| {
            let (layout, _) = layout_paragraph(
                &mut context,
                &mut fonts,
                &source.blocks[0],
                1100,
                settings,
                &styles,
            );
            let line = layout.get(0).unwrap();
            (line.metrics().advance, line.text_range())
        };
        let settings = Settings::default();
        let (normal, source_bytes) = sample(settings);
        for wider in [
            Settings {
                word_spacing: 8.0,
                ..settings
            },
            Settings {
                letter_spacing: 2.0,
                ..settings
            },
        ] {
            let (advance, bytes) = sample(wider);
            assert!(advance > normal);
            assert_eq!(bytes, source_bytes);
        }
    }

    #[test]
    #[ignore = "CREngine word-boundary collision pin at letter-spacing -10px; no CRE pixel parity (2026-12-14 reset)"]
    fn one_to_one_text_transform_keeps_source_node_collision_correction() {
        let source = Source::parse(
            "<html><body><p style=\"font-family:'Noto Serif';font-size:24px;letter-spacing:-10px\"><span style=\"text-transform:uppercase\">a</span><span style=\"text-transform:uppercase\">Tower</span></p></body></html>",
        )
        .unwrap();
        let block = &source.blocks[0];
        assert_eq!(block.text, "aTower");
        assert_eq!(block.text_node_ranges, vec![0..1, 1..6]);

        let mut book = Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
        let href = book.chapters[0].href.clone();
        let mut fonts =
            crate::font_context(&[crate::test_fixture("fonts/NotoSerif-Regular.ttf")]).unwrap();
        let styles =
            BookStyle::load(&mut book, &href, &source, &mut fonts).compute(&source.elements);
        let settings = Settings {
            width: 500,
            height: 800,
            margin: 20,
            font_size: 24.0,
            ..Settings::default()
        };

        let mut corrected_context = LayoutContext::new();
        let (corrected, _) = layout_paragraph(
            &mut corrected_context,
            &mut fonts,
            block,
            460,
            settings,
            &styles,
        );

        // Measure the same transformed text with source-node correction
        // disabled. The canonical byte range must stay intact in both paths.
        let indent = LineIndent::resolve(&styles[block.element], 460, 460, settings.font_size, 0);
        let mut source_only = LayoutBlock::identity(block);
        source_only.source_text_node_ranges = None;
        let mut uncorrected_context = LayoutContext::new();
        let (uncorrected, _) = layout_with_images(
            &mut uncorrected_context,
            &mut fonts,
            &source_only,
            460 - indent.common,
            settings,
            &styles,
            &[],
            indent,
            &crate::user_hyphenation::Rules::default(),
            None,
        );

        let corrected_line = corrected.get(0).unwrap();
        let uncorrected_line = uncorrected.get(0).unwrap();
        assert_eq!(corrected_line.text_range(), 0..6);
        assert_eq!(uncorrected_line.text_range(), 0..6);
        assert!(corrected_line.metrics().advance > uncorrected_line.metrics().advance);
    }

    #[test]
    #[ignore = "CREngine word-boundary collision pin at letter-spacing -10px; no CRE pixel parity (2026-12-14 reset)"]
    fn expanding_uppercase_transform_maps_mixed_style_source_boundaries() {
        let source = Source::parse(
            "<html><body><p style=\"font-family:'Noto Serif';font-size:24px;letter-spacing:-10px;text-transform:uppercase\"><span>a</span><span style=\"font-weight:bold\">ﬁ</span></p></body></html>",
        )
        .unwrap();
        let block = &source.blocks[0];
        assert_eq!(block.text, "aﬁ");
        assert_eq!(block.text_node_ranges, vec![0..1, 1..4]);

        let mut book = Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
        let href = book.chapters[0].href.clone();
        let mut fonts =
            crate::font_context(&[crate::test_fixture("fonts/NotoSerif-Regular.ttf")]).unwrap();
        let styles =
            BookStyle::load(&mut book, &href, &source, &mut fonts).compute(&source.elements);
        let automatic = crate::user_hyphenation::Opportunities {
            breaks: vec![4],
            ..Default::default()
        };
        let expanded =
            bounded_expanded_case(&LayoutBlock::identity(block), &styles, &automatic).unwrap();
        assert_eq!(expanded.text, "AFI");
        assert_eq!(expanded.source_text_node_ranges, vec![0..1, 1..3]);
        assert_eq!(expanded.styled_text_ranges, vec![0..1, 1..3]);
        assert_eq!(expanded.automatic_breaks, vec![3]);
        let settings = Settings {
            width: 500,
            height: 800,
            margin: 20,
            font_size: 24.0,
            ..Settings::default()
        };

        let mut corrected_context = LayoutContext::new();
        let (corrected, _) = layout_paragraph(
            &mut corrected_context,
            &mut fonts,
            block,
            460,
            settings,
            &styles,
        );

        // A single source node keeps the same expanded "AFI" layout and
        // retains the bold second run while removing the inter-node boundary.
        let one_node = [0..block.text.len()];
        let mut source_only = LayoutBlock::identity(block);
        source_only.source_text_node_ranges = Some(&one_node);
        let indent = LineIndent::resolve(&styles[block.element], 460, 460, settings.font_size, 0);
        let mut uncorrected_context = LayoutContext::new();
        let (uncorrected, _) = layout_with_images(
            &mut uncorrected_context,
            &mut fonts,
            &source_only,
            460 - indent.common,
            settings,
            &styles,
            &[],
            indent,
            &crate::user_hyphenation::Rules::default(),
            None,
        );

        let corrected_line = corrected.get(0).unwrap();
        let uncorrected_line = uncorrected.get(0).unwrap();
        assert_eq!(corrected_line.text_range(), 0..3);
        assert_eq!(uncorrected_line.text_range(), 0..3);
        assert!(corrected_line.metrics().advance > uncorrected_line.metrics().advance);
    }

    #[test]
    #[ignore = "CREngine word-boundary collision pin at letter-spacing -10px; no CRE pixel parity (2026-12-14 reset)"]
    fn expanding_lowercase_transform_maps_source_node_collision_boundaries() {
        let source = Source::parse(
            "<html><body><p style=\"font-family:'Noto Serif';font-size:24px;letter-spacing:-10px;text-transform:lowercase\">A<!-- separate text node -->İ</p></body></html>",
        )
        .unwrap();
        let block = &source.blocks[0];
        assert_eq!(block.text, "Aİ");
        assert_eq!(block.text_node_ranges, vec![0..1, 1..3]);

        let mut book = Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
        let href = book.chapters[0].href.clone();
        let mut fonts =
            crate::font_context(&[crate::test_fixture("fonts/NotoSerif-Regular.ttf")]).unwrap();
        let styles =
            BookStyle::load(&mut book, &href, &source, &mut fonts).compute(&source.elements);
        let expanded = bounded_expanded_case(
            &LayoutBlock::identity(block),
            &styles,
            &crate::user_hyphenation::Opportunities::default(),
        )
        .unwrap();
        assert_eq!(expanded.text, "ai\u{307}");
        assert_eq!(expanded.source_text_node_ranges, vec![0..1, 1..4]);
        let settings = Settings {
            width: 500,
            height: 800,
            margin: 20,
            font_size: 24.0,
            ..Settings::default()
        };

        let mut corrected_context = LayoutContext::new();
        let (corrected, _) = layout_paragraph(
            &mut corrected_context,
            &mut fonts,
            block,
            460,
            settings,
            &styles,
        );

        // The merged source node keeps the same expanded "ai\u{307}" layout
        // while removing the text-node boundary that triggers correction.
        let one_node = [0..block.text.len()];
        let mut source_only = LayoutBlock::identity(block);
        source_only.source_text_node_ranges = Some(&one_node);
        let indent = LineIndent::resolve(&styles[block.element], 460, 460, settings.font_size, 0);
        let mut uncorrected_context = LayoutContext::new();
        let (uncorrected, _) = layout_with_images(
            &mut uncorrected_context,
            &mut fonts,
            &source_only,
            460 - indent.common,
            settings,
            &styles,
            &[],
            indent,
            &crate::user_hyphenation::Rules::default(),
            None,
        );

        let corrected_line = corrected.get(0).unwrap();
        let uncorrected_line = uncorrected.get(0).unwrap();
        assert_eq!(corrected_line.text_range(), 0..4);
        assert_eq!(uncorrected_line.text_range(), 0..4);
        assert!(corrected_line.metrics().advance > uncorrected_line.metrics().advance);
    }

    #[test]
    #[ignore = "CREngine word-boundary collision pin at letter-spacing -10px; no CRE pixel parity (2026-12-14 reset)"]
    fn expanding_capitalize_transform_maps_source_node_collision_boundaries() {
        let source = Source::parse(
            "<html><body><p style=\"font-family:'Noto Serif';font-size:24px;letter-spacing:-10px;text-transform:capitalize\">ß<!-- separate text node -->eta</p></body></html>",
        )
        .unwrap();
        let block = &source.blocks[0];
        assert_eq!(block.text, "ßeta");
        assert_eq!(block.text_node_ranges, vec![0..2, 2..5]);

        let mut book = Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
        let href = book.chapters[0].href.clone();
        let mut fonts =
            crate::font_context(&[crate::test_fixture("fonts/NotoSerif-Regular.ttf")]).unwrap();
        let styles =
            BookStyle::load(&mut book, &href, &source, &mut fonts).compute(&source.elements);
        let expanded = bounded_expanded_case(
            &LayoutBlock::identity(block),
            &styles,
            &crate::user_hyphenation::Opportunities::default(),
        )
        .unwrap();
        assert_eq!(expanded.text, "SSeta");
        assert_eq!(expanded.source_text_node_ranges, vec![0..2, 2..5]);
        let settings = Settings {
            width: 500,
            height: 800,
            margin: 20,
            font_size: 24.0,
            ..Settings::default()
        };

        let mut corrected_context = LayoutContext::new();
        let (corrected, _) = layout_paragraph(
            &mut corrected_context,
            &mut fonts,
            block,
            460,
            settings,
            &styles,
        );

        // The merged source node keeps the same expanded "SSeta" layout while
        // removing the text-node boundary inside the first word.
        let one_node = [0..block.text.len()];
        let mut source_only = LayoutBlock::identity(block);
        source_only.source_text_node_ranges = Some(&one_node);
        let indent = LineIndent::resolve(&styles[block.element], 460, 460, settings.font_size, 0);
        let mut uncorrected_context = LayoutContext::new();
        let (uncorrected, _) = layout_with_images(
            &mut uncorrected_context,
            &mut fonts,
            &source_only,
            460 - indent.common,
            settings,
            &styles,
            &[],
            indent,
            &crate::user_hyphenation::Rules::default(),
            None,
        );

        let corrected_line = corrected.get(0).unwrap();
        let uncorrected_line = uncorrected.get(0).unwrap();
        assert_eq!(corrected_line.text_range(), 0..5);
        assert_eq!(uncorrected_line.text_range(), 0..5);
        assert!(corrected_line.metrics().advance > uncorrected_line.metrics().advance);
    }

    #[test]
    fn dictionary_break_paints_both_the_last_letter_and_hyphen_and_preserves_anchors() {
        use skrifa::{FontRef, MetadataProvider as _};

        let book = crate::test_fixture("english-hyphenation.epub");
        let fonts = [crate::test_fixture("fonts/NotoSans-Regular.ttf")];
        let open = |automatic_hyphenation, width| {
            Probe::open(
                &book,
                Engine::Parley,
                &fonts,
                Settings {
                    width,
                    height: 480,
                    margin: 15,
                    font_size: 26.0,
                    automatic_hyphenation,
                    ..Settings::default()
                },
                0,
            )
            .unwrap()
        };
        let inspect = |probe: &Probe, word: &crate::Anchor| {
            let Renderer::Parley(engine) = &probe.renderer else {
                unreachable!()
            };
            let paragraph = engine
                .paragraphs
                .iter()
                .find(|p| p.key == word.block)
                .unwrap();
            let mut spans = Vec::new();
            for line in paragraph.layout.lines() {
                let end = line.text_range().end;
                let mut glyphs = Vec::new();
                for item in line.items() {
                    let PositionedLayoutItem::GlyphRun(run) = item else {
                        continue;
                    };
                    let font = run.run().font();
                    let face = FontRef::from_index(font.data.data(), font.index).unwrap();
                    let map = face.charmap();
                    let hyphen = map.map('‐').or_else(|| map.map('-')).unwrap().to_u32();
                    let preceding = match end.checked_sub(word.offset) {
                        Some(2) => 'y',
                        Some(7) => 'a',
                        _ => 'n',
                    };
                    let expected = map.map(preceding).unwrap().to_u32();
                    glyphs.extend(
                        run.positioned_glyphs()
                            .map(|g| (g.id == expected, g.id == hyphen)),
                    );
                }
                if [word.offset + 2, word.offset + 6, word.offset + 7].contains(&end) {
                    assert!(line.metrics().advance <= probe.settings.text_width() as f32 + 0.1);
                    assert!(
                        glyphs.len() >= 2 && glyphs[glyphs.len() - 2].0 && glyphs.last().unwrap().1
                    );
                    spans.push(end);
                }
            }
            spans
        };
        let mut auto = open(true, 234);
        let mut authored = open(false, 234);
        let start = auto.matches("hyphenation").remove(0);
        let end = crate::Anchor {
            raw_caret: None,
            offset: start.offset + "hyphenation".len(),
            ..start.clone()
        };
        assert!(!inspect(&auto, &start).is_empty());
        assert!(inspect(&authored, &start).is_empty());
        assert_ne!(auto.capture(0).unwrap(), authored.capture(0).unwrap());
        let wide = open(true, 720);
        assert!(inspect(&wide, &start).is_empty());
        let saved = serde_json::to_vec(&start).unwrap();
        for probe in [&auto, &authored, &wide] {
            assert_eq!(probe.coverage().0, probe.coverage().1);
            assert_eq!(probe.matches("hyphenation")[0], start);
            let page = probe
                .page_for(&serde_json::from_slice(&saved).unwrap())
                .unwrap();
            let selection = probe.select_range(&start, &end).unwrap();
            assert_eq!(selection.text, "hyphenation");
            let rects = probe.selection_rects(page, &selection);
            assert!(!rects.is_empty());
            for rect in rects {
                let hit = probe
                    .word_at(
                        page,
                        (rect.x + rect.width / 2) as f32,
                        (rect.y + rect.height / 2) as f32,
                    )
                    .unwrap();
                assert_eq!(hit, selection);
            }
        }
    }

    #[test]
    fn publisher_soft_hyphens_respect_inherited_and_inline_policy() {
        use skrifa::{FontRef, MetadataProvider as _};

        let source = Source::parse(
            r#"<html><head><style>.disabled { hyphens: none; }</style></head><body>
                <p>Lead interna&#173;tional travel.</p>
                <section class="disabled">
                <p>Lead interna&#173;tional travel.</p>
                <p>Lead <span style="hyphens: manual">interna&#173;tional</span> travel.</p>
                </section></body></html>"#,
        )
        .unwrap();
        let mut book = Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
        let href = book.chapters[0].href.clone();
        let fonts = [crate::test_fixture("fonts/Silkscreen-Regular.ttf")];
        let mut fonts = crate::font_context(&fonts).unwrap();
        let styles =
            BookStyle::load(&mut book, &href, &source, &mut fonts).compute(&source.elements);
        let mut context = LayoutContext::new();
        let settings = Settings {
            font_size: 24.0,
            ..Settings::default()
        };
        let mut first_line_hyphen = |index: usize, width, disable_soft_hyphens| {
            let block = &source.blocks[index];
            let settings = Settings {
                disable_soft_hyphens,
                ..settings
            };
            let (layout, _) =
                layout_paragraph(&mut context, &mut fonts, block, width, settings, &styles);
            let line = layout.get(0).unwrap();
            let end = line.text_range().end;
            let painted = line.items().any(|item| {
                let PositionedLayoutItem::GlyphRun(run) = item else {
                    return false;
                };
                let font = run.run().font();
                let face = FontRef::from_index(font.data.data(), font.index).unwrap();
                let hyphen = face
                    .charmap()
                    .map('\u{2010}')
                    .or_else(|| face.charmap().map('-'))
                    .unwrap();
                run.positioned_glyphs()
                    .any(|glyph| glyph.id == hyphen.to_u32())
            });
            (end, painted)
        };
        let expected = ("Lead interna\u{ad}".len(), true);
        assert!((60..275).any(|width| {
            first_line_hyphen(0, width, false) == expected
                && !first_line_hyphen(1, width, false).1
                && first_line_hyphen(2, width, false) == expected
                && !first_line_hyphen(0, width, true).1
        }));
        for block in source.blocks {
            assert_eq!(block.text, "Lead interna\u{ad}tional travel.");
        }
    }
    use crate::{Engine, Probe, Renderer};
    use std::fs::{self, File, OpenOptions};
    use std::io::{Read, Write};
    use std::path::PathBuf;

    struct TemporaryEpub(PathBuf);

    impl Drop for TemporaryEpub {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }

    #[test]
    fn publisher_language_changes_line_breaks_without_changing_source_offsets() {
        let source = Source::parse(
            r#"<html lang="en"><body>
            <p>Lead 文〜文.</p>
            <p xml:lang="ja">Lead 文〜文.</p>
            <p>Lead <span xml:lang="zh-Hant">文〜文</span>.</p>
            <p xml:lang="ja">Lead <span lang="">文〜文</span>.</p>
            <p dir="ltr">سلام 12</p><p dir="rtl">سلام 12</p>
        </body></html>"#,
        )
        .unwrap();
        let fixture = crate::test_fixture("field-notes-epub3.epub");
        let mut book = Book::open(&fixture).unwrap();
        let href = book.chapters[0].href.clone();
        let fonts = [crate::test_fixture("fonts/Silkscreen-Regular.ttf")];
        let mut fonts = crate::font_context(&fonts).unwrap();
        let styles =
            BookStyle::load(&mut book, &href, &source, &mut fonts).compute(&source.elements);
        let mut context = LayoutContext::new();
        let settings = Settings {
            font_size: 24.0,
            ..Settings::default()
        };
        let expected = "Lead 文".len();
        let witness = (20..160).find(|&width| {
            let first_line_end =
                |context: &mut LayoutContext<PaintBrush>, fonts: &mut FontContext, block: usize| {
                    let (layout, _) = layout_paragraph(
                        context,
                        fonts,
                        &source.blocks[block],
                        width,
                        settings,
                        &styles,
                    );
                    let first = layout.get(0).unwrap().text_range();
                    assert!(source.blocks[block].text.is_char_boundary(first.end));
                    first.end
                };
            let english = first_line_end(&mut context, &mut fonts, 0);
            english < expected
                && first_line_end(&mut context, &mut fonts, 1) == expected
                && first_line_end(&mut context, &mut fonts, 2) == expected
                // An empty tag is ignored, as in CREngine: Japanese still applies.
                && first_line_end(&mut context, &mut fonts, 3) == expected
        });
        assert!(
            witness.is_some(),
            "An inherited or inline CJK locale must permit a break before the wave dash"
        );
        for block in source.blocks.iter().take(4) {
            assert_eq!(block.text, "Lead 文〜文.");
        }
        let layout =
            |context: &mut LayoutContext<PaintBrush>, fonts: &mut FontContext, block: usize| {
                layout_paragraph(
                    context,
                    fonts,
                    &source.blocks[block],
                    300,
                    settings,
                    &styles,
                )
                .0
            };
        assert!(!layout(&mut context, &mut fonts, 4).is_rtl());
        assert!(layout(&mut context, &mut fonts, 5).is_rtl());
    }

    #[test]
    fn publisher_break_rules_change_wrapping_without_moving_source_anchors() {
        let source = Source::parse(
            r#"<html lang="ja"><head><style>
                .strict { line-break: strict }
                .split { word-break: break-all }
            </style></head><body>
                <p>Lead 文〜文.</p>
                <section class="strict">
                    <p>Lead 文〜文.</p>
                    <p>Lead <span style="line-break: auto">文<span id="anchor">〜</span>文</span>.</p>
                </section>
                <p>Lead abcdefghi.</p>
                <p class="split">Lead abcdefghi.</p>
            </body></html>"#,
        )
        .unwrap();
        let mut book = Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
        let href = book.chapters[0].href.clone();
        let fonts = [crate::test_fixture("fonts/Silkscreen-Regular.ttf")];
        let mut fonts = crate::font_context(&fonts).unwrap();
        let styles =
            BookStyle::load(&mut book, &href, &source, &mut fonts).compute(&source.elements);
        let mut context = LayoutContext::new();
        let settings = Settings {
            font_size: 24.0,
            ..Settings::default()
        };
        let mut first_line_end = |block: usize, width| {
            let block = &source.blocks[block];
            let (layout, _) =
                layout_paragraph(&mut context, &mut fonts, block, width, settings, &styles);
            let end = layout.get(0).unwrap().text_range().end;
            assert!(block.text.is_char_boundary(end));
            end
        };
        let (block, anchor) = source.fragments["anchor"];
        assert_eq!(block, source.blocks[2].key);
        assert_eq!(anchor, "Lead 文".len());
        assert_eq!(&source.blocks[2].text[anchor..], "〜文.");
        assert!(
            (20..160).any(|width| {
                first_line_end(0, width) == anchor
                    && first_line_end(1, width) < anchor
                    && first_line_end(2, width) == anchor
            }),
            "Inherited strict wrapping should suppress the Japanese punctuation break that inline auto restores"
        );
        assert!(
            (40..160).any(|width| {
                first_line_end(3, width) == "Lead ".len()
                    && first_line_end(4, width) > "Lead a".len()
                    && first_line_end(4, width) < "Lead abcdefghi.".len()
            }),
            "Publisher break-all should fill the line with part of the next word"
        );
    }

    #[test]
    fn rasterizes_ruby_above_the_base_and_reopens_legacy_selections() {
        let path = std::env::temp_dir().join(format!("reader-ruby-{}.epub", std::process::id()));
        let file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&path)
            .unwrap();
        let publication = TemporaryEpub(path);
        let original = File::open(crate::test_fixture("field-notes-epub3.epub")).unwrap();
        let mut archive = zip::ZipArchive::new(original).unwrap();
        let mut changed = zip::ZipWriter::new(file);
        let chapter = r#"<html xmlns="http://www.w3.org/1999/xhtml"><head><title>Ruby</title></head><body>
            <div><span id="wrapper" style="background-color:#d8d8d8;padding:2px"><p id="sentence" style="display:inline">Before <ruby>DAYLIGHT<rp>(</rp><rt>day</rt><rp>)</rp></ruby> <span id="after">after</span>.</p></span><p style="display:inline">Following.</p></div>
            </body></html>"#;
        for index in 0..archive.len() {
            let entry = archive.by_index(index).unwrap();
            if entry.name() == "EPUB/chapters/shore.xhtml" {
                changed
                    .start_file(entry.name(), zip::write::SimpleFileOptions::default())
                    .unwrap();
                changed.write_all(chapter.as_bytes()).unwrap();
            } else {
                changed.raw_copy_file(entry).unwrap();
            }
        }
        changed.finish().unwrap();

        let fonts = [crate::test_fixture("fonts/Silkscreen-Regular.ttf")];
        let settings = Settings {
            width: 440,
            height: 416,
            margin: 36,
            font_size: 24.0,
            ..Settings::default()
        };
        let mut probe = Probe::open(&publication.0, Engine::Parley, &fonts, settings, 0).unwrap();
        let modern_after = probe.fragment("after").unwrap();
        let mut old_after = modern_after.clone();
        old_after.revision = crate::revision(chapter);
        old_after.offset = "Before DAYLIGHT(day) ".len();
        let mut old_end = old_after.clone();
        old_end.offset += "after".len();
        let former = crate::selection::TextSelection {
            start: old_after,
            end: old_end,
            text: "after".into(),
        };
        let saved = serde_json::to_vec(&former).unwrap();
        assert_eq!(probe.source.blocks[0].text, "Before DAYLIGHT after.");
        assert!(probe.matches("(day)").is_empty());
        let Renderer::Parley(layout) = &probe.renderer else {
            unreachable!()
        };
        let paragraph = &layout.paragraphs[0];
        let overlay = &paragraph.ruby[0];
        assert_eq!(overlay.background, Some(216));
        let base = paragraph.layout.get(overlay.line).unwrap();
        assert!(overlay.bottom < base.metrics().content_block_min_coord);
        let (left, right) = (
            settings.margin as usize + overlay.x.floor() as usize,
            settings.margin as usize + (overlay.x + overlay.layout.width()).ceil() as usize,
        );
        let page = probe.pages.page(paragraph.y + overlay.top);
        let range = probe.pages.range(page).unwrap();
        let (top, bottom) = (
            settings.margin as usize + (paragraph.y + overlay.top - range.start).floor() as usize,
            settings.margin as usize + (paragraph.y + overlay.bottom - range.start).ceil() as usize,
        );
        let pixels = probe.capture(page).unwrap();
        assert!((top..bottom).any(|row| {
            pixels[row * settings.width as usize + left..row * settings.width as usize + right]
                .iter()
                .any(|&pixel| pixel < 180)
        }));
        assert!((top..bottom).any(|row| {
            pixels[row * settings.width as usize + left..row * settings.width as usize + right]
                .contains(&216)
        }));

        let settings = Settings {
            font_size: 30.0,
            ..settings
        };
        let reopened = Probe::open(&publication.0, Engine::Parley, &fonts, settings, 0).unwrap();
        let saved: crate::selection::TextSelection = serde_json::from_slice(&saved).unwrap();
        let projected = reopened.select_range(&saved.start, &saved.end).unwrap();
        assert_eq!(projected.text, "after");
        assert_eq!(projected.start, modern_after);
        let page = reopened.page_for(&saved.start).unwrap();
        assert_eq!(Some(page), reopened.page_for(&modern_after));
        assert!(!reopened.selection_rects(page, &saved).is_empty());
    }

    fn replace_opening(name: &str, chapter: &str) -> TemporaryEpub {
        let original = File::open(crate::test_fixture("field-notes-epub3.epub")).unwrap();
        let mut archive = zip::ZipArchive::new(original).unwrap();
        let target = TemporaryEpub(
            std::env::temp_dir().join(format!("reader-{name}-{}.epub", std::process::id())),
        );
        let mut changed = zip::ZipWriter::new(File::create(&target.0).unwrap());
        for index in 0..archive.len() {
            let entry = archive.by_index(index).unwrap();
            if entry.name() == "EPUB/chapters/shore.xhtml" {
                let options = zip::write::SimpleFileOptions::default()
                    .compression_method(entry.compression());
                changed.start_file(entry.name(), options).unwrap();
                changed.write_all(chapter.as_bytes()).unwrap();
            } else {
                changed.raw_copy_file(entry).unwrap();
            }
        }
        changed.finish().unwrap();
        target
    }

    #[test]
    fn publisher_image_maxima_keep_landscapes_inline_positions_and_originals() {
        let book = replace_opening(
            "publisher-image-maxima",
            r##"<html xmlns="http://www.w3.org/1999/xhtml">
          <head><style>
            img.plate { width: 640px; height: auto; max-width: 50%; }
            img.detail { max-width: 25%; }
            img.mark { max-height: 0.5em; }
            svg { max-height: 45px; }
          </style></head><body><h1>Harbour field guide</h1>
          <p>Plate and detail</p>
          <p><img class="plate" src="../images/shore.png" alt="Shore plate"/></p>
          <p><img class="plate detail" src="../images/shore.png" alt="Shore detail"/></p>
          <p><span id="before">An inline</span> <img class="mark" src="../images/shore.png" alt="mark"/> <span id="after">mark stays within the sentence.</span></p>
          <p><svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 320 160"><rect x="3" y="3" width="314" height="154" fill="#eeeeee" stroke="#000000" stroke-width="6"/><path d="M0 158L110 30L180 125L250 70L320 148" fill="none" stroke="#121212" stroke-width="9"/></svg></p>
          <p id="passage">The trail continues below the figures.</p>
          </body></html>"##,
        );
        let original = fs::read(&book.0).unwrap();
        let fonts = [
            crate::test_fixture("fonts/NotoSans-Regular.ttf"),
            crate::test_fixture("fonts/NotoSans-Bold.ttf"),
        ];
        let settings = Settings {
            width: 640,
            height: 880,
            margin: 40,
            font_size: 40.0,
            ..Settings::default()
        };
        let open = |settings| Probe::open(&book.0, Engine::Parley, &fonts, settings, 0).unwrap();
        let dimensions = |probe: &Probe| {
            let Renderer::Parley(layout) = &probe.renderer else {
                unreachable!()
            };
            layout
                .illustrations
                .iter()
                .map(|image| image.display)
                .collect::<Vec<_>>()
        };
        let mut narrow = open(settings);
        assert_eq!(
            dimensions(&narrow),
            [(280, 187), (140, 93), (30, 20), (90, 45)]
        );
        let landscape = open(Settings {
            width: 880,
            height: 640,
            ..settings
        });
        assert_eq!(
            dimensions(&landscape),
            [(400, 267), (200, 133), (30, 20), (90, 45)]
        );
        let without_css = open(Settings {
            publisher_styles: false,
            ..settings
        });
        assert_eq!(&dimensions(&without_css)[..3], [(144, 96); 3]);

        let passage = narrow.fragment("passage").unwrap();
        assert_eq!(landscape.fragment("passage"), Some(passage.clone()));
        assert_eq!(without_css.fragment("passage"), Some(passage.clone()));
        assert!(landscape.page_for(&passage).is_some());
        let before = narrow.fragment("before").unwrap();
        let after = narrow.fragment("after").unwrap();
        let page = narrow.page_for(&after).unwrap();
        assert_eq!(narrow.page_for(&before), Some(page));
        let Renderer::Parley(layout) = &narrow.renderer else {
            unreachable!()
        };
        let (resource, cols, rows) = layout
            .visible_illustrations(narrow.pages.range(page).unwrap(), settings)
            .find(|(_, cols, rows)| cols.len() == 30 && rows.len() == 20)
            .unwrap();
        let first = |anchor: &crate::Anchor| {
            let mut end = anchor.clone();
            end.offset += 1;
            narrow.selection_rects(page, &narrow.select_range(anchor, &end).unwrap())[0]
        };
        assert!((first(&before).x as usize) < cols.start);
        assert!(first(&after).x as usize >= cols.end);
        assert_eq!(
            narrow.illustration_at(page, cols.start as f32 + 1.0, rows.start as f32 + 1.0),
            Some(resource)
        );
        assert_eq!(
            narrow
                .open_illustration(&book.0, resource)
                .unwrap()
                .page_size(),
            (144.0, 96.0)
        );
        assert!(
            narrow
                .capture(page)
                .unwrap()
                .iter()
                .any(|&pixel| pixel < 100)
        );
        assert_eq!(fs::read(&book.0).unwrap(), original);
        if let Some(folder) = std::env::var_os("READER_PUBLISHER_IMAGE_SCALE_CAPTURES") {
            let folder = PathBuf::from(folder);
            for (name, width, height) in [
                ("publisher-image-maxima.png", 1264, 1680),
                ("publisher-image-maxima-landscape.png", 1680, 1264),
            ] {
                let mut probe = open(Settings {
                    width,
                    height,
                    ..settings
                });
                let frame = probe.capture(0).unwrap();
                image::save_buffer(
                    folder.join(name),
                    &frame,
                    width,
                    height,
                    image::ColorType::L8,
                )
                .unwrap();
            }
        }
    }

    #[test]
    fn dpi_decodes_actual_archive_artwork_with_intrinsic_html_css_and_relative_sizes() {
        let markup = r#"<html><body style="font-size:150%">
          <p><img src="../images/shore.png"/></p>
          <p><img src="../images/shore.png" width="72" height="48"/></p>
          <p><img src="../images/shore.png" style="width:96px;height:auto"/></p>
          <p><img src="../images/shore.png" style="width:1in;height:auto"/></p>
          <p><img src="../images/shore.png" style="width:25%;height:auto"/></p>
          <p><img src="../images/shore.png" style="width:2em;height:auto"/></p>
          <p><img src="../images/shore.png" style="width:2rem;height:auto"/></p>
          <p id="location">The original text anchor follows the illustrations.</p>
          </body></html>"#;
        let book = replace_opening("dpi-images", markup);
        let original = std::fs::read(&book.0).unwrap();
        let fonts = [crate::test_fixture("fonts/NotoSans-Regular.ttf")];
        for dpi in crate::RENDER_DPI_PRESETS {
            let settings = Settings {
                render_dpi: dpi,
                ..Settings::default()
            };
            let mut probe = Probe::open(&book.0, Engine::Parley, &fonts, settings, 0).unwrap();
            let Renderer::Parley(layout) = &probe.renderer else {
                unreachable!()
            };
            let images = &layout.illustrations;
            assert_eq!(images.len(), 7);
            let scale = if dpi == 0 { 1. } else { f32::from(dpi) / 96. };
            let widths = [
                144. * scale,
                72. * scale,
                96. * scale,
                if dpi == 0 { 144. } else { 96. * scale },
                settings.text_width() as f32 / 4.,
                126.,
                84.,
            ];
            for (image, width) in images.iter().zip(widths) {
                assert_eq!(image.display.0, width.round() as u32, "DPI {dpi}");
                assert_eq!(
                    image.display.1,
                    (width * 2. / 3.).round() as u32,
                    "DPI {dpi}"
                );
                assert!(image.pixels.as_raw().iter().any(|v| *v < 128));
            }
            let anchor = probe.fragment("location").unwrap();
            let page = probe.page_for(&anchor).unwrap();
            assert!(probe.capture(page).unwrap().iter().any(|v| *v < 128));
        }
        assert_eq!(std::fs::read(&book.0).unwrap(), original);
    }

    #[test]
    fn composited_inline_svg_draws_an_archive_picture_in_its_transformed_viewport_and_opens_original()
     {
        let xhtml = r##"<html xmlns="http://www.w3.org/1999/xhtml" xmlns:xlink="http://www.w3.org/1999/xlink"><body>
            <p id="cover"><svg xmlns="http://www.w3.org/2000/svg" version="1.1" width="100%" height="100%" viewBox="0 0 144 96">
            <rect width="100%" height="96" fill="#111111"/><g transform="translate(36 24) scale(.5)">
            <image xlink:href="../images/shore.png" width="144" height="96"/></g>
            </svg></p></body></html>"##;
        let book = replace_opening("composited-artwork", xhtml);
        let fonts = [crate::test_fixture("fonts/Silkscreen-Regular.ttf")];
        let settings = Settings::default();
        let probe = Probe::open(&book.0, Engine::Parley, &fonts, settings, 0).unwrap();
        let Renderer::Parley(chapter) = &probe.renderer else {
            unreachable!()
        };
        let art = &chapter.illustrations[0];
        assert_eq!(art.pixels.dimensions(), (144, 96));
        assert_eq!(art.pixels.get_pixel(2, 2).0, [17]);
        assert!(art.pixels.get_pixel(42, 30).0[0] > 210);
        assert_eq!(art.pixels.get_pixel(134, 80).0, [17]);
        let bounded = art.path.as_deref().unwrap();
        assert!(bounded.starts_with("reader-inline-svg:"));
        let original = probe.open_illustration(&book.0, bounded).unwrap();
        assert_eq!(original.page_size(), (144.0, 96.0));
        assert_eq!(probe.page_for(&probe.fragment("cover").unwrap()), Some(0));
        let (x, y) = art.origin(0.0, &settings.text_columns());
        assert_eq!(
            probe.illustration_at(
                0,
                x as f32 + 1.0,
                y as f32 + settings.top_margin() as f32 + 1.0
            ),
            Some(bounded)
        );
        let mut source = Book::open(&book.0).unwrap();
        let blocked = xhtml.replace("../images/shore.png", "https://example.invalid/never.png");
        let src = Source::parse(&blocked).unwrap();
        assert!(
            svg_image::render_inline(
                &mut source,
                &probe.chapter,
                src.blocks[0].images[0].inline_svg.as_ref().unwrap(),
                144,
                96,
                MAX_IMAGE_PIXELS,
                None
            )
            .is_err()
        );
    }

    #[test]
    fn images_in_one_paragraph_have_independent_resume_anchors() {
        let image = r#"<img src="../images/shore.png" width="700" height="1100"/>"#;
        let book = replace_opening(
            "image-anchors",
            &format!("<html><body><p>{}</p></body></html>", image.repeat(3)),
        );
        let fonts = [crate::test_fixture("fonts/NotoSans-Regular.ttf")];
        let mut probe =
            Probe::open(&book.0, Engine::Parley, &fonts, Settings::default(), 0).unwrap();
        assert_eq!(probe.page_count(), 3);
        for page in 0..3 {
            let anchor = probe.page_anchor(page).unwrap();
            let bytes = serde_json::to_vec(&anchor).unwrap();
            let restored = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(probe.page_for(&restored), Some(page));
            assert!(probe.capture(page).unwrap().iter().any(|&v| v < 128));
            if page == 0 {
                assert!(!String::from_utf8(bytes).unwrap().contains("illustration"));
            } else {
                assert_eq!(anchor.illustration, Some(page));
            }
        }
    }

    #[test]
    fn a_small_cache_share_keeps_image_geometry_and_visible_pixels() {
        let path = crate::test_fixture("field-notes-epub3.epub");
        let mut book = Book::open(&path).unwrap();
        let href = book.chapters[0].href.clone();
        let source=Source::parse(r#"<html><body><p><img src="../images/shore.png" width="144" height="96"/></p></body></html>"#).unwrap();
        let image = &source.blocks[0].images[0];
        let sizing = ImageSizing {
            width: 1024,
            output_width: 1024,
            height: 1200,
            requested_width: Some(144.0),
            requested_height: Some(96.0),
            max_width: None,
            max_height: None,
            min_width: None,
            min_height: None,
            cross_axis_constraints: false,
            render_dpi: 96,
            box_constraints_valid: true,
            fit_box: false,
        };
        let (path, preview, display) = load_image(
            &mut book,
            &href,
            image,
            Settings::default(),
            sizing,
            16.0,
            None,
            100,
            None,
        )
        .unwrap();
        assert!(preview.as_raw().len() <= 100);
        assert_eq!(display, (144, 96));
        let art = Illustration {
            block: source.blocks[0].key,
            source_index: 0,
            mathml: false,
            display_math: false,
            painted: true,
            full_line: false,
            path: Some(path),
            link: None,
            label: String::new(),
            x: Some(0),
            y: 0.0,
            render_line: None,
            pixels: Arc::new(preview),
            display,
        };
        let mut page = vec![255; 150 * 100];
        art.draw(&mut page, &(0.0..100.0), 150, &(0..150));
        // The shore preview is light gray (about 193 to 245); the page must show it, not white.
        assert!(page.iter().any(|&v| v < 250));
        for (x, y) in [(0, 0), (52, 72), (143, 95)] {
            assert_eq!(
                page[y * 150 + x],
                art.pixels
                    .get_pixel(
                        x as u32 * art.pixels.width() / 144,
                        y as u32 * art.pixels.height() / 96
                    )
                    .0[0]
            );
        }
        assert!(page[96 * 150..].iter().all(|&v| v == 255));
    }

    #[test]
    fn list_column_width_is_part_of_the_shared_image_cache_key() {
        let artwork = r#"<img src="../images/shore.png" style="width:100%;height:auto"/>"#;
        let markup = format!(
            "<html><body><p>{artwork}</p><ol><li>{artwork}</li><li>{artwork}</li></ol></body></html>"
        );
        let book = replace_opening("list-image-cache", &markup);
        let fonts = [crate::test_fixture("fonts/NotoSans-Regular.ttf")];
        let probe = Probe::open(&book.0, Engine::Parley, &fonts, Settings::default(), 0).unwrap();
        let Renderer::Parley(chapter) = &probe.renderer else {
            unreachable!()
        };
        let [outer, first, second] = chapter.illustrations.as_slice() else {
            panic!()
        };
        assert!(outer.display.0 > first.display.0);
        assert_eq!(first.display, second.display);
        assert!(Arc::ptr_eq(&first.pixels, &second.pixels));
        assert!(!Arc::ptr_eq(&outer.pixels, &first.pixels));
        assert!(first.x.unwrap() > 0);
        assert_eq!(first.x, second.x);
        assert!(
            chapter
                .illustrations
                .iter()
                .all(|image| image.path.is_some())
        );
    }

    #[test]
    fn repeated_image_heavy_spine_shares_pixels_and_keeps_text_after_the_graphics_limit() {
        let icon = r#"<img src="../images/shore.png" width="3" height="2"/>"#;
        let markup = format!(
            "<html><body><p>{}</p><p id='end'>Final field note.</p></body></html>",
            icon.repeat(MAX_IMAGE_BOXES + 3)
        );
        let book = replace_opening("image-heavy", &markup);
        let fonts = [crate::test_fixture("fonts/Silkscreen-Regular.ttf")];
        let mut probe =
            Probe::open(&book.0, Engine::Parley, &fonts, Settings::default(), 0).unwrap();
        let Renderer::Parley(chapter) = &probe.renderer else {
            unreachable!()
        };
        assert_eq!(chapter.illustrations.len(), MAX_IMAGE_BOXES);
        assert!(
            chapter
                .illustrations
                .iter()
                .all(|art| Arc::ptr_eq(&chapter.illustrations[0].pixels, &art.pixels))
        );
        assert!(chapter.illustrations.last().unwrap().path.is_some());
        let end = probe.fragment("end").unwrap();
        let last = probe.page_for(&end).unwrap();
        assert_eq!(last, probe.page_count() - 1);
        assert_eq!(probe.matches("Final field note.").as_slice(), [end]);
        assert!(probe.capture(last).unwrap().iter().any(|&p| p < 200));
    }

    #[test]
    fn inline_image_preserves_text_geometry_css_sizing_and_link_destinations_after_reflow() {
        let path = crate::test_fixture("signal-guide.epub");
        let fonts = [crate::test_fixture("fonts/Silkscreen-Regular.ttf")];
        let read = |settings| Probe::open(&path, Engine::Parley, &fonts, settings, 0).unwrap();
        let settings = Settings {
            width: 1000,
            height: 1280,
            font_size: 30.0,
            base_stylesheet: crate::BaseStylesheet::None,
            ..Settings::default()
        };
        let mut probe = read(settings);
        let marker = probe.matches("marker")[0].clone();
        let position = probe.matches("comes")[0].clone();
        let page = probe.page_for(&position).unwrap();
        assert_eq!(probe.coverage().0, probe.coverage().1);
        let Renderer::Parley(layout) = &probe.renderer else {
            unreachable!()
        };
        let (path_on_page, cols, rows) = layout
            .visible_illustrations(probe.pages.range(page).unwrap(), settings)
            .find(|(path, _, _)| path.ends_with("beacon.svg"))
            .unwrap();
        assert_eq!(path_on_page, "EPUB/images/beacon.svg");
        assert_eq!(cols.len(), 35);
        assert_eq!(rows.len(), 35);
        let x = (cols.start + cols.len() / 2) as f32;
        let y = (rows.start + rows.len() / 2) as f32;
        let target = probe.link_at(page, x, y).unwrap();
        assert_eq!(target.path, "EPUB/chapters/legend.xhtml");
        assert_eq!(target.fragment.as_deref(), Some("beacon"));
        assert!(
            probe
                .links_on_page(page)
                .iter()
                .any(|(label, dest)| label == "Beacon key" && dest == &target)
        );
        assert_eq!(probe.illustration_at(page, x, y), Some(path_on_page));
        assert_eq!(
            probe
                .open_illustration(&path, path_on_page)
                .unwrap()
                .page_size(),
            (96.0, 96.0)
        );
        let ink = probe.capture(page).unwrap();
        assert!(
            rows.clone()
                .flat_map(|y| (cols.clone()).map(move |x| y * settings.width as usize + x))
                .any(|i| ink[i] < 55)
        );
        let first = |probe: &Probe, start: &crate::Anchor| {
            let mut end = start.clone();
            end.offset += 1;
            probe.selection_rects(page, &probe.select_range(start, &end).unwrap())[0]
        };
        let prior = first(&probe, &marker);
        let after = first(&probe, &position);
        // A line break is valid on either side of the illustration; within
        // a line its horizontal order must follow the original sentence.
        assert!(prior.y < rows.start as i32 || prior.x < cols.start as i32);
        assert!(
            after.y >= rows.end as i32 || after.x >= cols.end as i32,
            "before={prior:?} after={after:?} image={cols:?},{rows:?}"
        );
        assert_ne!(prior, after);
        let enlarged = read(Settings {
            width: 560,
            font_size: 48.0,
            ..settings
        });
        let page = enlarged.page_for(&position).unwrap();
        let Renderer::Parley(layout) = &enlarged.renderer else {
            unreachable!()
        };
        let (_, cols, _) = layout
            .visible_illustrations(enlarged.pages.range(page).unwrap(), enlarged.settings)
            .find(|(path, _, _)| path.ends_with("beacon.svg"))
            .unwrap();
        assert_eq!(cols.len(), 55);
        let sketch = layout
            .illustrations
            .iter()
            .find(|i| i.path.as_deref() == Some("EPUB/images/shore.png"))
            .unwrap();
        assert_eq!(
            sketch.pixels.width(),
            (enlarged.settings.text_width() as f32 * 0.68).round() as u32
        );
    }

    #[test]
    fn opens_a_linked_svg_with_the_existing_illustration_target() {
        let path =
            std::env::temp_dir().join(format!("reader-linked-svg-{}.epub", std::process::id()));
        let file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&path)
            .unwrap();
        let publication = TemporaryEpub(path);
        let original = File::open(crate::test_fixture("field-notes-epub3.epub")).unwrap();
        let mut archive = zip::ZipArchive::new(original).unwrap();
        let mut changed = zip::ZipWriter::new(file);
        for index in 0..archive.len() {
            let mut entry = archive.by_index(index).unwrap();
            let name = entry.name().replace("shore.png", "shore.svg");
            let options =
                zip::write::SimpleFileOptions::default().compression_method(entry.compression());
            changed.start_file(&name, options).unwrap();
            match name.as_str() {
                "EPUB/images/shore.svg" => changed.write_all(br##"<svg xmlns="http://www.w3.org/2000/svg" width="80" height="40" viewBox="0 0 80 40">
                    <defs><linearGradient id="coast"><stop offset="0" stop-color="black"/><stop offset="1" stop-color="white"/></linearGradient></defs>
                    <rect width="80" height="40" fill="url(#coast)"/>
                </svg>"##).unwrap(),
                "EPUB/chapters/shore.xhtml" | "EPUB/package.opf" => {
                    let mut text = String::new();
                    entry.read_to_string(&mut text).unwrap();
                    let text = text.replace("shore.png", "shore.svg").replace("image/png", "image/svg+xml");
                    changed.write_all(text.as_bytes()).unwrap();
                }
                _ => { std::io::copy(&mut entry, &mut changed).unwrap(); }
            }
        }
        changed.finish().unwrap();

        let fonts = [crate::test_fixture("fonts/Silkscreen-Regular.ttf")];
        let probe = Probe::open(
            &publication.0,
            Engine::Parley,
            &fonts,
            Settings::default(),
            0,
        )
        .unwrap();
        let Renderer::Parley(layout) = &probe.renderer else {
            unreachable!()
        };
        let package = "EPUB/images/shore.svg";
        assert!(layout.has_illustration(package));
        let image = &layout.illustrations[0].pixels;
        // XHTML requests a width of 144px; CSS height:auto preserves the SVG aspect.
        assert_eq!(image.dimensions(), (144, 72));
        assert!(image.get_pixel(4, 4).0[0] < 32);
        assert!(image.get_pixel(140, 4).0[0] > 224);
        let original = probe.open_illustration(&publication.0, package).unwrap();
        assert_eq!(original.page_size(), (80.0, 40.0));
    }

    #[test]
    fn image_scaling_changes_raster_samples_without_changing_the_page_or_anchor() {
        let path = crate::test_fixture("field-notes-epub3.epub");
        let fonts = [crate::test_fixture("fonts/Silkscreen-Regular.ttf")];
        let settings = Settings {
            width: 180,
            height: 440,
            margin: 40,
            font_size: 20.0,
            ..Settings::default()
        };
        let make = |smooth_images| {
            Probe::open(
                &path,
                Engine::Parley,
                &fonts,
                Settings {
                    smooth_images,
                    ..settings
                },
                0,
            )
            .unwrap()
        };
        let smooth = make(true);
        let fast = make(false);
        let sample = |probe: &Probe| {
            let Renderer::Parley(layout) = &probe.renderer else {
                unreachable!()
            };
            layout.illustrations[0].pixels.clone()
        };
        let (smooth_image, fast_image) = (sample(&smooth), sample(&fast));
        assert_eq!(smooth_image.dimensions(), fast_image.dimensions());
        assert!(smooth_image.width() < 144);
        assert_ne!(smooth_image.as_raw(), fast_image.as_raw());
        let a = smooth.fragment("tide-b").unwrap();
        assert_eq!(smooth.page_for(&a), fast.page_for(&a));
        assert_eq!(smooth.page_count(), fast.page_count());
    }

    #[test]
    fn opens_full_local_illustration_at_its_drawn_page_and_scroll_coordinates() {
        let publication = crate::test_fixture("field-notes-epub3.epub");
        let fonts = [crate::test_fixture("fonts/Silkscreen-Regular.ttf")];
        let settings = Settings {
            width: 180,
            height: 440,
            margin: 30,
            font_size: 20.0,
            ..Settings::default()
        };
        let mut probe = Probe::open(&publication, Engine::Parley, &fonts, settings, 0).unwrap();
        let Renderer::Parley(layout) = &probe.renderer else {
            unreachable!()
        };
        let illustration = &layout.illustrations[0];
        let page = probe.pages.page(illustration.y);
        let range = probe.pages.range(page).unwrap();
        let (left, top) = illustration.origin(range.start, &settings.text_columns());
        let right = left + illustration.pixels.width() as usize;
        assert!(illustration.pixels.width() < 144);
        let (px, py, color) = illustration
            .pixels
            .enumerate_pixels()
            .find(|(_, _, color)| color[0] < 128)
            .unwrap();
        let (x, y) = (
            left + px as usize,
            (settings.margin as i32 + top + py as i32) as usize,
        );
        let color = color[0];
        let package = "EPUB/images/shore.png";
        assert_eq!(
            probe.illustration_at(page, x as f32, y as f32),
            Some(package)
        );
        assert!(
            probe
                .illustration_at(page, (left - 1) as f32, y as f32)
                .is_none()
        );
        assert!(
            probe
                .illustration_at(page, right as f32, y as f32)
                .is_none()
        );

        let scroll_start = illustration.y + 12.6;
        let scroll_range = scroll_start..scroll_start + settings.text_height() as f32;
        assert_eq!(
            probe.illustration_in(scroll_range.clone(), x as f32, settings.margin as f32),
            Some(package)
        );
        assert!(
            probe
                .illustration_in(scroll_range, x as f32, settings.margin as f32 - 0.5)
                .is_none()
        );
        let before = probe.fragment("tide-a").unwrap();
        let links = |probe: &Probe| {
            (0..probe.page_count())
                .flat_map(|page| probe.links_on_page(page))
                .collect::<Vec<_>>()
        };
        let before_links = links(&probe);
        assert!(
            before_links
                .iter()
                .any(|(_, destination)| destination.fragment.as_deref() == Some("tide-note"))
        );

        let original = probe.open_illustration(&publication, package).unwrap();
        assert_eq!(original.page_size(), (144.0, 96.0));
        assert!(
            probe
                .open_illustration(&publication, "EPUB/styles/reader.css")
                .is_err()
        );
        assert!(
            probe
                .open_illustration(&publication, "https://example.invalid/shore.png")
                .is_err()
        );
        assert_eq!(probe.fragment("tide-a"), Some(before));
        assert_eq!(links(&probe), before_links);
        assert_eq!(
            probe.capture(page).unwrap()[y * settings.width as usize + x],
            color
        );
    }

    #[test]
    fn a_missing_illustration_keeps_the_reading_placeholder_without_an_open_target() {
        let publication = crate::test_fixture("missing-image.epub");
        let fonts = [crate::test_fixture("fonts/Silkscreen-Regular.ttf")];
        let settings = Settings::default();
        let probe = Probe::open(&publication, Engine::Parley, &fonts, settings, 0).unwrap();
        let Renderer::Parley(layout) = &probe.renderer else {
            unreachable!()
        };
        let illustration = &layout.illustrations[0];
        let page = probe.pages.page(illustration.y);
        let range = probe.pages.range(page).unwrap();
        let (left, top) = illustration.origin(range.start, &settings.text_columns());
        assert_eq!(illustration.pixels.dimensions(), (64, 36));
        assert!(
            probe
                .illustration_at(
                    page,
                    (left + 10) as f32,
                    settings.margin as f32 + top as f32 + 10.0
                )
                .is_none()
        );
    }

    #[test]
    fn lays_out_scoped_font_sizes_without_changing_fragment_byte_positions() {
        let source = Source::parse(
            r#"<html><head><style>
                .chapter {font-size: 125%;}
                section.chapter .enlarged {font-size: 150%; font-weight: bold;}
            </style></head><body><section class="chapter">
                <p>Ordinary <span class="enlarged" id="anchor">Large</span> text.</p>
            </section></body></html>"#,
        )
        .unwrap();
        let mut book = Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
        let path = book.chapters[0].href.clone();
        let fonts = [crate::test_fixture("fonts/Silkscreen-Regular.ttf")];
        let mut fonts = crate::font_context(&fonts).unwrap();
        let styles = crate::book_style::BookStyle::load(&mut book, &path, &source, &mut fonts)
            .compute(&source.elements);
        let (block, anchor) = source.fragments["anchor"];
        let text = &source.blocks[0].text;
        assert_eq!(block, source.blocks[0].key);
        assert_eq!(&text[anchor..anchor + 5], "Large");

        for size in [32.0, 40.0] {
            let settings = Settings {
                width: 700,
                height: 600,
                margin: 40,
                font_size: size,
                ..Settings::default()
            };
            let (mut chapter, source_lines, height) = ParleyChapter::new(
                &mut book,
                &path,
                &source,
                fonts.clone(),
                settings,
                &styles,
                &crate::user_hyphenation::Rules::default(),
            )
            .unwrap();
            let glyph_runs: Vec<_> = chapter.paragraphs[0]
                .layout
                .lines()
                .flat_map(|line| line.items())
                .filter_map(|item| match item {
                    PositionedLayoutItem::GlyphRun(run) => {
                        Some((run.run().text_range(), run.run().font_size()))
                    }
                    _ => None,
                })
                .collect();
            assert!(
                glyph_runs
                    .iter()
                    .any(|(range, value)| range.contains(&anchor)
                        && (*value - size * 1.875).abs() < 0.001)
            );
            assert!(
                glyph_runs.iter().any(
                    |(range, value)| range.contains(&0) && (*value - size * 1.25).abs() < 0.001
                )
            );
            assert!(
                source_lines
                    .iter()
                    .any(|line| line.block == block && line.bytes.contains(&anchor))
            );
            assert!(
                chapter
                    .capture(0.0..height, settings)
                    .unwrap()
                    .iter()
                    .any(|&gray| gray < 128)
            );
        }
    }
}

#[cfg(test)]
mod decoration_tests;

#[cfg(test)]
mod inline_background_tests;

#[cfg(test)]
mod link_styles_tests;

#[cfg(test)]
mod inline_baseline_tests;

#[cfg(test)]
mod publisher_face_tests;

#[cfg(test)]
#[path = "parley_layout/word_expansion_cases.rs"]
mod word_expansion_cases;

#[cfg(test)]
mod cjk_width_tests;
#[cfg(test)]
mod pseudo_first_letter_tests;
#[cfg(test)]
mod pseudo_first_line_tests;
#[cfg(test)]
mod pseudo_generated_tests;
#[cfg(test)]
mod style_presets_tests;

#[cfg(test)]
mod table_presentation_tests;

#[cfg(test)]
mod publisher_padding_tests;

#[cfg(test)]
mod table_border_tests;
#[cfg(test)]
mod table_nowrap_tests;
#[cfg(test)]
mod math_layout_tests;
#[cfg(test)]
mod unstyled_table_tests;
#[cfg(test)]
mod vertical_padding_tests;

#[cfg(test)]
mod flow_tests;

#[cfg(test)]
mod image_style_tests;
#[cfg(test)]
mod media_line_tests;

#[cfg(test)]
#[path = "parley_layout/word_spacing_cases.rs"]
mod word_spacing_cases;

#[cfg(test)]
#[path = "parley_layout/kerning_mode_tests.rs"]
mod kerning_mode_tests;

#[cfg(test)]
mod column_fit_tests {
    use crate::{Engine, Probe, Settings, epub::Book};
    use skrifa::MetadataProvider;

    /// The rightmost positioned glyph advance past the paragraph's column, per line.
    fn overflows(align: &str) -> Vec<f32> {
        let sentence = "The river kept its own counsel as the boats went past the quiet town, \
                        and every evening the lamps came on one by one along the water. ";
        let mut body = String::new();
        for index in 0..12 {
            body.push_str(&format!("<p id=\"p{index}\">{}</p>", sentence.repeat(5)));
        }
        let text = format!(
            r#"<html xmlns="http://www.w3.org/1999/xhtml"><head><style>p {{ margin: 0; text-indent: 1em; text-align: {align} }}</style></head><body>{body}</body></html>"#
        );
        let settings = Settings {
            width: 1264,
            height: 1606,
            margin: 54,
            render_dpi: 96,
            font_size: 40.0,
            ..Settings::default()
        };
        let probe = Probe::from_book_content(
            Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap(),
            Engine::Parley,
            &[crate::test_fixture("fonts/NotoSerif-Regular.ttf")],
            settings,
            0,
            Some(text.into()),
        )
        .unwrap();
        let crate::Renderer::Parley(chapter) = &probe.renderer else {
            unreachable!()
        };
        let mut excess = Vec::new();
        for paragraph in &chapter.paragraphs {
            let width = paragraph.column.end - paragraph.column.start;
            for line in paragraph.layout.lines() {
                let mut right = 0.0f32;
                for item in line.items() {
                    if let parley::PositionedLayoutItem::GlyphRun(run) = item {
                        let font = run.run().font();
                        let space = skrifa::FontRef::from_index(font.data.as_ref(), font.index)
                            .ok()
                            .and_then(|face| face.charmap().map(' '))
                            .map(|glyph| glyph.to_u32());
                        // Painted positions, skipping spaces: they advance but leave no ink.
                        for glyph in run.positioned_glyphs() {
                            if Some(glyph.id as u32) != space {
                                right = right.max(glyph.x + glyph.advance);
                            }
                        }
                    }
                }
                excess.push(right - width);
            }
        }
        excess
    }

    #[test]
    fn positioned_glyph_advances_stay_within_half_pixel_of_the_column() {
        for align in ["left", "justify"] {
            let excess = overflows(align);
            assert!(excess.len() > 100, "{align}: the fixture fills many lines");
            let over: Vec<_> = excess.iter().filter(|&&px| px > 0.5).collect();
            assert!(
                over.is_empty(),
                "{align}: {} of {} line advances extend more than half a pixel past the column, worst {:?} px",
                over.len(),
                excess.len(),
                over.iter().copied().fold(0.0f32, |a, &b| a.max(b))
            );
        }
    }
}

/// Whether a run of `block` sits inside a floated inline element (not an
/// image) below the block itself.
fn has_floated_inline_text(block: &LayoutBlock<'_>, source: &Source, styles: &[Style]) -> bool {
    // Text beside a nested block forms an anonymous block whose runs descend
    // from the anonymous block's parent.
    let anonymous_host = source
        .elements
        .get(block.element)
        .filter(|node| node.anonymous)
        .and_then(|node| node.parent);
    block.styled_text.iter().any(|run| {
        let mut element = run.element;
        let mut depth = 0;
        while element != block.element && Some(element) != anonymous_host && depth < 32 {
            let (Some(node), Some(style)) = (source.elements.get(element), styles.get(element))
            else {
                return false;
            };
            if style.float_side.is_some() {
                return !node.tag.eq_ignore_ascii_case("img") && !style.flow.suppressed;
            }
            let Some(parent) = node.parent else {
                return false;
            };
            element = parent;
            depth += 1;
        }
        false
    })
}

/// The width a percentage picture width resolves against: the innermost box
/// around the picture with a declared width (a figure or div the book sizes,
/// such as an icon at 8 % or a 94 % wrapper above the picture's block), or
/// the column. Widths are resolved from the page's text width down through every
/// sized ancestor and capped at the paragraph's column, so a box whose width
/// already narrowed the column is not applied twice.
fn image_container_width(
    source: &Source,
    styles: &[Style],
    image: usize,
    _block: &LayoutBlock<'_>,
    column: u32,
    settings: Settings,
) -> u32 {
    let mut chain = Vec::new();
    let mut current = source.elements.get(image).and_then(|node| node.parent);
    while let Some(element) = current {
        chain.push(element);
        if chain.len() > 32 {
            return column;
        }
        current = source.elements[element].parent;
    }
    let mut width = settings.text_width();
    let mut sized = false;
    for &element in chain.iter().rev() {
        let style = &styles[element];
        let font = settings.styled_font(style.size_scale);
        let declared = match style.image_width {
            None | Some(ImageLength::Auto | ImageLength::FitContent) => None,
            Some(length) => length.pixels(width, font),
        };
        if let Some(pixels) = declared.filter(|pixels| pixels.is_finite() && *pixels >= 1.0) {
            width = (pixels.floor() as u32).min(width);
            sized = true;
        }
    }
    if sized { width.min(column) } else { column }
}

