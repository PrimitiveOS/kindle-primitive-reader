//! Compose generated words into shaped text without giving them source offsets.
use super::{
    InlineDecoration, InlineText, Segment, TextBox, inline_wrapper_spacer_ids, layout_with_images,
    slice_runs,
};
use crate::{
    book_style::{
        BoxMargin, BoxSizing, CssLength, ImageLength, Style,
        pseudo::{Edge, Run, Side},
    },
    flow_projection::{Affinity, Projection},
    flow_view::LayoutBlock,
    source::{Source, StyledText},
    table_borders::Stroke,
};
use parley::{InlineBox, InlineBoxKind, VerticalAlign};
use std::ops::Range;

pub(crate) struct Plan<'a> {
    pub(crate) text: InlineText,
    pub(crate) runs: Vec<StyledText>,
    pub(crate) typography: Vec<Run<'a>>,
    pub(in crate::parley_layout) decoration_ranges: Vec<DecorationRange<'a>>,
    pub(crate) layout_items: Vec<InlineBox>,
    artwork_edges: Vec<ArtworkEdge>,
    margin_edges: Vec<MarginEdge>,
    generated_box_orders: Vec<GeneratedBoxOrder>,
}

#[derive(Clone)]
pub(crate) struct DecorationRange<'a> {
    pub(crate) range: Range<usize>,
    pub(crate) style: &'a Style,
    pub(crate) full_width: bool,
    pub(crate) inline_block: bool,
    pub(crate) block: bool,
    /// Visible source offset that owns this generated pseudo node.
    pub(crate) source_at: usize,
    pub(crate) host: usize,
    pub(crate) side: Side,
    /// The generated block text and separators to replace with an atomic child.
    pub(crate) block_text: Option<Range<usize>>,
    pub(crate) margins: [Option<CssLength>; 2],
}

struct MarginEdge {
    index: usize,
    margin: CssLength,
    source_at: usize,
    host: usize,
    side: Side,
}

struct ArtworkEdge {
    at: usize,
    end: usize,
    host: usize,
    side: Side,
}

#[derive(Clone, Copy)]
struct GeneratedBoxOrder {
    item_id: u64,
    source_at: usize,
    host: usize,
    side: Side,
}

const MAX_MARGIN_EDGES: usize = 128;

impl<'a> Plan<'a> {
    pub(crate) fn new(
        block: &LayoutBlock<'a>,
        view: &Projection<'_>,
        styles: &'a [Style],
    ) -> Option<Self> {
        Self::new_for_hosts(block, view, styles, &[block.element])
    }

    pub(crate) fn new_for_hosts(
        block: &LayoutBlock<'_>,
        view: &Projection<'_>,
        styles: &'a [Style],
        hosts: &[usize],
    ) -> Option<Self> {
        Self::new_with_edges(block, view, styles, hosts, hosts)
    }

    pub(crate) fn new_with_edges(
        block: &LayoutBlock<'_>,
        view: &Projection<'_>,
        styles: &'a [Style],
        before_hosts: &[usize],
        after_hosts: &[usize],
    ) -> Option<Self> {
        if styles[block.element].preformatted_spaces {
            return None;
        }
        Self::compose_with_edges(block, view, styles, before_hosts, after_hosts)
            .ok()
            .flatten()
    }

    /// Compose generated content whose edge offsets already use the local
    /// coordinates of a bounded text fragment, such as one table cell.
    pub(crate) fn new_with_local_edges(
        block: &LayoutBlock<'a>,
        styles: &'a [Style],
        edges: &[Edge],
    ) -> Option<Self> {
        if styles[block.element].preformatted_spaces || edges.is_empty() {
            return None;
        }
        let local_edges = edges
            .iter()
            .map(|edge| Edge {
                at: edge.at,
                host: edge.host,
                side: edge.side,
            })
            .collect();
        Self::compose_resolved_edges(block, styles, local_edges)
            .ok()
            .flatten()
    }

    /// Reattach pseudo box decorations already projected into a joined text
    /// fragment, such as a bounded multi-block float. The fragment's canonical
    /// block/source map remains owned by its caller.
    pub(crate) fn from_joined_fragment(
        block: &LayoutBlock<'a>,
        decoration_ranges: Vec<DecorationRange<'a>>,
    ) -> Option<Self> {
        if decoration_ranges.len() > super::MAX_PARAGRAPH_BOXES
            || decoration_ranges.iter().any(|decoration| {
                decoration.range.start > decoration.range.end
                    || decoration.range.end > block.text.len()
                    || decoration.block_text.as_ref().is_some_and(|text| {
                        text.start > text.end
                            || text.end > block.text.len()
                            || (if decoration.block {
                                text.start > decoration.range.start
                                    || decoration.range.end > text.end
                            } else {
                                text.start < decoration.range.start
                                    || text.end > decoration.range.end
                            })
                    })
            })
        {
            return None;
        }
        let len = block.text.len();
        let mut runs = Vec::new();
        if len > 0 {
            runs = slice_runs(block, &(0..len), 0);
        }
        let mut generated_ranges: Vec<_> = block
            .generated
            .iter()
            .filter_map(|run| {
                (run.bytes.start < run.bytes.end && run.bytes.end <= len)
                    .then_some(run.bytes.clone())
            })
            .collect();
        generated_ranges.sort_unstable_by_key(|range| (range.start, range.end));
        let mut segments = Vec::new();
        let mut source_at = 0;
        for generated in generated_ranges {
            let start = generated.start.max(source_at);
            if source_at < start {
                segments.push(Segment {
                    source: source_at..start,
                    offset: source_at,
                    display_end: None,
                });
            }
            source_at = source_at.max(generated.end);
        }
        if source_at < len {
            segments.push(Segment {
                source: source_at..len,
                offset: source_at,
                display_end: None,
            });
        }
        let text = InlineText {
            text: block.text.to_owned(),
            segments,
            boxes: Vec::new(),
            decorations: Vec::new(),
            inline_images: Vec::new(),
            generated: true,
            detached_initial: false,
        };
        let typography = block
            .generated
            .iter()
            .map(|run| Run {
                bytes: run.bytes.clone(),
                style: run.style,
                host: run.host,
            })
            .collect();
        Some(Self {
            text,
            runs,
            typography,
            decoration_ranges,
            layout_items: Vec::new(),
            artwork_edges: Vec::new(),
            margin_edges: Vec::new(),
            generated_box_orders: Vec::new(),
        })
    }

    pub(in crate::parley_layout) fn compose(
        block: &LayoutBlock<'_>,
        view: &Projection<'_>,
        styles: &'a [Style],
    ) -> Result<Option<Self>, ()> {
        Self::compose_for_hosts(block, view, styles, &[block.element])
    }

    pub(in crate::parley_layout) fn compose_for_hosts(
        block: &LayoutBlock<'_>,
        view: &Projection<'_>,
        styles: &'a [Style],
        hosts: &[usize],
    ) -> Result<Option<Self>, ()> {
        Self::compose_with_edges(block, view, styles, hosts, hosts)
    }

    pub(in crate::parley_layout) fn compose_with_edges(
        block: &LayoutBlock<'_>,
        view: &Projection<'_>,
        styles: &'a [Style],
        before_hosts: &[usize],
        after_hosts: &[usize],
    ) -> Result<Option<Self>, ()> {
        Self::compose_with_suppressed_hosts(block, view, styles, before_hosts, after_hosts, &[])
    }

    pub(in crate::parley_layout) fn compose_with_nested_text_floats(
        block: &LayoutBlock<'_>,
        view: &Projection<'_>,
        styles: &'a [Style],
        source: &crate::source::Source,
        candidates: &[(usize, std::ops::Range<usize>)],
    ) -> Result<Option<Self>, ()> {
        let suppressed_hosts = block
            .pseudo_edges
            .iter()
            .filter(|edge| {
                candidates.iter().any(|(owner, range)| {
                    range.start <= edge.at
                        && edge.at <= range.end
                        && super::element_depth(source, *owner, edge.host).is_some()
                })
            })
            .map(|edge| edge.host)
            .collect::<Vec<_>>();
        Self::compose_with_suppressed_hosts(
            block,
            view,
            styles,
            &[block.element],
            &[block.element],
            &suppressed_hosts,
        )
    }

    fn compose_with_suppressed_hosts(
        block: &LayoutBlock<'_>,
        view: &Projection<'_>,
        styles: &'a [Style],
        before_hosts: &[usize],
        after_hosts: &[usize],
        nested_float_hosts: &[usize],
    ) -> Result<Option<Self>, ()> {
        if before_hosts.is_empty() && after_hosts.is_empty() && block.pseudo_edges.is_empty() {
            return Err(());
        }
        let end = std::ops::Deref::deref(block).text.len();
        let mut edges =
            Vec::with_capacity(before_hosts.len() + after_hosts.len() + block.pseudo_edges.len());
        edges.extend(before_hosts.iter().map(|&host| Edge {
            at: 0,
            host,
            side: Side::Before,
        }));
        edges.extend(block.pseudo_edges.iter().map(|edge| Edge {
            at: edge.at,
            host: edge.host,
            side: edge.side,
        }));
        edges.extend(after_hosts.iter().rev().map(|&host| Edge {
            at: end,
            host,
            side: Side::After,
        }));
        let mut resolved_edges = Vec::with_capacity(edges.len());
        for edge in edges {
            if styles[edge.host].flow.suppressed && !nested_float_hosts.contains(&edge.host)
                || styles[edge.host]
                    .generated
                    .as_ref()
                    .is_none_or(|pair| pair[edge.side as usize].is_none())
            {
                continue;
            }
            resolved_edges.push(Edge {
                at: view.project_nearest(edge.at, Affinity::After).ok_or(())?,
                host: edge.host,
                side: edge.side,
            });
        }
        Self::compose_resolved_edges(block, styles, resolved_edges)
    }

    fn compose_resolved_edges(
        block: &LayoutBlock<'_>,
        styles: &'a [Style],
        edges: Vec<Edge>,
    ) -> Result<Option<Self>, ()> {
        if edges.is_empty() {
            return Ok(None);
        }
        let mut result = None;
        let mut cursor = 0;
        for edge in &edges {
            if styles[edge.host].flow.suppressed {
                continue;
            }
            let part = styles[edge.host]
                .generated
                .as_ref()
                .and_then(|pair| pair[edge.side as usize].as_ref());
            let Some(part) = part else { continue };
            let at = edge.at;
            if at < cursor || !block.text.is_char_boundary(at) {
                return Err(());
            }
            let result = result.get_or_insert_with(|| Self {
                text: InlineText {
                    text: String::new(),
                    segments: Vec::new(),
                    boxes: Vec::new(),
                    decorations: Vec::new(),
                    inline_images: Vec::new(),
                    generated: true,
                    detached_initial: false,
                },
                runs: Vec::new(),
                typography: Vec::new(),
                decoration_ranges: Vec::new(),
                layout_items: Vec::new(),
                artwork_edges: Vec::new(),
                margin_edges: Vec::new(),
                generated_box_orders: Vec::new(),
            });
            result.append_source(block, cursor..at);
            cursor = at;
            let start = result.text.text.len();
            let mut block_decoration = None;
            let mut block_text = None;
            if part.block {
                append_block(&mut result.text.text, &part.text);
                let end = result.text.text.len();
                if end > start {
                    let content_start =
                        start + usize::from(result.text.text.as_bytes().get(start) == Some(&b'\n'));
                    let content_end =
                        end - usize::from(result.text.text.as_bytes().get(end - 1) == Some(&b'\n'));
                    if content_start < content_end {
                        block_decoration = Some(content_start..content_end);
                        block_text = Some(start..end);
                    }
                    if let Some(margin) = part.margins[0] {
                        result.margin_edges.push(MarginEdge {
                            index: content_start,
                            margin,
                            source_at: at,
                            host: edge.host,
                            side: edge.side,
                        });
                    }
                    if let Some(margin) = part.margins[1] {
                        // append_block leaves a newline after its text. The
                        // bottom edge applies to following source lines.
                        result.margin_edges.push(MarginEdge {
                            index: end,
                            margin,
                            source_at: at,
                            host: edge.host,
                            side: edge.side,
                        });
                    }
                } else {
                    if let Some(margin) = part.margins[0] {
                        result.margin_edges.push(MarginEdge {
                            index: start,
                            margin,
                            source_at: at,
                            host: edge.host,
                            side: edge.side,
                        });
                    }
                    if let Some(margin) = part.margins[1] {
                        result.margin_edges.push(MarginEdge {
                            index: start,
                            margin,
                            source_at: at,
                            host: edge.host,
                            side: edge.side,
                        });
                    }
                    // Keep the zero-byte range so a block display box can
                    // occupy its own line even when generated content is empty.
                    let width_constrained = part.style.image_width.is_some()
                        || part.style.min_width.is_some()
                        || part.style.image_min_width.is_some()
                        || part.style.image_max_width.is_some();
                    result.decoration_ranges.push(DecorationRange {
                        range: start..start,
                        style: &part.style,
                        full_width: !width_constrained,
                        inline_block: false,
                        block: true,
                        source_at: at,
                        host: edge.host,
                        side: edge.side,
                        block_text: None,
                        margins: part.margins,
                    });
                }
            } else if part.inline_block {
                append_inline_block(&mut result.text.text, &part.text);
            } else {
                append_collapsed(&mut result.text.text, &part.text, &block.text[at..]);
            }
            let end = result.text.text.len();
            if end > start {
                result.typography.push(Run {
                    bytes: start..end,
                    style: &part.style,
                    host: Some(edge.host),
                });
                if let Some(range) = block_decoration {
                    result.decoration_ranges.push(DecorationRange {
                        range,
                        style: &part.style,
                        full_width: part.style.image_width.is_none()
                            && part.style.min_width.is_none()
                            && part.style.image_min_width.is_none()
                            && part.style.image_max_width.is_none(),
                        inline_block: false,
                        block: true,
                        source_at: at,
                        host: edge.host,
                        side: edge.side,
                        block_text,
                        margins: part.margins,
                    });
                } else if part.inline_block {
                    result.decoration_ranges.push(DecorationRange {
                        range: start..end,
                        style: &part.style,
                        full_width: false,
                        inline_block: true,
                        block: false,
                        source_at: at,
                        host: edge.host,
                        side: edge.side,
                        block_text: Some(start..end),
                        margins: part.margins,
                    });
                } else if !part.block {
                    result.decoration_ranges.push(DecorationRange {
                        range: start..end,
                        style: &part.style,
                        full_width: false,
                        inline_block: false,
                        block: false,
                        source_at: at,
                        host: edge.host,
                        side: edge.side,
                        block_text: None,
                        margins: [None; 2],
                    });
                }
                if !block.images.is_empty() {
                    result.artwork_edges.push(ArtworkEdge {
                        at,
                        end,
                        host: edge.host,
                        side: edge.side,
                    });
                }
            } else if !part.block && (part.inline_block || style_has_box(&part.style)) {
                // Inline generated boxes can have padding or borders even
                // when their content string contributes no shaped bytes.
                result.decoration_ranges.push(DecorationRange {
                    range: start..start,
                    style: &part.style,
                    full_width: false,
                    inline_block: part.inline_block,
                    block: false,
                    source_at: at,
                    host: edge.host,
                    side: edge.side,
                    block_text: None,
                    margins: part.margins,
                });
            }
        }
        let Some(mut result) = result.filter(|plan| {
            !plan.typography.is_empty()
                || !plan.decoration_ranges.is_empty()
                || !plan.margin_edges.is_empty()
        }) else {
            return Ok(None);
        };
        result.append_source(block, cursor..block.text.len());
        Ok(Some(result))
    }

    pub(in crate::parley_layout) fn source_parts(
        &self,
    ) -> impl Iterator<Item = (Range<usize>, Range<usize>)> + '_ {
        self.text
            .segments
            .iter()
            .map(|segment| (segment.source.clone(), segment.layout()))
    }

    pub(crate) fn margin_shifts(
        &self,
        width: u32,
        settings: &crate::Settings,
        max_shift: f32,
    ) -> Option<Vec<(usize, f32)>> {
        if self.margin_edges.len() > MAX_MARGIN_EDGES {
            return None;
        }
        let mut shifts = Vec::with_capacity(self.margin_edges.len());
        for edge in &self.margin_edges {
            let index = edge.index;
            let delta = edge
                .margin
                .box_pixels_with_settings(width, settings)
                .clamp(-max_shift, max_shift);
            if delta != 0.0 {
                shifts.push((index, delta));
            }
        }
        Some(shifts)
    }

    /// Shape bounded block and inline-block pseudo text in child layouts.
    /// Replace the synthetic host run with a source-neutral inline item.
    pub(crate) fn attach_generated_pseudo_boxes(
        &mut self,
        context: &mut parley::LayoutContext<super::PaintBrush>,
        fonts: &mut parley::FontContext,
        block: &LayoutBlock<'_>,
        source: &Source,
        width: u32,
        settings: crate::Settings,
        max_margin_shift: f32,
        styles: &[Style],
        user_rules: &crate::user_hyphenation::Rules,
    ) -> bool {
        if self.decoration_ranges.len() > super::MAX_PARAGRAPH_BOXES {
            return false;
        }
        let mut candidates = Vec::new();
        for (index, decoration) in self.decoration_ranges.iter().enumerate() {
            let Some(block_text) = &decoration.block_text else {
                continue;
            };
            let style = decoration.style;
            let block_height = !decoration.inline_block
                && [style.image_height, style.min_height, style.image_max_height]
                    .into_iter()
                    .flatten()
                    .any(|height| !matches!(height, ImageLength::Auto));
            let unsupported_size = style.float_side.is_some()
                || !supported_inline_height(style.image_height)
                || !supported_inline_height(style.min_height)
                || !supported_inline_height(style.image_max_height);
            let padding = generated_padding(decoration.style, width, &settings);
            let border = generated_border(decoration.style, &settings);
            let horizontal = [
                padding[3] + border[3].width as f32,
                padding[1] + border[1].width as f32,
            ];
            // `block_text` is in this generated layout's coordinate space,
            // while ruby annotations are in the block's source-visible space.
            // Compare only after projecting the ruby base through the exact
            // source map; raw byte offsets can coincide by accident when a
            // pseudo insertion shifts the generated text.
            let replacement_splits_ruby = block.ruby.iter().any(|annotation| {
                self.text
                    .layout_spans(&annotation.bytes)
                    .any(|base| block_text.start < base.end && base.start < block_text.end)
            });
            let image_overlaps_replacement = block.images.iter().any(|image| {
                let offset = self.artwork_offset(source, image.element, image.offset);
                block_text.start < offset && offset < block_text.end
            });
            if (decoration.inline_block
                || !decoration.full_width
                || horizontal != [0.0; 2]
                || style.horizontal_margin.iter().any(|margin| match margin {
                    BoxMargin::Auto => true,
                    BoxMargin::Length(length) => !length.is_zero(),
                })
                || style.image_width.is_some()
                || style.min_width.is_some()
                || style.image_min_width.is_some()
                || style.image_max_width.is_some()
                || block_height)
                && !unsupported_size
                && !image_overlaps_replacement
                && !replacement_splits_ruby
            {
                candidates.push((index, block_text.clone(), decoration.range.clone()));
            }
        }
        candidates.sort_by_key(|(_, replacement, _)| replacement.start);
        let mut child_items = Vec::with_capacity(candidates.len());
        'candidate: for (index, replacement, content) in candidates.into_iter().rev() {
            let decoration = &self.decoration_ranges[index];
            let style = decoration.style.clone();
            let inline_block = decoration.inline_block;
            let full_width = decoration.full_width;
            let source_at = decoration.source_at;
            let host = decoration.host;
            let side = decoration.side;
            let percentage_height = crate::float_layout::definite_container_content_height(
                source, styles, host, width, settings,
            );
            let signed_block_margins =
                !inline_block && settings.publisher_signed_horizontal_margins;
            let signed_inline_block_margins = inline_block;
            let margins = decoration.margins.map(|margin| {
                margin.map_or(0.0, |margin| {
                    margin
                        .box_pixels_with_settings(width, &settings)
                        .clamp(-max_margin_shift, max_margin_shift)
                })
            });
            let inline_margins = style.horizontal_margin.map(|margin| match margin {
                BoxMargin::Auto => 0.0,
                BoxMargin::Length(length) => {
                    let minimum = if signed_block_margins || signed_inline_block_margins {
                        -(width as f32)
                    } else {
                        -max_margin_shift
                    };
                    length
                        .box_pixels_with_settings(width, &settings)
                        .clamp(minimum, max_margin_shift)
                }
            });
            if inline_margins.iter().any(|margin| {
                (!signed_block_margins && !inline_block && *margin < 0.0)
                    || signed_block_margins && margin.abs() > width as f32
            }) {
                continue 'candidate;
            }
            if host >= styles.len()
                || replacement.start > content.start
                || content.end > replacement.end
                || replacement.end > self.text.text.len()
                || replacement.start > replacement.end
            {
                continue 'candidate;
            }
            let Some(text) = self.text.text.get(content.clone()).map(str::to_owned) else {
                continue 'candidate;
            };
            if text.is_empty() || text.len() > super::MAX_BOX_BYTES {
                continue 'candidate;
            }
            let padding = generated_padding(&style, width, &settings);
            let border = generated_border(&style, &settings);
            let horizontal = [
                padding[3] + border[3].width as f32,
                padding[1] + border[1].width as f32,
            ];
            let vertical = [
                padding[0] + border[0].width as f32,
                padding[2] + border[2].width as f32,
            ];
            if !horizontal
                .iter()
                .chain(vertical.iter())
                .all(|edge| edge.is_finite())
                || horizontal
                    .iter()
                    .any(|edge| *edge < 0.0 || *edge > width as f32)
                || horizontal[0] + horizontal[1] > width as f32
                || vertical
                    .iter()
                    .any(|edge| *edge < 0.0 || *edge > settings.text_height() as f32)
            {
                continue 'candidate;
            }
            let horizontal_edges = horizontal[0] + horizontal[1];
            let horizontal_margin = inline_margins[0] + inline_margins[1];
            // A negative inline-block margin reduces its line advance and
            // moves its border box; it does not grant extra width to the
            // child's text layout. Positive margins still reduce the width
            // available to that child.
            let content_margin = if inline_block {
                inline_margins[0].max(0.0) + inline_margins[1].max(0.0)
            } else {
                horizontal_margin
            };
            let content_width = width as f32 - horizontal_edges - content_margin;
            let max_content_width = if signed_block_margins {
                width.saturating_mul(3) as f32
            } else {
                width as f32
            };
            if !content_width.is_finite()
                || content_width < 1.0
                || content_width > max_content_width
            {
                continue 'candidate;
            }

            let mut child_styles = styles.to_vec();
            child_styles[host] = style.clone();
            let inherited = block
                .styled_text
                .iter()
                .find(|run| run.bytes.start <= source_at && source_at < run.bytes.end)
                .or_else(|| block.styled_text.iter().last());
            let mut run = inherited.cloned().unwrap_or(StyledText {
                bytes: 0..text.len(),
                element: host,
                language: None,
                hyphenation_language: None,
                preserve_whitespace: false,
            });
            run.bytes = 0..text.len();
            run.element = host;
            run.preserve_whitespace = false;
            let child = block.text_fragment(host, &text, vec![run]);
            let content_width_px = content_width.floor() as u32;
            let indent = super::LineIndent::resolve_with_settings(
                &style,
                content_width_px,
                content_width_px,
                settings,
                0,
            );
            if content_width_px <= indent.common {
                continue 'candidate;
            }
            let layout_width = content_width_px - indent.common;
            let (mut layout, mut ruby) = layout_with_images(
                context,
                fonts,
                &child,
                layout_width,
                settings,
                &child_styles,
                &[],
                indent,
                user_rules,
                None,
            );
            let mut content_width = content_width;
            let width_constrained = inline_block
                || style.image_width.is_some()
                || style.min_width.is_some()
                || style.image_min_width.is_some()
                || style.image_max_width.is_some();
            if width_constrained {
                let natural = layout
                    .lines()
                    .map(|line| line.metrics().advance)
                    .fold(0.0_f32, f32::max)
                    .ceil();
                let fit_content = matches!(style.image_width, Some(ImageLength::FitContent))
                    || matches!(style.image_max_width, Some(ImageLength::FitContent));
                // A wrapped layout does not reveal the max-content width. Keep
                // that case on the ordinary source flow until the child
                // renderer can measure intrinsic width without altering line
                // breaks. A single line gives the exact bounded max-content
                // width, which is then clamped by the containing block below.
                if fit_content {
                    let mut lines = layout.lines();
                    if (lines.next().is_some() && lines.next().is_some()) || natural > content_width
                    {
                        continue 'candidate;
                    }
                }
                let edge = |length: CssLength| length.box_pixels_with_settings(width, &settings);
                let edges = horizontal_edges;
                let edges_in_dimensions = style.box_sizing == BoxSizing::BorderBox
                    || inline_block && settings.inline_block_mode == crate::InlineBlockMode::Flat;
                let content_box =
                    |outer: f32| outer - if edges_in_dimensions { edges } else { 0.0 };
                let fit_content_dimension = if edges_in_dimensions {
                    natural + edges
                } else {
                    natural
                };
                let declared = generated_width_dimension(
                    style.image_width,
                    fit_content_dimension,
                    width,
                    &settings,
                );
                let requested = if inline_block {
                    declared.map_or(natural.min(content_width), content_box)
                } else {
                    declared.map_or(content_width, content_box)
                };
                let minimum = style
                    .min_width
                    .map(edge)
                    .into_iter()
                    .chain(style.image_min_width.map(edge))
                    .map(content_box)
                    .fold(0.0_f32, f32::max);
                let maximum = generated_width_dimension(
                    style.image_max_width,
                    fit_content_dimension,
                    width,
                    &settings,
                )
                .map(content_box)
                .unwrap_or(content_width)
                .min(content_width);
                content_width = requested.min(maximum).max(minimum);
                if !content_width.is_finite()
                    || content_width < 1.0
                    || content_width > max_content_width
                {
                    continue 'candidate;
                }
                let content_width_px = content_width.floor() as u32;
                let child_indent = super::LineIndent::resolve_with_settings(
                    &style,
                    content_width_px,
                    content_width_px,
                    settings,
                    0,
                );
                if content_width_px <= child_indent.common {
                    continue 'candidate;
                }
                let (narrowed, narrowed_ruby) = layout_with_images(
                    context,
                    fonts,
                    &child,
                    content_width_px - child_indent.common,
                    settings,
                    &child_styles,
                    &[],
                    child_indent,
                    user_rules,
                    None,
                );
                layout = narrowed;
                ruby = narrowed_ruby;
            }
            let natural_height = layout.height();
            let Some(text_height) = inline_block_height(
                &style,
                natural_height,
                vertical,
                width,
                settings,
                percentage_height,
            ) else {
                continue 'candidate;
            };
            if !content_width.is_finite() || content_width <= 0.0 {
                continue 'candidate;
            }
            let outer_width = if inline_block || !full_width || width_constrained {
                content_width + horizontal_edges + horizontal_margin
            } else {
                width as f32
            };
            let mut box_margins = inline_margins;
            let mut outer_width = outer_width;
            if !inline_block {
                let remaining = (width as f32 - outer_width).max(0.0);
                let left_auto = matches!(style.horizontal_margin[0], BoxMargin::Auto);
                let right_auto = matches!(style.horizontal_margin[1], BoxMargin::Auto);
                match (left_auto, right_auto) {
                    (true, true) => {
                        box_margins[0] = remaining / 2.0;
                        box_margins[1] = remaining / 2.0;
                    }
                    (true, false) => box_margins[0] = remaining,
                    (false, true) => box_margins[1] = remaining,
                    (false, false) => {}
                }
                outer_width += box_margins[0] + box_margins[1];
            }
            let baseline = if inline_block {
                layout
                    .lines()
                    .last()
                    .map(|line| margins[0] + vertical[0] + line.metrics().baseline)
            } else {
                None
            };
            let outer_height = margins[0] + vertical[0] + text_height + vertical[1] + margins[1];
            if !natural_height.is_finite()
                || !text_height.is_finite()
                || !outer_height.is_finite()
                || !outer_width.is_finite()
                || outer_width < 1.0
                || outer_width > width as f32
                || natural_height <= 0.0
                || text_height <= 0.0
                || outer_height <= 0.0
                || outer_height >= settings.text_height() as f32
            {
                continue 'candidate;
            }

            let box_id = self.text.boxes.len();
            let Ok(item_id) = u64::try_from(box_id) else {
                continue 'candidate;
            };
            if !self.remove_layout_range(index, &replacement) {
                continue 'candidate;
            }
            self.text.boxes.push(TextBox {
                source: source_at..source_at,
                layout,
                ruby,
                x: 0.0,
                y: 0.0,
                size: [content_width, text_height],
                padding,
                outer_hit_expansion: [0.0; 4],
                border,
                margin: [margins[0], box_margins[1], margins[1], box_margins[0]],
                gray: style.background.filter(|_| style.flow.painted),
                floating: false,
                inline_images: Vec::new(),
                nested_raster_floats: Vec::new(),
                cell_decorations: Vec::new(),
                inner_inline_text: None,
            });
            child_items.push((
                index,
                InlineBox {
                    id: item_id,
                    index: replacement.start,
                    kind: if inline_block {
                        InlineBoxKind::InFlow
                    } else {
                        InlineBoxKind::Block
                    },
                    width: outer_width,
                    height: outer_height,
                    baseline,
                    vertical_align: style.image_align,
                },
            ));
            self.generated_box_orders.push(GeneratedBoxOrder {
                item_id,
                source_at,
                host,
                side,
            });

            let removed = replacement.end - replacement.start;
            // The detached TextBox now owns its vertical margins.
            self.margin_edges.retain(|edge| {
                !(edge.source_at == source_at && edge.host == host && edge.side == side)
            });
            for edge in &mut self.margin_edges {
                edge.index = shift_offset(edge.index, &replacement);
            }
            for item in &mut self.layout_items {
                if item.index >= replacement.end {
                    item.index -= removed;
                }
            }
            for (_, item) in &mut child_items {
                if item.index >= replacement.end {
                    item.index -= removed;
                }
            }
        }
        child_items.sort_by_key(|(order, item)| (item.index, *order));
        self.layout_items
            .extend(child_items.into_iter().map(|(_, item)| item));
        true
    }

    fn remove_layout_range(&mut self, decoration_index: usize, removed: &Range<usize>) -> bool {
        let len = removed.end.saturating_sub(removed.start);
        if len == 0 || removed.end > self.text.text.len() {
            return false;
        }
        for segment in &self.text.segments {
            let end = segment.offset.saturating_add(segment.source.len());
            if segment.offset < removed.end && removed.start < end {
                return false;
            }
        }
        if self
            .runs
            .iter()
            .any(|run| run.bytes.start < removed.end && removed.start < run.bytes.end)
        {
            return false;
        }
        if self.typography.iter().any(|run| {
            run.bytes.start < removed.end && removed.start < run.bytes.end && run.bytes != *removed
        }) {
            return false;
        }
        if !self.typography.iter().any(|run| run.bytes == *removed) {
            return false;
        }
        if self
            .decoration_ranges
            .iter()
            .enumerate()
            .any(|(index, decoration)| {
                index != decoration_index
                    && decoration.range.start < removed.end
                    && removed.start < decoration.range.end
            })
        {
            return false;
        }
        for (index, decoration) in self.decoration_ranges.iter().enumerate() {
            if index == decoration_index {
                continue;
            }
            let mut range = decoration.range.clone();
            if !shift_range(&mut range, removed, len) {
                return false;
            }
            if let Some(block_text) = &decoration.block_text {
                let mut range = block_text.clone();
                if !shift_range(&mut range, removed, len) {
                    return false;
                }
            }
        }
        if self
            .artwork_edges
            .iter()
            .any(|edge| removed.start < edge.end && edge.end < removed.end)
        {
            return false;
        }
        self.text.text.replace_range(removed.clone(), "");
        for edge in &mut self.artwork_edges {
            if edge.end >= removed.end {
                edge.end -= len;
            }
        }
        for segment in &mut self.text.segments {
            if segment.offset >= removed.end {
                segment.offset -= len;
            }
        }
        for run in &mut self.runs {
            shift_range(&mut run.bytes, removed, len);
        }
        self.typography.retain_mut(|run| {
            if run.bytes == *removed {
                false
            } else {
                shift_range(&mut run.bytes, removed, len)
            }
        });
        self.decoration_ranges.remove(decoration_index);
        for decoration in &mut self.decoration_ranges {
            if !shift_range(&mut decoration.range, removed, len) {
                return false;
            }
            if let Some(block_text) = &mut decoration.block_text {
                if !shift_range(block_text, removed, len) {
                    return false;
                }
            }
        }
        true
    }

    /// Add layout spacers and paint ranges for bounded inline and block pseudo boxes.
    pub(crate) fn attach_inline_box_edges(
        &mut self,
        source: &Source,
        styles: &[Style],
        width: u32,
        settings: &crate::Settings,
    ) -> bool {
        if self.decoration_ranges.len() > super::MAX_PARAGRAPH_BOXES {
            return false;
        }
        let max_vertical_margin = (settings.text_height() as f32 / 2.0).max(1.0);
        for decoration in &self.decoration_ranges {
            let range = &decoration.range;
            let style = decoration.style;
            let full_width = decoration.full_width;
            let percentage_height = crate::float_layout::definite_container_content_height(
                source,
                styles,
                decoration.host,
                width,
                *settings,
            );
            let signed_block_margins = decoration.block
                && !range.is_empty()
                && settings.publisher_signed_horizontal_margins;
            let bounded_signed_inline_block_margins = decoration.inline_block && range.is_empty();
            let signed_inline_text_margins =
                !decoration.block && !decoration.inline_block && !range.is_empty();
            let signed_empty_inline_margins =
                !decoration.block && !decoration.inline_block && range.is_empty();
            let signed_horizontal_margins = signed_block_margins
                || bounded_signed_inline_block_margins
                || signed_inline_text_margins
                || signed_empty_inline_margins;
            let padding = generated_padding(style, width, settings);
            let border = generated_border(style, settings);
            let margins = style.horizontal_margin.map(|margin| match margin {
                BoxMargin::Auto => 0.0,
                BoxMargin::Length(length) => length.box_pixels_with_settings(width, settings),
            });
            if margins.iter().any(|margin| {
                !margin.is_finite()
                    || (!signed_horizontal_margins && *margin < 0.0)
                    || signed_horizontal_margins && margin.abs() > width as f32
            }) {
                return false;
            }
            let horizontal = [
                padding[1] + border[1].width as f32 + margins[1],
                padding[3] + border[3].width as f32 + margins[0],
            ];
            let vertical = [
                padding[0] + border[0].width as f32,
                padding[2] + border[2].width as f32,
            ];
            if !horizontal
                .iter()
                .chain(vertical.iter())
                .all(|edge| edge.is_finite())
                || horizontal.iter().any(|edge| {
                    *edge
                        < if signed_horizontal_margins {
                            -(width as f32)
                        } else {
                            0.0
                        }
                        || *edge > width as f32
                })
                || vertical
                    .iter()
                    .any(|edge| *edge < 0.0 || *edge > settings.text_height() as f32)
            {
                return false;
            }
            if range.is_empty() {
                let mut vertical_margins = if decoration.inline_block {
                    decoration.margins.map(|margin| {
                        margin.map_or(0.0, |margin| {
                            margin.box_pixels_with_settings(width, settings)
                        })
                    })
                } else {
                    [0.0; 2]
                };
                if vertical_margins.iter().any(|margin| !margin.is_finite()) {
                    return false;
                }
                vertical_margins = vertical_margins
                    .map(|margin| margin.clamp(-max_vertical_margin, max_vertical_margin));
                if decoration.block
                    && (style.float_side.is_some()
                        || !supported_inline_height(style.image_height)
                        || !supported_inline_height(style.min_height)
                        || !supported_inline_height(style.image_max_height))
                {
                    return false;
                }
                let width_constrained = style.image_width.is_some()
                    || style.min_width.is_some()
                    || style.image_min_width.is_some()
                    || style.image_max_width.is_some();
                let height_constrained = style.image_height.is_some()
                    || style.min_height.is_some()
                    || style.image_max_height.is_some();
                let has_decoration = horizontal != [0.0; 2]
                    || margins != [0.0; 2]
                    || vertical_margins != [0.0; 2]
                    || vertical != [0.0; 2]
                    || border.iter().any(|edge| edge.width != 0)
                    || style.background.is_some()
                    || decoration.block && width_constrained
                    || decoration.block && height_constrained
                    || decoration.inline_block
                        && (width_constrained || height_constrained || style.float_side.is_some());
                if !full_width && !has_decoration {
                    continue;
                }
                let Some((box_id, _)) = inline_wrapper_spacer_ids(self.text.decorations.len())
                else {
                    return false;
                };
                let mut box_margins = margins;
                let natural_content_height = if full_width || decoration.block {
                    0.0
                } else {
                    generated_line_box_height(style, *settings)
                };
                let block_content_height = if decoration.block {
                    inline_block_height(
                        style,
                        natural_content_height,
                        vertical,
                        width,
                        *settings,
                        percentage_height,
                    )
                } else {
                    Some(natural_content_height)
                };
                let (box_width, box_height, kind) = if decoration.inline_block {
                    if style.float_side.is_some()
                        || !supported_inline_height(style.image_height)
                        || !supported_inline_height(style.min_height)
                        || !supported_inline_height(style.image_max_height)
                    {
                        return false;
                    }
                    let edge_width =
                        padding[1] + padding[3] + border[1].width as f32 + border[3].width as f32;
                    let margin_width = box_margins[0] + box_margins[1];
                    let available_content = width as f32 - edge_width - margin_width;
                    if !available_content.is_finite() || available_content < 0.0 {
                        return false;
                    }
                    let edges_in_dimensions = style.box_sizing == BoxSizing::BorderBox
                        || settings.inline_block_mode == crate::InlineBlockMode::Flat;
                    let content_box =
                        |value: f32| value - if edges_in_dimensions { edge_width } else { 0.0 };
                    let edge = |length: CssLength| length.box_pixels_with_settings(width, settings);
                    let fit_content_dimension = if edges_in_dimensions { edge_width } else { 0.0 };
                    let declared = generated_width_dimension(
                        style.image_width,
                        fit_content_dimension,
                        width,
                        settings,
                    );
                    let requested = declared.map_or(0.0, content_box);
                    let minimum = style
                        .min_width
                        .map(edge)
                        .into_iter()
                        .chain(style.image_min_width.map(edge))
                        .map(content_box)
                        .fold(0.0_f32, f32::max);
                    let maximum = generated_width_dimension(
                        style.image_max_width,
                        fit_content_dimension,
                        width,
                        settings,
                    )
                    .map(content_box)
                    .unwrap_or(available_content)
                    .min(available_content);
                    let content_width = requested.min(maximum).max(minimum);
                    let border_box_width = content_width + edge_width;
                    let outer_width = border_box_width + margin_width;
                    let Some(content_height) = inline_block_height(
                        style,
                        generated_line_box_height(style, *settings),
                        vertical,
                        width,
                        *settings,
                        percentage_height,
                    ) else {
                        return false;
                    };
                    let border_box_height = vertical[0] + content_height + vertical[1];
                    let box_height = vertical_margins[0] + border_box_height + vertical_margins[1];
                    if !border_box_width.is_finite()
                        || border_box_width > width as f32
                        || !outer_width.is_finite()
                        || outer_width < 0.0
                        || outer_width > width as f32
                        || !border_box_height.is_finite()
                        || border_box_height <= 0.0
                        || border_box_height >= settings.text_height() as f32
                        || !box_height.is_finite()
                        || box_height <= 0.0
                        || box_height >= settings.text_height() as f32
                    {
                        return false;
                    }
                    (outer_width, box_height, InlineBoxKind::InFlow)
                } else if decoration.block {
                    let edge_width =
                        padding[1] + padding[3] + border[1].width as f32 + border[3].width as f32;
                    let margin_width = box_margins[0] + box_margins[1];
                    let available_content = width as f32 - edge_width - margin_width;
                    let max_content = if signed_block_margins {
                        width.saturating_mul(3) as f32
                    } else {
                        width as f32
                    };
                    if !available_content.is_finite()
                        || available_content < 0.0
                        || available_content > max_content
                    {
                        return false;
                    }
                    let edges_in_dimensions = style.box_sizing == BoxSizing::BorderBox;
                    let content_box =
                        |value: f32| value - if edges_in_dimensions { edge_width } else { 0.0 };
                    let edge = |length: CssLength| length.box_pixels_with_settings(width, settings);
                    let fit_content_dimension = if edges_in_dimensions { edge_width } else { 0.0 };
                    let declared = generated_width_dimension(
                        style.image_width,
                        fit_content_dimension,
                        width,
                        settings,
                    );
                    let requested = declared.map_or(available_content, content_box);
                    let minimum = style
                        .min_width
                        .map(edge)
                        .into_iter()
                        .chain(style.image_min_width.map(edge))
                        .map(content_box)
                        .fold(0.0_f32, f32::max);
                    let maximum = generated_width_dimension(
                        style.image_max_width,
                        fit_content_dimension,
                        width,
                        settings,
                    )
                    .map(content_box)
                    .unwrap_or(available_content)
                    .min(available_content);
                    let content_width = requested.min(maximum).max(minimum);
                    let mut outer_width = content_width + edge_width + margin_width;
                    let left_auto = matches!(style.horizontal_margin[0], BoxMargin::Auto);
                    let right_auto = matches!(style.horizontal_margin[1], BoxMargin::Auto);
                    let remaining = (width as f32 - outer_width).max(0.0);
                    match (left_auto, right_auto) {
                        (true, true) => {
                            box_margins[0] = remaining / 2.0;
                            box_margins[1] = remaining / 2.0;
                        }
                        (true, false) => box_margins[0] = remaining,
                        (false, true) => box_margins[1] = remaining,
                        (false, false) => {}
                    }
                    outer_width += box_margins[0] - margins[0] + box_margins[1] - margins[1];
                    let Some(content_height) = block_content_height else {
                        return false;
                    };
                    if !outer_width.is_finite()
                        || outer_width < edge_width
                        || outer_width > width as f32
                    {
                        return false;
                    }
                    (
                        outer_width,
                        vertical[0] + content_height + vertical[1],
                        InlineBoxKind::Block,
                    )
                } else if full_width {
                    let Some(content_height) = block_content_height else {
                        return false;
                    };
                    (
                        width as f32,
                        vertical[0] + content_height + vertical[1],
                        InlineBoxKind::Block,
                    )
                } else {
                    (
                        horizontal[0] + horizontal[1],
                        vertical[0] + natural_content_height + vertical[1],
                        if decoration.block {
                            InlineBoxKind::Block
                        } else {
                            InlineBoxKind::InFlow
                        },
                    )
                };
                if !decoration.block
                    && !decoration.inline_block
                    && (!box_width.is_finite() || box_width < 0.0 || box_width > width as f32)
                {
                    return false;
                }
                self.layout_items.push(InlineBox {
                    id: box_id,
                    index: range.start,
                    kind,
                    width: box_width,
                    height: box_height,
                    baseline: None,
                    vertical_align: VerticalAlign::BASELINE,
                });
                if has_decoration || full_width {
                    self.text.decorations.push(InlineDecoration {
                        source: 0..0,
                        layout: Some(range.clone()),
                        full_width: full_width && box_width >= width as f32,
                        outer_box: true,
                        rtl: style.direction == parley::BaseDirection::Rtl,
                        border,
                        padding,
                        margin: [
                            vertical_margins[0],
                            box_margins[1],
                            vertical_margins[1],
                            box_margins[0],
                        ],
                        gray: style.background.filter(|_| style.flow.painted),
                        image_offsets: Vec::new(),
                        child_boxes: vec![box_id as usize],
                        start_spacer: box_id,
                        end_spacer: box_id,
                    });
                }
                continue;
            }
            // Supported block boxes were detached above. Unsupported sizing,
            // float, ruby, and image compositions keep readable host text at
            // the available width without horizontal width constraints.
            if !full_width
                && horizontal == [0.0; 2]
                && vertical == [0.0; 2]
                && border.iter().all(|edge| edge.width == 0)
            {
                continue;
            }
            if full_width
                && horizontal == [0.0; 2]
                && vertical == [0.0; 2]
                && border.iter().all(|edge| edge.width == 0)
                && style.background.is_none()
            {
                continue;
            }
            let Some((start_spacer, end_spacer)) =
                inline_wrapper_spacer_ids(self.text.decorations.len())
            else {
                return false;
            };
            let Some(text) = self.text.text.get(range.clone()) else {
                return false;
            };
            let rtl = crate::publisher_padding::paragraph_is_rtl(style.direction, text);
            let (start_width, end_width) = if full_width {
                (0.0, 0.0)
            } else if rtl {
                (horizontal[0], horizontal[1])
            } else {
                (horizontal[1], horizontal[0])
            };
            self.layout_items.push(InlineBox {
                id: start_spacer,
                index: range.start,
                kind: InlineBoxKind::InFlowStart,
                width: start_width,
                height: vertical[0],
                baseline: Some(vertical[0]),
                vertical_align: VerticalAlign::BASELINE,
            });
            self.layout_items.push(InlineBox {
                id: end_spacer,
                index: range.end,
                kind: InlineBoxKind::InFlowEnd,
                width: end_width,
                height: vertical[1],
                baseline: Some(0.0),
                vertical_align: VerticalAlign::BASELINE,
            });
            self.text.decorations.push(InlineDecoration {
                source: 0..0,
                layout: Some(range.clone()),
                full_width,
                outer_box: false,
                rtl,
                border,
                padding,
                margin: if signed_inline_text_margins {
                    [0.0, margins[1], 0.0, margins[0]]
                } else {
                    [0.0; 4]
                },
                gray: style.background.filter(|_| style.flow.painted),
                image_offsets: Vec::new(),
                child_boxes: Vec::new(),
                start_spacer,
                end_spacer,
            });
        }
        true
    }

    pub(crate) fn layout_offset(&self, source_offset: usize, affinity: Affinity) -> Option<usize> {
        self.text
            .layout_offset(source_offset, affinity)
            .or_else(|| {
                self.generated_box_orders
                    .iter()
                    .filter(|order| {
                        order.source_at == source_offset && matches!(order.side, Side::Before)
                    })
                    .find_map(|order| {
                        self.layout_items
                            .iter()
                            .find(|item| item.id == order.item_id)
                            .map(|item| item.index)
                    })
            })
            .or_else(|| {
                self.generated_box_orders
                    .iter()
                    .filter(|order| order.source_at == source_offset)
                    .find_map(|order| {
                        self.layout_items
                            .iter()
                            .find(|item| item.id == order.item_id)
                            .map(|item| item.index)
                    })
            })
    }

    pub(crate) fn has_detached_generated_box(
        &self,
        host: usize,
        range: &Range<usize>,
    ) -> bool {
        self.generated_box_orders.iter().any(|order| {
            order.host == host && (order.source_at == range.start || order.source_at == range.end)
        })
    }

    pub(crate) fn order_image_items(
        &self,
        source: &Source,
        images: Vec<(usize, usize, InlineBox)>,
    ) -> Option<Vec<InlineBox>> {
        let mut groups = std::collections::BTreeMap::<
            usize,
            (Vec<InlineBox>, Vec<(usize, usize, InlineBox)>),
        >::new();
        for (element, source_at, item) in images {
            groups
                .entry(item.index)
                .or_default()
                .1
                .push((element, source_at, item));
        }
        for item in &self.layout_items {
            groups.entry(item.index).or_default().0.push(item.clone());
        }

        let mut ordered = Vec::with_capacity(self.layout_items.len() + groups.len());
        for (_, (items, images)) in groups {
            if images.is_empty() {
                ordered.extend(items);
                continue;
            }
            if items.is_empty() {
                let mut images = images;
                images.sort_by_key(|(element, source_at, _)| (*source_at, *element));
                ordered.extend(images.into_iter().map(|(_, _, item)| item));
                continue;
            }

            let box_orders = items
                .iter()
                .map(|item| {
                    self.generated_box_orders
                        .iter()
                        .find(|order| order.item_id == item.id)
                })
                .collect::<Vec<_>>();
            if box_orders.iter().all(Option::is_none) {
                let mut images = images;
                images.sort_by_key(|(element, source_at, _)| (*source_at, *element));
                ordered.extend(images.into_iter().map(|(_, _, item)| item));
                ordered.extend(items);
                continue;
            }
            let box_orders = box_orders
                .into_iter()
                .map(|order| order.copied())
                .collect::<Option<Vec<_>>>()?;
            let mut images = images
                .into_iter()
                .map(|(element, source_at, item)| {
                    let mut slot = 0;
                    let mut image_precedes_box = false;
                    for order in &box_orders {
                        let box_precedes_image =
                            self.generated_box_precedes_image(source, *order, element, source_at)?;
                        if box_precedes_image {
                            if image_precedes_box {
                                return None;
                            }
                            slot += 1;
                        } else {
                            image_precedes_box = true;
                        }
                    }
                    Some((slot, source_at, element, item))
                })
                .collect::<Option<Vec<_>>>()?;
            images.sort_by_key(|(slot, source_at, element, _)| (*slot, *source_at, *element));
            let mut next_image = 0;
            for slot in 0..=items.len() {
                while images
                    .get(next_image)
                    .is_some_and(|(image_slot, _, _, _)| *image_slot == slot)
                {
                    ordered.push(images[next_image].3.clone());
                    next_image += 1;
                }
                if let Some(item) = items.get(slot) {
                    ordered.push(item.clone());
                }
            }
            if next_image != images.len() {
                return None;
            }
        }
        Some(ordered)
    }

    fn generated_box_precedes_image(
        &self,
        source: &Source,
        order: GeneratedBoxOrder,
        image_element: usize,
        image_source_at: usize,
    ) -> Option<bool> {
        if image_source_at < order.source_at {
            return Some(false);
        }
        if image_source_at > order.source_at {
            return Some(true);
        }
        let image_is_host_descendant = std::iter::successors(Some(image_element), |&index| {
            source
                .elements
                .get(index)
                .and_then(|element| element.parent)
        })
        .any(|index| index == order.host);
        Some(match order.side {
            Side::Before => order.host <= image_element,
            Side::After => order.host < image_element && !image_is_host_descendant,
        })
    }

    pub(in crate::parley_layout) fn artwork_offset(
        &self,
        source: &Source,
        element: usize,
        visible_offset: usize,
    ) -> usize {
        let mut offset = 0;
        for segment in &self.text.segments {
            if visible_offset <= segment.source.start {
                break;
            }
            offset = segment.offset + visible_offset.min(segment.source.end) - segment.source.start;
        }
        let first = self
            .artwork_edges
            .partition_point(|edge| edge.at < visible_offset);
        for edge in &self.artwork_edges[first..] {
            if edge.at != visible_offset {
                break;
            }
            let precedes = match edge.side {
                Side::Before => edge.host <= element,
                Side::After => {
                    edge.host < element
                        && !std::iter::successors(Some(element), |&index| {
                            source.elements[index].parent
                        })
                        .any(|index| index == edge.host)
                }
            };
            if !precedes {
                break;
            }
            offset = edge.end;
        }
        offset
    }

    fn append_source(&mut self, block: &LayoutBlock<'_>, source: Range<usize>) {
        if source.is_empty() {
            return;
        }
        let offset = self.text.text.len();
        self.runs.extend(slice_runs(block, &source, offset));
        self.text.text.push_str(&block.text[source.clone()]);
        self.text.segments.push(Segment {
            source,
            offset,
            display_end: None,
        });
    }
}

/// Resolve a generated pseudo's width constraint. `fit-content` uses the
/// bounded intrinsic measurement supplied by the caller; it is not a length
/// unit and must not be treated like `auto` when applying min/max constraints.
fn generated_width_dimension(
    value: Option<ImageLength>,
    fit_content: f32,
    width: u32,
    settings: &crate::Settings,
) -> Option<f32> {
    match value? {
        ImageLength::FitContent => Some(fit_content),
        value => value
            .css_length()
            .map(|length| length.box_pixels_with_settings(width, settings)),
    }
}

fn generated_padding(style: &Style, width: u32, settings: &crate::Settings) -> [f32; 4] {
    [
        style.vertical_padding[0],
        style.padding[1],
        style.vertical_padding[1],
        style.padding[0],
    ]
    .map(|length| length.box_pixels_with_settings(width, settings))
}

fn supported_inline_height(value: Option<ImageLength>) -> bool {
    value.is_none_or(|value| {
        matches!(
            value,
            ImageLength::Auto
                | ImageLength::Pixels(_)
                | ImageLength::Physical(_)
                | ImageLength::Fraction(_)
                | ImageLength::Em(_)
                | ImageLength::RootEm(_)
        )
    })
}

/// Apply definite CSS height constraints to generated inline-blocks. A box
/// that would clip its shaped text keeps the ordinary-flow fallback.
fn inline_block_height(
    style: &Style,
    natural: f32,
    vertical_edges: [f32; 2],
    available: u32,
    settings: crate::Settings,
    percentage_height: Option<u32>,
) -> Option<f32> {
    let resolve = |value: Option<ImageLength>| {
        let value = value.filter(|value| !matches!(value, ImageLength::Auto))?;
        let pixels = match value {
            ImageLength::Fraction(fraction) => {
                let height = percentage_height?;
                CssLength::Fraction(fraction).box_pixels_with_settings(height, &settings)
            }
            _ => value
                .css_length()?
                .box_pixels_with_settings(available, &settings),
        };
        Some(pixels)
    };
    let declared = resolve(style.image_height);
    let minimum = resolve(style.min_height);
    let maximum = resolve(style.image_max_height);
    if declared.is_none() && minimum.is_none() && maximum.is_none() {
        return Some(natural);
    }
    let includes_edges = style.box_sizing == BoxSizing::BorderBox
        || settings.inline_block_mode == crate::InlineBlockMode::Flat;
    let content_box = |value: f32| {
        if includes_edges {
            value - vertical_edges[0] - vertical_edges[1]
        } else {
            value
        }
    };
    let declared = declared.map(content_box);
    let minimum = minimum.map(content_box).unwrap_or(0.0);
    let maximum = maximum.map(content_box).unwrap_or(f32::INFINITY);
    // CSS minimum sizing takes precedence when min-height exceeds max-height.
    let resolved = declared.unwrap_or(natural).min(maximum).max(minimum);
    if !resolved.is_finite() || resolved < natural || resolved < 0.0 {
        return None;
    }
    Some(resolved)
}

fn generated_border(style: &Style, settings: &crate::Settings) -> [Stroke; 4] {
    style
        .borders
        .as_ref()
        .map_or([Stroke::default(); 4], |edges| {
            std::array::from_fn(|side| {
                let mut stroke = Stroke::read_with_settings(edges[side], settings);
                if !style.flow.painted {
                    stroke.gray = None;
                }
                stroke
            })
        })
}

fn shift_offset(offset: usize, removed: &Range<usize>) -> usize {
    if offset <= removed.start {
        offset
    } else if offset >= removed.end {
        offset - (removed.end - removed.start)
    } else {
        removed.start
    }
}

fn shift_range(range: &mut Range<usize>, removed: &Range<usize>, len: usize) -> bool {
    if range.end <= removed.start {
        return true;
    }
    if range.start >= removed.end {
        range.start -= len;
        range.end -= len;
        return true;
    }
    if range.start >= removed.start && range.end <= removed.end {
        range.start = removed.start;
        range.end = removed.start;
        return true;
    }
    false
}

fn generated_line_box_height(style: &Style, settings: crate::Settings) -> f32 {
    let font = style.font_pixels(settings).max(1.0);
    let default_spacing = crate::Settings::default().line_height;
    let authored_spacing = style.line_height.unwrap_or_else(|| {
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
    let natural = style
        .line_height_relative
        .and_then(|height| height.pixels(settings))
        .unwrap_or_else(|| {
            font * (authored_spacing * settings.line_height_scale()).clamp(minimum_spacing, 3.0)
        });
    let minimum = style
        .line_height_minimum
        .map(|height| {
            height
                .for_dpi(settings.render_dpi)
                .pixels_with_settings(0, &settings)
        })
        .unwrap_or(0.0)
        .max(0.0);
    natural.max(minimum).max(1.0)
}

fn style_has_box(style: &Style) -> bool {
    style
        .padding
        .iter()
        .chain(style.vertical_padding.iter())
        .any(|length| !length.is_zero())
        || style
            .borders
            .as_ref()
            .is_some_and(|edges| edges.iter().any(|edge| !edge.width.is_zero()))
        || style.background.is_some()
}

fn append_collapsed(text: &mut String, generated: &str, following: &str) {
    let whitespace = |ch: char| ch.is_ascii_whitespace();
    let mut space = false;
    for ch in generated.chars() {
        if ch.is_ascii_whitespace() {
            space = true;
        } else {
            if space && !text.is_empty() && !text.ends_with(whitespace) {
                text.push(' ');
            }
            text.push(ch);
            space = false;
        }
    }
    if space
        && !text.is_empty()
        && !text.ends_with(whitespace)
        && !following.starts_with(whitespace)
    {
        text.push(' ');
    }
}

fn append_block(text: &mut String, generated: &str) {
    let mut collapsed = String::with_capacity(generated.len());
    let mut pending_space = false;
    for ch in generated.chars() {
        if ch.is_ascii_whitespace() {
            pending_space = !collapsed.is_empty();
        } else {
            if pending_space {
                collapsed.push(' ');
                pending_space = false;
            }
            collapsed.push(ch);
        }
    }
    if collapsed.is_empty() {
        return;
    }
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(&collapsed);
    if !text.ends_with('\n') {
        text.push('\n');
    }
}

fn append_inline_block(text: &mut String, generated: &str) {
    let mut collapsed = String::with_capacity(generated.len());
    let mut pending_space = false;
    for ch in generated.chars() {
        if ch.is_ascii_whitespace() {
            pending_space = !collapsed.is_empty();
        } else {
            if pending_space {
                collapsed.push(' ');
                pending_space = false;
            }
            collapsed.push(ch);
        }
    }
    text.push_str(&collapsed);
}
