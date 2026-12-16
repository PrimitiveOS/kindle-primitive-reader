//! Text-only CSS inline blocks. Canonical bytes always remain in the chapter
//! flow. Parley shapes the host and each atomic box independently.
use super::{
    LineIndent, PaintBrush, layout_with_images, layout_with_images_and_alignment_and_indent_ranges,
    layout_with_images_and_alignment_ranges, make_paragraph,
};
use crate::{
    InlineBlockMode, Line, Result, Settings,
    book_style::{BoxMargin, BoxSizing, ImageLength, Style, TextTransform, flow::Display},
    flow_projection::{Affinity, Projection},
    flow_view::{LayoutBlock, LayoutRuby},
    source::{Source, StyledText},
    table_borders::Stroke,
    user_hyphenation::{Opportunities, Rules},
};
use parley::{
    Affinity as TextAffinity, AlignmentRange, BoundingBox, Cursor, FontContext, IndentRange,
    InlineBox, InlineBoxKind, Layout, LayoutContext, PositionedLayoutItem, Selection,
};
use std::{
    collections::{BTreeMap, HashMap},
    ops::Range,
};

pub(super) mod generated;
pub(super) mod initial;
pub(super) mod note_table;
pub(super) mod raw_whitespace;

pub(super) const MAX_CHAPTER_BOXES: usize = 256;
// Synthetic table anchors must preserve their byte slot for source maps and
// inline-box placement without shaping a visible object-replacement glyph.
pub(super) const NESTED_TABLE_ANCHOR: &str = "\u{200b}";
const MAX_PARAGRAPH_BOXES: usize = 16;
const MAX_BOX_BYTES: usize = 16 * 1024;
const MAX_PARAGRAPH_BOX_BYTES: usize = 64 * 1024;
const MAX_FIRST_LETTER_SOURCE_PARTS: usize = 1024;
const MAX_PARAGRAPH_GENERATED_BYTES: usize = 64 * 1024;
const MAX_PARAGRAPH_GENERATED_INSERTIONS: usize = 64;
const MAX_PARAGRAPH_GENERATED_TYPOGRAPHY: usize = 4096;
const INLINE_WRAPPER_START_SPACER_ID: u64 = u64::MAX - 1;
const INLINE_WRAPPER_END_SPACER_ID: u64 = u64::MAX - 2;
const FLOAT_BLOCK_GAP_ID_BASE: u64 = u64::MAX - 192;
const MAX_FLOAT_BLOCK_GAPS: usize = 64;
const INLINE_IMAGE_ID_BASE: u64 = u64::MAX - 4096;
const FLOAT_IMAGE_ANCHOR_ID_BASE: u64 = u64::MAX - 8192;
pub(super) const MAX_INLINE_IMAGE_BOXES: usize = 256;

pub(super) fn inline_image_item_id(illustration: usize) -> Option<u64> {
    INLINE_IMAGE_ID_BASE.checked_sub(u64::try_from(illustration).ok()?)
}

pub(super) fn float_block_gap_id(index: usize) -> Option<u64> {
    let index = u64::try_from(index).ok()?;
    (index < MAX_FLOAT_BLOCK_GAPS as u64)
        .then(|| FLOAT_BLOCK_GAP_ID_BASE.checked_sub(index))
        .flatten()
}

pub(super) fn float_image_anchor_id(index: usize) -> Option<u64> {
    let index = u64::try_from(index).ok()?;
    (index < MAX_INLINE_IMAGE_BOXES as u64)
        .then(|| FLOAT_IMAGE_ANCHOR_ID_BASE.checked_sub(index))
        .flatten()
}

fn float_block_gap_index(id: u64) -> Option<usize> {
    let index = usize::try_from(FLOAT_BLOCK_GAP_ID_BASE.checked_sub(id)?).ok()?;
    (index < MAX_FLOAT_BLOCK_GAPS).then_some(index)
}

pub(super) fn is_float_block_gap(id: u64) -> bool {
    float_block_gap_index(id).is_some()
}

pub(super) fn nested_flow_block_at_gap(
    source: &Source,
    flow_element: usize,
    previous_block: usize,
    next_block: usize,
) -> Option<usize> {
    if previous_block >= next_block {
        return None;
    }
    let previous_element = source.blocks.get(previous_block)?.element;
    let next_element = source.blocks.get(next_block)?.element;
    match (
        element_depth(source, previous_element, flow_element).is_some(),
        element_depth(source, next_element, flow_element).is_some(),
    ) {
        (true, false) => Some(previous_block),
        (false, true) => Some(next_block),
        // The flow item must belong to exactly one adjacent source block. Missing
        // ancestry, duplicate block roots, and common ancestors stay fallback.
        _ => None,
    }
}

/// Interleave source elements within each source block and the gap after that
/// block. The element-count stride keeps every event in a block before its
/// trailing gap and every event in the next block after that gap.
pub(super) fn nested_flow_order_key(
    source_block: usize,
    source_element: Option<usize>,
    gap_after: bool,
    source_element_count: usize,
) -> Option<usize> {
    let stride = source_element_count.checked_add(1)?;
    let within_block = if gap_after {
        source_element_count
    } else {
        let source_element = source_element?;
        if source_element >= source_element_count {
            return None;
        }
        source_element
    };
    source_block.checked_mul(stride)?.checked_add(within_block)
}

pub(super) fn inline_wrapper_spacer_ids(index: usize) -> Option<(u64, u64)> {
    if index >= MAX_PARAGRAPH_BOXES {
        return None;
    }
    let offset = u64::try_from(index).ok()?.checked_mul(2)?;
    Some((
        INLINE_WRAPPER_START_SPACER_ID.checked_sub(offset)?,
        INLINE_WRAPPER_END_SPACER_ID.checked_sub(offset)?,
    ))
}

fn is_inline_wrapper_spacer(id: u64) -> bool {
    id < u64::MAX && id >= u64::MAX.saturating_sub((MAX_PARAGRAPH_BOXES as u64).saturating_mul(2))
}

fn is_float_image_anchor(id: u64) -> bool {
    let minimum = FLOAT_IMAGE_ANCHOR_ID_BASE.saturating_sub(MAX_INLINE_IMAGE_BOXES as u64 - 1);
    (minimum..=FLOAT_IMAGE_ANCHOR_ID_BASE).contains(&id)
}

pub(crate) struct InlineText {
    pub(super) text: String,
    segments: Vec<Segment>,
    pub(crate) boxes: Vec<TextBox>,
    pub(crate) decorations: Vec<InlineDecoration>,
    inline_images: Vec<InlineImageRef>,
    generated: bool,
    detached_initial: bool,
}

#[derive(Clone)]
pub(super) struct InlineImageBox {
    pub(super) source_offset: usize,
    pub(super) element: usize,
    pub(super) illustration: usize,
    pub(super) item: InlineBox,
}

#[derive(Clone, Copy)]
pub(super) struct NestedRasterFloat {
    pub(super) source_offset: usize,
    pub(super) element: usize,
    pub(super) illustration: usize,
    pub(super) display: (u32, u32),
    pub(super) spec: crate::float_layout::Spec,
    pub(super) clear: crate::float_layout::Clear,
}

/// An atomic nested-grid item supplied by reconstructed table-cell layout.
/// `source_offset` is in the current host block's text space; `text_box` owns
/// the nested table's canonical source range and child text map.
pub(super) struct NestedFlowBox {
    pub(super) child_index: usize,
    pub(super) source_offset: usize,
    pub(super) element: usize,
    pub(super) item: InlineBox,
    pub(super) text_box: TextBox,
}

pub(super) struct NestedFlowPlacement {
    pub(super) child_index: usize,
    /// `Some` when this child is placed inside a floated text box. `None`
    /// means it remains an item in the reconstructed table cell itself.
    pub(super) host_range: Option<Range<usize>>,
    pub(super) item_id: u64,
}

#[derive(Clone)]
pub(super) struct InlineImageRef {
    pub(super) id: u64,
    pub(super) source_offset: usize,
    pub(super) illustration: usize,
}

#[derive(Clone)]
pub(crate) struct InlineDecoration {
    /// Source-mapped wrapper text, including whitespace at its wrapped edges.
    pub(crate) source: Range<usize>,
    /// Direct shaped-text range for generated pseudo boxes with no source bytes.
    pub(crate) layout: Option<Range<usize>>,
    /// Generated block pseudos paint one box across the available line width.
    pub(crate) full_width: bool,
    /// The child item's bounds delimit the pseudo box, excluding its margins.
    pub(crate) outer_box: bool,
    /// Inline progression for this wrapper, which can differ from its host paragraph.
    pub(crate) rtl: bool,
    pub(crate) border: [Stroke; 4],
    pub(crate) padding: [f32; 4],
    pub(crate) margin: [f32; 4],
    pub(crate) gray: Option<u8>,
    image_offsets: Vec<usize>,
    /// Atomic child item ids whose painted bounds are inside this wrapper.
    child_boxes: Vec<usize>,
    pub(crate) start_spacer: u64,
    pub(crate) end_spacer: u64,
}

#[derive(Debug)]
pub(crate) struct InlineDecorationFragment {
    pub(crate) x0: f32,
    pub(crate) x1: f32,
    pub(crate) y0: f32,
    pub(crate) y1: f32,
    pub(crate) border: [Stroke; 4],
    pub(crate) gray: Option<u8>,
}

struct Segment {
    /// Byte range in the visible text before boxing.
    source: Range<usize>,
    /// Start in the host shaped text, after removing the boxed bytes.
    offset: usize,
    /// Optional end for one-to-many source projections such as collapsed
    /// canonical whitespace displayed as preserved CSS whitespace.
    display_end: Option<usize>,
}

pub(crate) struct TextBox {
    pub(crate) source: Range<usize>,
    pub(crate) layout: Layout<PaintBrush>,
    pub(crate) ruby: Vec<super::RubyOverlay>,
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(super) size: [f32; 2],
    padding: [f32; 4],
    outer_hit_expansion: [f32; 4],
    border: [Stroke; 4],
    pub(super) margin: [f32; 4],
    gray: Option<u8>,
    floating: bool,
    inline_images: Vec<InlineImageRef>,
    nested_raster_floats: Vec<NestedRasterPlacement>,
    cell_decorations: Vec<InlineDecoration>,
    inner_inline_text: Option<Box<InlineText>>,
}

pub(crate) struct TextBoxSelectionSpan<'a> {
    pub(crate) layout: &'a Layout<PaintBrush>,
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) bytes: Range<usize>,
}

pub(super) struct NestedRasterPlacement {
    pub(super) illustration: usize,
    pub(super) source_offset: usize,
    pub(super) anchor_id: u64,
    pub(super) display: (u32, u32),
    pub(super) spec: crate::float_layout::Spec,
    pub(super) outer_left: i32,
    pub(super) outer_top: f32,
    pub(super) content_left: i32,
    pub(super) content_top: f32,
    pub(super) outer_bottom: f32,
}

pub(super) struct InlineImagePosition {
    pub(super) illustration: usize,
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) width: f32,
    pub(super) rtl: bool,
}

pub(super) struct Plan<'a> {
    pub(super) text: InlineText,
    pub(super) runs: Vec<StyledText>,
    pub(super) items: Vec<InlineBox>,
    pub(super) float_anchors: Vec<FloatAnchor>,
    /// Wrapper spacer boxes retained inside atomic child layouts.
    pub(super) nested_items: usize,
    pub(super) nested_flow_placements: Vec<(usize, usize, u64)>,
    pub(super) typography: Vec<crate::book_style::pseudo::Run<'a>>,
    generated_insertions: Vec<GeneratedInsertion<'a>>,
    next_generated_insertion: usize,
    generated_suffix: Option<GeneratedSuffix<'a>>,
}

#[derive(Clone, Copy)]
pub(super) struct FloatAnchor {
    pub(super) box_id: usize,
    pub(super) element: usize,
    pub(super) item_id: u64,
    pub(super) source_offset: usize,
    pub(super) spec: crate::float_layout::Spec,
    pub(super) clear: crate::float_layout::Clear,
}

struct GeneratedEdges<'a> {
    prefix: String,
    prefix_typography: Vec<crate::book_style::pseudo::Run<'a>>,
    prefix_hosts: Vec<usize>,
    insertions: Vec<GeneratedInsertion<'a>>,
    suffix: String,
    suffix_start: usize,
    suffix_typography: Vec<crate::book_style::pseudo::Run<'a>>,
    suffix_hosts: Vec<usize>,
}

struct GeneratedInsertion<'a> {
    /// Source boundary before which the generated text is inserted.
    source_at: usize,
    text: String,
    typography: Vec<crate::book_style::pseudo::Run<'a>>,
    hosts: Vec<usize>,
}

struct GeneratedSuffix<'a> {
    text: String,
    source_start: usize,
    typography: Vec<crate::book_style::pseudo::Run<'a>>,
}

pub(super) fn projected_ruby<'a>(
    block: &LayoutBlock<'a>,
    text: &InlineText,
) -> Option<Vec<LayoutRuby<'a>>> {
    block
        .ruby
        .iter()
        .filter(|annotation| {
            !text.boxes.iter().any(|child| {
                child.source.start <= annotation.bytes.start
                    && annotation.bytes.end <= child.source.end
            })
        })
        .map(|mut annotation| {
            let mut ranges = text.layout_spans(&annotation.bytes);
            let bytes = ranges.next()?;
            if ranges.next().is_some() || bytes.len() != annotation.bytes.len() {
                return None;
            }
            annotation.bytes = bytes;
            Some(annotation)
        })
        .collect()
}

fn slice_runs(block: &LayoutBlock<'_>, range: &Range<usize>, offset: usize) -> Vec<StyledText> {
    let first = block
        .styled_text
        .partition_point(|run| run.bytes.end <= range.start);
    block.styled_text[first..]
        .iter()
        .take_while(|run| run.bytes.start < range.end)
        .map(|run| StyledText {
            bytes: offset + run.bytes.start.max(range.start) - range.start
                ..offset + run.bytes.end.min(range.end) - range.start,
            element: run.element,
            language: run.language,
            hyphenation_language: run.hyphenation_language,
            preserve_whitespace: run.preserve_whitespace,
        })
        .collect()
}

fn intersection(a: &Range<usize>, b: &Range<usize>) -> Option<Range<usize>> {
    let first = a.start.max(b.start);
    let last = a.end.min(b.end);
    (first < last).then_some(first..last)
}

impl Segment {
    fn layout(&self) -> Range<usize> {
        self.offset
            ..self
                .display_end
                .unwrap_or_else(|| self.offset + self.source.len())
    }

    fn source_at_layout(&self, offset: usize, affinity: Affinity) -> Option<usize> {
        let layout = self.layout();
        if offset < layout.start || offset > layout.end {
            return None;
        }
        if layout.len() == self.source.len() {
            return Some(self.source.start + offset - layout.start);
        }
        if offset == layout.start {
            return Some(self.source.start);
        }
        if offset == layout.end {
            return Some(self.source.end);
        }
        Some(match affinity {
            Affinity::Before => self.source.start,
            Affinity::After => self.source.end,
        })
    }

    fn layout_at_source(&self, offset: usize, affinity: Affinity) -> Option<usize> {
        if offset < self.source.start || offset > self.source.end {
            return None;
        }
        let layout = self.layout();
        if layout.len() == self.source.len() {
            return Some(layout.start + offset - self.source.start);
        }
        if self.source.is_empty() {
            return Some(match affinity {
                Affinity::Before => layout.start,
                Affinity::After => layout.end,
            });
        }
        if offset == self.source.start {
            return Some(layout.start);
        }
        if offset == self.source.end {
            return Some(layout.end);
        }
        None
    }
}

impl InlineText {
    #[cfg(test)]
    pub(crate) fn nested_ruby_overlays(&self) -> Vec<&super::RubyOverlay> {
        fn collect<'a>(text: &'a InlineText, overlays: &mut Vec<&'a super::RubyOverlay>) {
            for child in &text.boxes {
                overlays.extend(&child.ruby);
                if let Some(inner) = child.inner_inline_text.as_deref() {
                    collect(inner, overlays);
                }
            }
        }

        let mut overlays = Vec::new();
        collect(self, &mut overlays);
        overlays
    }

    pub(crate) fn layout_spans(
        &self,
        source: &Range<usize>,
    ) -> impl Iterator<Item = Range<usize>> + '_ {
        let mut spans = Vec::<Range<usize>>::new();
        let mut source_end = None;
        for segment in &self.segments {
            let Some(clipped) = intersection(&segment.source, source) else {
                continue;
            };
            let layout = segment.layout();
            let (left, right) = if layout.len() == segment.source.len() {
                let left = layout.start + clipped.start - segment.source.start;
                (left, left + clipped.len())
            } else if clipped == segment.source {
                (layout.start, layout.end)
            } else {
                continue;
            };
            if source_end == Some(clipped.start)
                && let Some(previous) = spans.last_mut()
                && previous.end == left
            {
                previous.end = right;
            } else {
                spans.push(left..right);
            }
            source_end = Some(clipped.end);
        }
        spans.into_iter()
    }

    /// Rebase this projected text map through an earlier source projection.
    /// `projection` maps canonical source bytes to this map's input text;
    /// this map then maps those intermediate bytes to its final layout text.
    /// Source spans removed by either projection remain unmapped.
    pub(super) fn rebase_source_map_through(&mut self, projection: &InlineText) -> Option<()> {
        let mut composed = Vec::new();
        for source in &projection.segments {
            let intermediate = source.layout();
            if intermediate.len() != source.source.len() {
                return None;
            }
            for layout in &self.segments {
                if layout.layout().len() != layout.source.len() {
                    return None;
                }
                let Some(overlap) = intersection(&intermediate, &layout.source) else {
                    continue;
                };
                let source_start = source
                    .source
                    .start
                    .checked_add(overlap.start.checked_sub(intermediate.start)?)?;
                let source_end = source_start.checked_add(overlap.len())?;
                let offset = layout
                    .offset
                    .checked_add(overlap.start.checked_sub(layout.source.start)?)?;
                let end = offset.checked_add(overlap.len())?;
                if end > self.text.len()
                    || !self.text.is_char_boundary(offset)
                    || !self.text.is_char_boundary(end)
                    || composed.len() >= MAX_FIRST_LETTER_SOURCE_PARTS
                {
                    return None;
                }
                composed.push(Segment {
                    source: source_start..source_end,
                    offset,
                    display_end: None,
                });
            }
        }
        composed.sort_unstable_by_key(|segment| (segment.source.start, segment.source.end));
        if composed.windows(2).any(|pair| {
            pair[0].source.end > pair[1].source.start || pair[0].layout().end > pair[1].offset
        }) {
            return None;
        }
        self.segments = composed;
        Some(())
    }

    fn source_range_for_layout(&self, range: &Range<usize>) -> Option<Range<usize>> {
        if range.start > range.end || range.end > self.text.len() {
            return None;
        }
        if range.is_empty() {
            let before = self.visible_offset(range.start, Affinity::Before)?;
            let after = self.visible_offset(range.start, Affinity::After)?;
            return (before == after).then_some(before..before);
        }
        let mut layout_at = range.start;
        let mut source_start = None;
        let mut source_end = None;
        for segment in &self.segments {
            let segment_layout = segment.layout();
            let Some(overlap) = intersection(&segment_layout, range) else {
                continue;
            };
            if overlap.start != layout_at {
                return None;
            }
            let start = segment.source_at_layout(overlap.start, Affinity::After)?;
            let end = segment.source_at_layout(overlap.end, Affinity::Before)?;
            if source_end.is_some_and(|previous| previous != start) {
                return None;
            }
            source_start.get_or_insert(start);
            source_end = Some(end);
            layout_at = overlap.end;
            if layout_at == range.end {
                break;
            }
        }
        if layout_at != range.end {
            return None;
        }
        Some(source_start?..source_end?)
    }

    fn rebase_box_sources_through(&mut self, projection: &InlineText) -> Option<()> {
        self.rebase_box_sources_through_skipping_inner(projection, &[])
    }

    fn rebase_box_sources_through_skipping_inner(
        &mut self,
        projection: &InlineText,
        independent_inner_boxes: &[usize],
    ) -> Option<()> {
        for (index, child) in self.boxes.iter_mut().enumerate() {
            child.source = projection.source_range_for_layout(&child.source)?;
            if !independent_inner_boxes.contains(&index)
                && let Some(inner) = child.inner_inline_text.as_deref_mut()
            {
                inner.rebase_box_sources_through(projection)?;
            }
        }
        Some(())
    }

    /// Convert canonical segment sources to offsets local to an owning text
    /// box, as required by `TextBox::selection_spans`.
    pub(super) fn localize_source_segments(&mut self, base: usize) -> Option<()> {
        for segment in &mut self.segments {
            segment.source.start = segment.source.start.checked_sub(base)?;
            segment.source.end = segment.source.end.checked_sub(base)?;
        }
        Some(())
    }

    /// Map a source range to one host-layout range when omitted atomic children
    /// are adjacent in layout order. A pseudo range may cross child boxes: each
    /// child is styled locally while surrounding host pieces join after projection.
    pub(crate) fn layout_covering_span(&self, source: &Range<usize>) -> Option<Range<usize>> {
        let mut spans = self.layout_spans(source);
        let mut covering = spans.next()?;
        for span in spans {
            if covering.end != span.start {
                return None;
            }
            covering.end = span.end;
        }
        Some(covering)
    }

    /// Confirm that a source range survives either in the projected host text
    /// or in one of the atomic child layouts. Pseudo ranges may cross several
    /// inline-blocks, so a single child need not own the whole range.
    fn source_range_is_mapped_or_boxed(&self, source: &Range<usize>) -> bool {
        if source.start >= source.end {
            return false;
        }
        let mut ranges = Vec::with_capacity(32);
        for range in self
            .segments
            .iter()
            .filter_map(|segment| intersection(&segment.source, source))
            .chain(
                self.boxes
                    .iter()
                    .filter_map(|child| intersection(&child.source, source)),
            )
        {
            if ranges.len() == MAX_FIRST_LETTER_SOURCE_PARTS {
                return false;
            }
            ranges.push(range);
        }
        ranges.sort_unstable_by_key(|range| (range.start, range.end));

        let mut covered_until = source.start;
        for range in ranges {
            if range.start > covered_until {
                return false;
            }
            covered_until = covered_until.max(range.end);
            if covered_until >= source.end {
                return true;
            }
        }
        false
    }

    pub(crate) fn visible_offset(&self, offset: usize, affinity: Affinity) -> Option<usize> {
        if self.generated
            && offset < self.text.len()
            && !self
                .segments
                .iter()
                .any(|part| part.layout().contains(&offset))
        {
            return None;
        }
        let mut matches = self
            .segments
            .iter()
            .filter_map(|part| part.source_at_layout(offset, affinity));
        match affinity {
            Affinity::Before => matches.next(),
            Affinity::After => matches.next_back(),
        }
    }

    pub(super) fn layout_offset(&self, offset: usize, affinity: Affinity) -> Option<usize> {
        let mut matches = self
            .segments
            .iter()
            .filter_map(|part| part.layout_at_source(offset, affinity));
        match affinity {
            Affinity::Before => matches.next(),
            Affinity::After => matches.next_back(),
        }
    }

    pub(super) fn illustration_for_image_box(&self, id: u64) -> Option<usize> {
        self.inline_images
            .iter()
            .find(|image| image.id == id)
            .map(|image| image.illustration)
    }

    pub(super) fn nested_image_positions(
        &self,
        line: &parley::Line<'_, PaintBrush>,
    ) -> Vec<InlineImagePosition> {
        let mut positions = Vec::new();
        for item in line.items() {
            let PositionedLayoutItem::InlineBox(item) = item else {
                continue;
            };
            let Ok(index) = usize::try_from(item.id) else {
                continue;
            };
            let Some(child) = self.boxes.get(index) else {
                continue;
            };
            collect_nested_image_positions(child, child.x, child.y, &mut positions);
        }
        positions
    }

    pub(super) fn nested_raster_float_positions(&self) -> Vec<(&NestedRasterPlacement, f32, f32)> {
        let mut positions = Vec::new();
        for child in &self.boxes {
            collect_nested_raster_float_positions(child, child.x, child.y, &mut positions);
        }
        positions
    }

    pub(super) fn nested_source_top(&self, source_offset: usize) -> Option<f32> {
        self.boxes
            .iter()
            .find_map(|child| child.source_top(source_offset).map(|top| child.y + top))
    }

    pub(super) fn project_line(
        &mut self,
        output: &mut Line,
        line: &parley::Line<'_, PaintBrush>,
        view: &Projection<'_>,
        first_line: bool,
    ) -> Result<()> {
        let range = line.text_range();
        let (spans, missing_glyphs) = self.source_spans_for_line(line, first_line);
        output.missing_glyphs += missing_glyphs;
        let canonical = spans
            .into_iter()
            .map(|span| {
                view.source_spans(span)
                    .ok_or("Invalid inline box source boundaries")
            })
            .collect::<std::result::Result<Vec<_>, _>>()?;
        output.set_source_spans(canonical.into_iter().flatten(), || {
            self.visible_offset(range.start, Affinity::After)
                .or_else(|| {
                    self.generated.then(|| {
                        self.segments
                            .iter()
                            .find(|part| part.offset >= range.end)
                            .map_or(view.text().len(), |part| part.source.start)
                    })
                })
                .and_then(|offset| view.source_offset(offset, Affinity::After))
                .unwrap_or(0)
        });
        Ok(())
    }

    /// Return ranges in the joined paragraph's byte space. Joined paragraphs
    /// need their owner note to map these ranges back to their original blocks.
    pub(super) fn joined_source_spans(
        &mut self,
        output: &mut Line,
        line: &parley::Line<'_, PaintBrush>,
        first_line: bool,
    ) -> Vec<Range<usize>> {
        let (spans, missing_glyphs) = self.source_spans_for_line(line, first_line);
        output.missing_glyphs += missing_glyphs;
        spans
    }

    fn source_spans_for_line(
        &mut self,
        line: &parley::Line<'_, PaintBrush>,
        first_line: bool,
    ) -> (Vec<Range<usize>>, usize) {
        let range = line.text_range();
        let mut spans: Vec<_> = self
            .segments
            .iter()
            .filter_map(|part| {
                let clipped = intersection(&part.layout(), &range)?;
                let start = part.source_at_layout(clipped.start, Affinity::After)?;
                let end = part.source_at_layout(clipped.end, Affinity::Before)?;
                Some(start..end)
            })
            .collect();
        if self.detached_initial && first_line {
            let initial = &self.boxes[0];
            spans.push(initial.source.clone());
        }
        let mut missing_glyphs = if self.detached_initial && first_line {
            self.boxes[0].missing_glyphs()
        } else {
            0
        };
        for item in line.items() {
            if let PositionedLayoutItem::InlineBox(item) = item {
                if self.inline_images.iter().any(|image| image.id == item.id)
                    || is_inline_wrapper_spacer(item.id)
                    || is_float_block_gap(item.id)
                    || is_float_image_anchor(item.id)
                    || item.id == u64::MAX
                {
                    continue;
                }
                let Ok(index) = usize::try_from(item.id) else {
                    continue;
                };
                let Some(child) = self.boxes.get_mut(index) else {
                    // Nested flow items are mapped through their host table
                    // placement, not through this inline text box array.
                    continue;
                };
                if !child.floating {
                    child.x =
                        item.x + child.margin[3] + child.border[3].width as f32 + child.padding[3];
                    child.y =
                        item.y + child.margin[0] + child.border[0].width as f32 + child.padding[0];
                }
                spans.push(child.source.clone());
                missing_glyphs += child.missing_glyphs();
            }
        }
        spans.sort_unstable_by_key(|span| span.start);
        (spans, missing_glyphs)
    }

    pub(super) fn initial_bounds(&self) -> Option<Range<f32>> {
        self.detached_initial
            .then(|| self.boxes[0].painted_bounds().1)
    }

    /// Block-axis bounds used by interactive hit testing. Inline table margins
    /// can move cell text outside the paragraph's line metrics, while the cell
    /// remains visible and selectable at its painted position.
    pub(super) fn hit_bounds(&self) -> Option<Range<f32>> {
        fn include(bounds: &mut Option<Range<f32>>, candidate: Range<f32>) {
            if !candidate.start.is_finite() || !candidate.end.is_finite() {
                return;
            }
            *bounds = Some(bounds.take().map_or(candidate.clone(), |current| {
                current.start.min(candidate.start)..current.end.max(candidate.end)
            }));
        }

        fn collect(text: &InlineText, parent_y: f32, bounds: &mut Option<Range<f32>>) {
            for child in &text.boxes {
                let painted = child.painted_bounds().1;
                include(bounds, parent_y + painted.start..parent_y + painted.end);
                for line in child.layout.lines() {
                    let metrics = line.metrics();
                    include(
                        bounds,
                        parent_y + child.y + metrics.content_block_min_coord
                            ..parent_y + child.y + metrics.content_block_max_coord,
                    );
                }
                if let Some(inner) = child.inner_inline_text.as_deref() {
                    collect(inner, parent_y + child.y, bounds);
                }
            }
        }

        let mut bounds = None;
        collect(self, 0.0, &mut bounds);
        bounds
    }

    pub(super) fn detached_initial_boxes(&self) -> &[TextBox] {
        if self.detached_initial {
            self.boxes.get(..1).unwrap_or_default()
        } else {
            &[]
        }
    }

    pub(super) fn attach_inline_images(&mut self, images: &[InlineImageBox]) -> Option<()> {
        if self.inline_images.len().checked_add(images.len())? > MAX_INLINE_IMAGE_BOXES {
            return None;
        }
        for image in images {
            if self
                .inline_images
                .iter()
                .any(|attached| attached.id == image.item.id)
            {
                return None;
            }
            self.inline_images.push(InlineImageRef {
                id: image.item.id,
                source_offset: image.source_offset,
                illustration: image.illustration,
            });
        }
        Some(())
    }
}

#[cfg(test)]
mod generated_child_typography_tests {
    use super::{GeneratedInsertion, generated_typography_for_child};
    use crate::book_style::{Style, pseudo::Run};

    #[test]
    fn source_typography_splits_around_nested_generated_text() {
        let style = Style::default();
        let source = [Run {
            bytes: 2..8,
            style: &style,
            host: Some(4),
        }];
        let insertions = [GeneratedInsertion {
            source_at: 5,
            text: "note".to_owned(),
            typography: Vec::new(),
            hosts: Vec::new(),
        }];

        let projected = generated_typography_for_child(&source, &(0..10), &insertions).unwrap();

        assert_eq!(projected.len(), 2);
        assert_eq!(projected[0].bytes, 2..5);
        assert_eq!(projected[1].bytes, 9..12);
        assert!(projected.iter().all(|run| run.host == Some(4)));
    }

    #[test]
    fn source_typography_excludes_nested_insertions_at_edges_and_shared_boundaries() {
        let style = Style::default();
        let source = [Run {
            bytes: 5..10,
            style: &style,
            host: Some(9),
        }];
        let insertions = [
            GeneratedInsertion {
                source_at: 5,
                text: "pre".to_owned(),
                typography: Vec::new(),
                hosts: Vec::new(),
            },
            GeneratedInsertion {
                source_at: 7,
                text: "a".to_owned(),
                typography: Vec::new(),
                hosts: Vec::new(),
            },
            GeneratedInsertion {
                source_at: 7,
                text: "b".to_owned(),
                typography: Vec::new(),
                hosts: Vec::new(),
            },
            GeneratedInsertion {
                source_at: 10,
                text: "end".to_owned(),
                typography: Vec::new(),
                hosts: Vec::new(),
            },
        ];

        let projected = generated_typography_for_child(&source, &(0..16), &insertions).unwrap();

        assert_eq!(projected.len(), 2);
        assert_eq!(projected[0].bytes, 8..10);
        assert_eq!(projected[1].bytes, 12..15);
        assert!(projected.iter().all(|run| run.host == Some(9)));
    }
}

#[cfg(test)]
mod projected_source_map_tests {
    use super::{InlineText, Segment};
    use std::ops::Range;

    fn text(text: &str, segments: &[(Range<usize>, usize)]) -> InlineText {
        InlineText {
            text: text.to_owned(),
            segments: segments
                .iter()
                .map(|(source, offset)| Segment {
                    source: source.clone(),
                    offset: *offset,
                    display_end: None,
                })
                .collect(),
            boxes: Vec::new(),
            decorations: Vec::new(),
            inline_images: Vec::new(),
            generated: false,
            detached_initial: false,
        }
    }

    #[test]
    fn composes_source_ranges_across_an_atomic_child_and_inserted_layout_prefix() {
        let projection = text("ab\u{fffc}cde", &[(0..2, 0), (2..5, 5)]);
        let mut generated = text("xxxxab\u{fffc}cde", &[(0..2, 4), (5..8, 9)]);

        generated
            .rebase_source_map_through(&projection)
            .expect("source ranges should compose around the child box");

        assert_eq!(
            generated.layout_spans(&(0..5)).collect::<Vec<_>>(),
            [4..6, 9..12]
        );
        assert!(generated.layout_covering_span(&(0..5)).is_none());
    }

    #[test]
    fn rejects_overlapping_composed_source_or_layout_ranges() {
        let projection = text("abcd", &[(0..4, 0)]);
        let mut generated = text("abcd", &[(0..3, 0), (2..4, 2)]);

        assert!(generated.rebase_source_map_through(&projection).is_none());
    }
}

fn collect_nested_image_positions(
    child: &TextBox,
    origin_x: f32,
    origin_y: f32,
    positions: &mut Vec<InlineImagePosition>,
) {
    for image in child.nested_raster_floats() {
        positions.push(InlineImagePosition {
            illustration: image.illustration,
            x: origin_x + image.content_left as f32,
            y: origin_y + image.content_top,
            width: image.display.0 as f32,
            rtl: false,
        });
    }
    for line in child.layout.lines() {
        for item in line.items() {
            let PositionedLayoutItem::InlineBox(item) = item else {
                continue;
            };
            if let Some(image) = child.inline_images.iter().find(|image| image.id == item.id) {
                positions.push(InlineImagePosition {
                    illustration: image.illustration,
                    x: origin_x + item.x,
                    y: origin_y + item.y,
                    width: item.width,
                    rtl: child.layout.is_rtl(),
                });
                continue;
            }
            let Some(inner) = child.inner_inline_text.as_deref() else {
                continue;
            };
            if let Some(image) = inner.inline_images.iter().find(|image| image.id == item.id) {
                positions.push(InlineImagePosition {
                    illustration: image.illustration,
                    x: origin_x + item.x,
                    y: origin_y + item.y,
                    width: item.width,
                    rtl: child.layout.is_rtl(),
                });
                continue;
            }
            let Ok(index) = usize::try_from(item.id) else {
                continue;
            };
            let Some(nested) = inner.boxes.get(index) else {
                continue;
            };
            collect_nested_image_positions(
                nested,
                origin_x + nested.x,
                origin_y + nested.y,
                positions,
            );
        }
    }
}

fn collect_nested_raster_float_positions<'a>(
    child: &'a TextBox,
    origin_x: f32,
    origin_y: f32,
    positions: &mut Vec<(&'a NestedRasterPlacement, f32, f32)>,
) {
    positions.extend(
        child
            .nested_raster_floats()
            .iter()
            .map(|image| (image, origin_x, origin_y)),
    );
    if let Some(inner) = child.inner_inline_text.as_deref() {
        for nested in &inner.boxes {
            collect_nested_raster_float_positions(
                nested,
                origin_x + nested.x,
                origin_y + nested.y,
                positions,
            );
        }
    }
}

impl TextBox {
    pub(super) fn set_float_position(&mut self, x: f32, y: f32) {
        self.x = x;
        self.y = y;
    }

    pub(super) fn nested_raster_floats(&self) -> &[NestedRasterPlacement] {
        &self.nested_raster_floats
    }

    pub(crate) fn inner_initial_letters(&self) -> &[TextBox] {
        self.inner_inline_text
            .as_deref()
            .map_or(&[], InlineText::detached_initial_boxes)
    }

    pub(crate) fn inner_initial_at(&self, x: f32, y: f32) -> Option<&TextBox> {
        self.inner_initial_letters()
            .iter()
            .find(|initial| initial.hit_layout(x, y))
    }

    fn hit_layout(&self, x: f32, y: f32) -> bool {
        (self.x..self.x + self.layout.width()).contains(&x)
            && (self.y..self.y + self.layout.height()).contains(&y)
    }

    pub(super) fn inner_boxes(&self) -> &[TextBox] {
        self.inner_inline_text
            .as_deref()
            .filter(|inline| !inline.detached_initial)
            .map_or(&[], |inline| inline.boxes.as_slice())
    }

    #[cfg(test)]
    pub(crate) fn inner_layout_text(&self) -> Option<&str> {
        self.inner_inline_text
            .as_deref()
            .map(|inline| inline.text.as_str())
    }

    #[cfg(test)]
    pub(crate) fn inner_layout_spans(&self, local: Range<usize>) -> Vec<Range<usize>> {
        self.inner_inline_text
            .as_deref()
            .map_or_else(Vec::new, |inline| inline.layout_spans(&local).collect())
    }

    pub(crate) fn selection_spans(&self, local: Range<usize>) -> Vec<TextBoxSelectionSpan<'_>> {
        let Some(inner) = self.inner_inline_text.as_deref() else {
            return vec![TextBoxSelectionSpan {
                layout: &self.layout,
                x: 0.0,
                y: 0.0,
                bytes: local,
            }];
        };
        if !inner.detached_initial {
            let mut spans = inner
                .layout_spans(&local)
                .map(|bytes| TextBoxSelectionSpan {
                    layout: &self.layout,
                    x: 0.0,
                    y: 0.0,
                    bytes,
                })
                .collect::<Vec<_>>();
            let Some(source_start) = self.source.start.checked_add(local.start) else {
                return Vec::new();
            };
            let Some(source_end) = self.source.start.checked_add(local.end) else {
                return Vec::new();
            };
            let source_range = source_start..source_end;
            for child in &inner.boxes {
                if let Some(part) = child.local_span(&source_range) {
                    spans.extend(child.selection_spans(part).into_iter().map(|mut span| {
                        span.x += child.x;
                        span.y += child.y;
                        span
                    }));
                }
            }
            return spans;
        }
        let initial_layout = inner;
        let Some(initial) = initial_layout.detached_initial_boxes().first() else {
            return Vec::new();
        };
        let mut spans = Vec::with_capacity(2);
        if let Some(bytes) = intersection(&local, &initial.source) {
            spans.push(TextBoxSelectionSpan {
                layout: &initial.layout,
                x: initial.x,
                y: initial.y,
                bytes: bytes.start - initial.source.start..bytes.end - initial.source.start,
            });
        }
        let body_start = local.start.max(initial.source.end);
        if body_start < local.end {
            for bytes in initial_layout.layout_spans(&(body_start..local.end)) {
                spans.push(TextBoxSelectionSpan {
                    layout: &self.layout,
                    x: 0.0,
                    y: 0.0,
                    bytes,
                });
            }
        }
        spans
    }

    pub(super) fn content_height(&self) -> f32 {
        self.size[1]
    }

    /// Apply collapsed paragraph gaps inside a floated text box. Inline images,
    /// raster-float placements, and ruby overlays move with the shifted lines;
    /// a gap at the start of a source-mapped nested table moves that table and
    /// its following flow exactly. Other gaps retain bounded line movement.
    /// The box's own border and padding stay attached to its content.
    pub(super) fn shift_float_flow_gaps(&mut self, gaps: &[(u64, f32, usize)]) -> Option<()> {
        let source_map = self.inner_inline_text.as_deref();
        if gaps.is_empty()
            || !self.cell_decorations.is_empty()
            || source_map.is_some_and(|inner| {
                inner.detached_initial
                    || inner.boxes.iter().any(|child| child.floating)
                    || inner
                        .decorations
                        .iter()
                        .any(|decoration| !decoration.child_boxes.is_empty())
            })
            || source_map.is_none() && self.layout.text_len() != self.source.len()
        {
            return None;
        }

        let mut expected = gaps
            .iter()
            .map(|(id, _, _)| *id)
            .collect::<std::collections::HashSet<_>>();
        if expected.len() != gaps.len()
            || self
                .inline_images
                .iter()
                .any(|image| !expected.insert(image.id))
            || self
                .nested_raster_floats
                .iter()
                .any(|placement| !expected.insert(placement.anchor_id))
        {
            return None;
        }
        if let Some(source_map) = source_map {
            let mut decoration_ids = std::collections::HashSet::new();
            for decoration in &source_map.decorations {
                decoration_ids.insert(decoration.start_spacer);
                decoration_ids.insert(decoration.end_spacer);
            }
            if decoration_ids.iter().any(|id| !expected.insert(*id)) {
                return None;
            }
            for index in 0..source_map.boxes.len() {
                if !expected.insert(u64::try_from(index).ok()?) {
                    return None;
                }
            }
        }
        let mut found = std::collections::HashSet::with_capacity(expected.len());
        let mut other_flow_gaps = std::collections::HashSet::new();
        for item in self.layout.lines().flat_map(|line| line.items()) {
            let PositionedLayoutItem::InlineBox(item) = item else {
                continue;
            };
            if is_float_block_gap(item.id) && !expected.contains(&item.id) {
                if !other_flow_gaps.insert(item.id) {
                    return None;
                }
                continue;
            }
            if !expected.contains(&item.id) || !found.insert(item.id) {
                return None;
            }
        }
        if found != expected {
            return None;
        }

        let mut shifted_nested_children = Vec::new();
        for &(id, requested, source_offset) in gaps {
            let source_offset = source_offset.checked_sub(self.source.start)?;
            let nested_child_id = if let Some(inner) = source_map {
                if inner.boxes.iter().any(|child| {
                    child.source.start < source_offset && source_offset < child.source.end
                }) {
                    return None;
                }
                let mut adjacent_children = inner.boxes.iter().enumerate().filter(|(_, child)| {
                    if child.inner_inline_text.is_none() || child.source.start < source_offset {
                        return false;
                    }
                    inner
                        .text
                        .get(source_offset..child.source.start)
                        .is_some_and(|gap| gap.chars().all(char::is_whitespace))
                });
                match (adjacent_children.next(), adjacent_children.next()) {
                    (None, None) => None,
                    (Some((index, _)), None) => Some(u64::try_from(index).ok()?),
                    _ => return None,
                }
            } else {
                None
            };
            let local_offset = if let Some(source_map) = source_map {
                source_map.layout_offset(source_offset, crate::flow_projection::Affinity::After)?
            } else {
                source_offset
            };
            if local_offset > self.layout.text_len()
                || source_map.is_some_and(|inner| !inner.text.is_char_boundary(local_offset))
                || self
                    .nested_raster_floats
                    .iter()
                    .any(|placement| placement.source_offset <= local_offset)
            {
                return None;
            }
            let (anchor, offset) = if let Some(child_id) = nested_child_id {
                self.layout.shift_inline_box(child_id, requested)?;
                shifted_nested_children.push(usize::try_from(child_id).ok()?);
                self.layout
                    .shift_lines_after_inline_box_exact(child_id, requested)?
            } else {
                self.layout.shift_lines_after_inline_box(id, requested)?
            };
            if let Some(inner) = source_map {
                shifted_nested_children.extend(
                    inner
                        .boxes
                        .iter()
                        .enumerate()
                        .filter(|(_, child)| {
                            !child.floating && child.source.start >= source_offset
                        })
                        .map(|(index, _)| index),
                );
            }
            for overlay in &mut self.ruby {
                if overlay.line > anchor {
                    overlay.y += offset;
                    overlay.top += offset;
                    overlay.bottom += offset;
                }
            }
            for placement in self
                .nested_raster_floats
                .iter_mut()
                .filter(|placement| placement.source_offset > local_offset)
            {
                placement.outer_top += offset;
                placement.content_top += offset;
                placement.outer_bottom += offset;
            }
        }
        if let Some(source_map) = self.inner_inline_text.as_deref_mut() {
            shifted_nested_children.sort_unstable();
            shifted_nested_children.dedup();
            for index in shifted_nested_children {
                let id = u64::try_from(index).ok()?;
                let position = self.layout.lines().flat_map(|line| line.items()).find_map(
                    |item| match item {
                        PositionedLayoutItem::InlineBox(item) if item.id == id => {
                            Some((item.x, item.y))
                        }
                        _ => None,
                    },
                )?;
                let child = source_map.boxes.get_mut(index)?;
                child.x =
                    position.0 + child.margin[3] + child.border[3].width as f32 + child.padding[3];
                child.y =
                    position.1 + child.margin[0] + child.border[0].width as f32 + child.padding[0];
            }
        }
        self.size[1] = self
            .nested_raster_floats
            .iter()
            .map(|placement| placement.outer_bottom)
            .fold(self.layout.height(), f32::max);
        Some(())
    }

    pub(super) fn outer_width(&self) -> f32 {
        self.size[0]
            + self.padding[1]
            + self.padding[3]
            + self.border[1].width as f32
            + self.border[3].width as f32
            + self.margin[1]
            + self.margin[3]
    }

    pub(crate) fn inner_decoration_fragments(&self) -> Vec<InlineDecorationFragment> {
        let mut fragments = self
            .inner_inline_text
            .as_ref()
            .map_or_else(Vec::new, |inline| inline.decoration_fragments(&self.layout));
        if !self.cell_decorations.is_empty() {
            let inline = InlineText {
                text: String::new(),
                segments: Vec::new(),
                boxes: Vec::new(),
                decorations: self.cell_decorations.clone(),
                inline_images: Vec::new(),
                generated: false,
                detached_initial: false,
            };
            fragments.extend(inline.decoration_fragments(&self.layout));
        }
        fragments
    }

    fn missing_glyphs(&self) -> usize {
        let own = self
            .layout
            .lines()
            .flat_map(|line| line.items())
            .filter_map(|item| match item {
                PositionedLayoutItem::GlyphRun(run) => Some(
                    run.positioned_glyphs()
                        .filter(|glyph| glyph.id == 0)
                        .count(),
                ),
                _ => None,
            })
            .sum::<usize>();
        own + self
            .inner_initial_letters()
            .iter()
            .map(TextBox::missing_glyphs)
            .sum::<usize>()
            + self
                .inner_boxes()
                .iter()
                .map(TextBox::missing_glyphs)
                .sum::<usize>()
    }

    pub(crate) fn hit(&self, x: f32, y: f32) -> bool {
        let local_x = x - self.x;
        let local_y = y - self.y;
        let inside_box =
            (self.x - self.padding[3] - self.border[3].width as f32 - self.outer_hit_expansion[3]
                ..self.x
                    + self.size[0]
                    + self.padding[1]
                    + self.border[1].width as f32
                    + self.outer_hit_expansion[1])
                .contains(&x)
                && (self.y
                    - self.padding[0]
                    - self.border[0].width as f32
                    - self.outer_hit_expansion[0]
                    ..self.y
                        + self.size[1]
                        + self.padding[2]
                        + self.border[2].width as f32
                        + self.outer_hit_expansion[2])
                    .contains(&y);
        // Nested table row heights can be shorter than their painted glyph
        // ink. The renderer does not clip that overflow, so keep the visible
        // text interactive and let hit testing descend through its owner box.
        let inside_ink = self.layout.lines().any(|line| {
            let metrics = line.metrics();
            (metrics.inline_min_coord..metrics.inline_max_coord).contains(&local_x)
                && (metrics.content_block_min_coord..metrics.content_block_max_coord)
                    .contains(&local_y)
        });
        let inside_descendant = self
            .inner_boxes()
            .iter()
            .any(|child| child.hit(local_x, local_y));
        inside_box
            || inside_ink
            || inside_descendant
            || self.inner_initial_at(local_x, local_y).is_some()
    }

    pub(crate) fn local_span(&self, visible: &Range<usize>) -> Option<Range<usize>> {
        let hit = intersection(&self.source, visible)?;
        Some(hit.start - self.source.start..hit.end - self.source.start)
    }

    pub(crate) fn source_offset(&self, layout_offset: usize, affinity: Affinity) -> Option<usize> {
        let local = match self
            .inner_inline_text
            .as_deref()
            .filter(|inline| !inline.detached_initial)
        {
            Some(inline) => inline.visible_offset(layout_offset, affinity)?,
            None => layout_offset,
        };
        self.source.start.checked_add(local)
    }

    pub(super) fn painted_bounds(&self) -> (Range<f32>, Range<f32>) {
        (
            self.x - self.padding[3] - self.border[3].width as f32
                ..self.x + self.size[0] + self.padding[1] + self.border[1].width as f32,
            self.y - self.padding[0] - self.border[0].width as f32
                ..self.y + self.size[1] + self.padding[2] + self.border[2].width as f32,
        )
    }

    pub(crate) fn borders(&self) -> [Stroke; 4] {
        self.border
    }

    fn source_top(&self, source_offset: usize) -> Option<f32> {
        if source_offset < self.source.start || source_offset >= self.source.end {
            return None;
        }
        if let Some(inner) = self.inner_inline_text.as_deref()
            && let Some(child) = inner.boxes.iter().find(|child| {
                child.source.start <= source_offset && source_offset < child.source.end
            })
        {
            return child.source_top(source_offset).map(|top| child.y + top);
        }
        let local = source_offset.checked_sub(self.source.start)?;
        let layout_offset = self
            .inner_inline_text
            .as_deref()
            .map_or(Some(local), |inner| {
                inner.layout_offset(local, Affinity::After)
            })?;
        let line = self
            .layout
            .lines()
            .find(|line| {
                let range = line.text_range();
                range.start <= layout_offset && layout_offset < range.end
            })
            .or_else(|| {
                (layout_offset == self.layout.text_len())
                    .then(|| self.layout.lines().last())
                    .flatten()
            })?;
        Some(line.metrics().content_block_min_coord)
    }

    fn owns_nested_raster(&self, illustration: usize) -> bool {
        self.nested_raster_floats
            .iter()
            .any(|image| image.illustration == illustration)
            || self.inner_inline_text.as_deref().is_some_and(|inline| {
                inline
                    .boxes
                    .iter()
                    .any(|child| child.owns_nested_raster(illustration))
            })
    }

    pub(super) fn background(&self) -> Option<u8> {
        self.gray
    }
}

struct Candidate {
    element: usize,
    authored: Range<usize>,
    text: Range<usize>,
    inline_wrapper: bool,
    floating: bool,
    /// Decorated inline ancestors may supply outer boxes when they wrap only
    /// this atomic child and the child has no independent box. Ordered from
    /// the innermost wrapper outwards.
    outer_wrappers: Vec<usize>,
    /// Decorated ancestors that also contain host text on both sides of this
    /// atomic child. Their source ranges remain in the host projection.
    projected_wrappers: Vec<(usize, Range<usize>)>,
}

fn inline_wrapper_has_box(style: &Style) -> bool {
    let margin_is_zero = |margin: BoxMargin| match margin {
        BoxMargin::Auto => true,
        BoxMargin::Length(length) => length.is_zero(),
    };
    style.borders.is_some()
        || style.flow.painted && style.background.is_some()
        || style.padding.iter().any(|edge| !edge.is_zero())
        || style.vertical_padding.iter().any(|edge| !edge.is_zero())
        || style
            .horizontal_margin
            .iter()
            .copied()
            .any(|margin| !margin_is_zero(margin))
}

fn child_inline_wrapper_is_supported(style: &Style, parent_width_declared: bool) -> bool {
    let fractional_edge = style
        .padding
        .iter()
        .copied()
        .chain(style.vertical_padding.iter().copied())
        .any(|edge| matches!(edge, crate::book_style::CssLength::Fraction(_)))
        || style.horizontal_margin.iter().copied().any(|margin| {
            matches!(
                margin,
                BoxMargin::Length(crate::book_style::CssLength::Fraction(_))
            )
        })
        || style
            .vertical_margin
            .iter()
            .any(|margin| matches!(margin, crate::book_style::CssLength::Fraction(_)));
    (!fractional_edge || parent_width_declared) && style.generated.is_none()
}

/// Admit a text-only block descendant into a compact joined-flow paragraph
/// when its paragraph geometry matches the host. Its text can then stay in the
/// shared source-mapped layout, with the table's block-boundary anchors
/// supplying the vertical gaps. Box decoration, floats, paragraph-specific
/// alignment, and flow-changing properties still need a child layout.
pub(super) fn simple_mixed_block_flow(style: &Style, host: &Style) -> bool {
    matches!(style.display, Display::Block | Display::RunIn)
        && simple_mixed_block_geometry(style, host, false, false, false, false, false)
}

fn simple_inline_block_child_flow(style: &Style, host: &Style) -> bool {
    matches!(style.display, Display::Block | Display::RunIn)
        && simple_mixed_block_geometry(style, host, true, true, true, true, true)
}

pub(super) fn simple_mixed_list_item_flow(style: &Style, host: &Style) -> bool {
    style.display.is_list_item()
        && simple_mixed_block_geometry(style, host, false, false, false, false, false)
}

/// Table-cell flow may retain a simple text child's box edges and paint range;
/// `note_inline` projects that range into the compact cell layout. The caller
/// may admit a pre-line difference only when it has supplied the corresponding
/// byte-aligned display projection and retained the canonical source ranges.
pub(super) fn simple_mixed_table_cell_block_flow(
    style: &Style,
    host: &Style,
    allow_pre_line: bool,
) -> bool {
    matches!(style.display, Display::Block | Display::RunIn)
        && simple_mixed_block_geometry(style, host, true, true, true, allow_pre_line, true)
}

pub(super) fn simple_mixed_table_cell_list_item_flow(
    style: &Style,
    host: &Style,
    allow_pre_line: bool,
) -> bool {
    style.display.is_list_item()
        && simple_mixed_block_geometry(style, host, true, true, true, allow_pre_line, true)
}

fn simple_mixed_block_geometry(
    style: &Style,
    host: &Style,
    allow_background: bool,
    allow_matching_indent: bool,
    allow_alignment_override: bool,
    allow_pre_line: bool,
    allow_table_cell_box_edges: bool,
) -> bool {
    let zero_margin =
        |margin: BoxMargin| matches!(margin, BoxMargin::Length(length) if length.is_zero());
    let zero_indent = |style: &Style| !style.text_indent.hanging && style.text_indent.is_zero();
    // Table-cell callers resolve block-owner values through mapped
    // `IndentRange`s, interior boundary spacers, and cell-edge extents before
    // admitting their shared layout. Other compact flows still require zero
    // indentation because they do not carry per-owner box geometry.
    let indent_matches = allow_matching_indent || zero_indent(style) && zero_indent(host);
    style.direction == host.direction
        && style.writing_mode == host.writing_mode
        && (allow_alignment_override
            || style.alignment == host.alignment
                && style.last_line_alignment == host.last_line_alignment)
        && style.orphans == host.orphans
        && style.widows == host.widows
        && style.steady_line_heights == host.steady_line_heights
        && indent_matches
        && (style.white_space == host.white_space
            || matches!(
                (style.white_space, host.white_space),
                (crate::book_style::WhiteSpace::Normal, crate::book_style::WhiteSpace::NoWrap)
                    | (
                        crate::book_style::WhiteSpace::NoWrap,
                        crate::book_style::WhiteSpace::Normal
                    )
                    | (
                        crate::book_style::WhiteSpace::Pre,
                        crate::book_style::WhiteSpace::PreWrap
                    )
                    | (
                        crate::book_style::WhiteSpace::PreWrap,
                        crate::book_style::WhiteSpace::Pre
                    )
                    | (
                        crate::book_style::WhiteSpace::PreWrap,
                        crate::book_style::WhiteSpace::BreakSpaces
                    )
                    | (
                        crate::book_style::WhiteSpace::BreakSpaces,
                        crate::book_style::WhiteSpace::PreWrap
                    )
            )
            || allow_pre_line
                && matches!(
                    (style.white_space, host.white_space),
                    (
                        crate::book_style::WhiteSpace::PreLine,
                        crate::book_style::WhiteSpace::Normal
                            | crate::book_style::WhiteSpace::NoWrap
                    ) | (
                        crate::book_style::WhiteSpace::Normal
                            | crate::book_style::WhiteSpace::NoWrap,
                        crate::book_style::WhiteSpace::PreLine
                    )
                ))
        // Line-break, word-break, hyphens, nowrap, pre/pre-wrap and
        // pre-wrap/break-spaces wrapping, and per-run tab sizes are retained by
        // paragraph shaping when every tab maps to one styled run. Numeric
        // stops keep the guarded one-face and one-space-advance requirement.
        && style.simple_default_tab_stops == host.simple_default_tab_stops
        && style.preformatted_spaces == host.preformatted_spaces
        && style.generated.is_none()
        && style.first_letter.is_none()
        && style.first_line.is_none()
        && style.page_breaks == Default::default()
        && style.float_side.is_none()
        && style.clear == Default::default()
        && (allow_background || style.background.is_none())
        && (style.borders.is_none() || allow_table_cell_box_edges)
        && (allow_table_cell_box_edges || style.padding.iter().all(|edge| edge.is_zero()))
        && (!allow_table_cell_box_edges
            || style
                .padding
                .iter()
                .chain(style.vertical_padding.iter())
                .all(|edge| css_length_nonnegative(*edge)))
        && (allow_table_cell_box_edges
            || style.vertical_padding.iter().all(|edge| edge.is_zero()))
        && (style.horizontal_margin.iter().copied().all(zero_margin)
            || allow_table_cell_box_edges
                && style.horizontal_margin.iter().all(|margin| match margin {
                    BoxMargin::Auto => true,
                    BoxMargin::Length(length) => css_length_finite(*length),
                }))
        && style.image_width.is_none()
        && style.image_height.is_none()
        && style.image_max_width.is_none()
        && style.image_max_height.is_none()
        && style.image_min_width.is_none()
        && style.min_width.is_none()
        && style.min_height.is_none()
}

fn css_length_nonnegative(length: crate::book_style::CssLength) -> bool {
    use crate::book_style::CssLength;
    match length {
        CssLength::Em(value)
        | CssLength::RootEm(value)
        | CssLength::ComputedEm { value, .. }
        | CssLength::Pixels(value)
        | CssLength::Physical(value)
        | CssLength::Fraction(value) => value.is_finite() && value >= 0.0,
    }
}

fn css_length_finite(length: crate::book_style::CssLength) -> bool {
    use crate::book_style::CssLength;
    match length {
        CssLength::Em(value)
        | CssLength::RootEm(value)
        | CssLength::ComputedEm { value, .. }
        | CssLength::Pixels(value)
        | CssLength::Physical(value)
        | CssLength::Fraction(value) => value.is_finite(),
    }
}

pub(super) fn cell_block_vertical_edges(
    block_index: usize,
    source: &Source,
    styles: &[Style],
    host_style: &Style,
    width: u32,
    settings: Settings,
) -> Option<(f32, f32)> {
    let Some(block) = source.blocks.get(block_index) else {
        return None;
    };
    let element = block.element;
    let Some(style) = styles.get(element) else {
        return None;
    };

    if std::ptr::eq(style, host_style)
        || matches!(style.display, Display::TableCell | Display::TableCaption)
    {
        return Some((0.0, 0.0));
    }
    let has_vertical_box = |style: &Style| {
        style.vertical_padding.iter().any(|edge| !edge.is_zero())
            || style.borders.as_ref().is_some_and(|edges| {
                let edges = edges.map(|edge| Stroke::read_with_settings(edge, &settings));
                edges[0].width > 0 || edges[2].width > 0
            })
    };
    for run in &block.styled_text {
        let mut owner = run.element;
        while owner != element {
            let Some(owner_style) = styles.get(owner) else {
                return None;
            };
            if matches!(
                owner_style.display,
                Display::Block | Display::RunIn | Display::LegacyListItem | Display::ListItem
            ) && has_vertical_box(owner_style)
            {
                // A nested block needs its own pair of source boundaries.
                // The cell flow currently has anchors only for joined blocks.
                return None;
            }
            let Some(parent) = source.elements.get(owner).and_then(|node| node.parent) else {
                break;
            };
            owner = parent;
        }
    }
    let padding = style
        .vertical_padding
        .map(|edge| edge.box_pixels_with_settings(width, &settings));
    let border = style
        .borders
        .as_ref()
        .map(|edges| edges.map(|edge| Stroke::read_with_settings(edge, &settings)))
        .unwrap_or_default();
    let top = padding[0] + border[0].width as f32;
    let bottom = padding[1] + border[2].width as f32;
    if !top.is_finite()
        || !bottom.is_finite()
        || padding.iter().any(|edge| *edge < 0.0)
        || top > settings.text_height() as f32
        || bottom > settings.text_height() as f32
    {
        return None;
    }
    if top == 0.0 && bottom == 0.0 {
        return Some((0.0, 0.0));
    }
    if !simple_mixed_table_cell_block_flow(style, host_style, true)
        && !simple_mixed_table_cell_list_item_flow(style, host_style, true)
    {
        return None;
    }
    Some((top, bottom))
}

/// Resolve each source run to the nearest block that establishes paragraph
/// alignment, then express those values in the compact layout's byte space.
pub(super) fn paragraph_alignment_ranges(
    block: &LayoutBlock<'_>,
    host: usize,
    source: &Source,
    styles: &[Style],
) -> Vec<AlignmentRange> {
    let Some(host_style) = styles.get(host) else {
        return Vec::new();
    };
    let mut ranges = Vec::with_capacity(block.styled_text.len());
    let mut has_override = false;
    for run in block.styled_text.iter() {
        let mut owner = run.element;
        let Some((alignment, last_line_alignment)) = (|| {
            loop {
                let style = styles.get(owner)?;
                let block_display = matches!(
                    style.display,
                    Display::Block
                        | Display::RunIn
                        | Display::LegacyListItem
                        | Display::ListItem
                        | Display::TableCell
                        | Display::TableCaption
                );
                if owner == host || block_display {
                    return Some((style.alignment, style.last_line_alignment));
                }
                owner = source.elements.get(owner)?.parent?;
            }
        })() else {
            return Vec::new();
        };
        has_override |= alignment != host_style.alignment
            || last_line_alignment != host_style.last_line_alignment;
        ranges.push(AlignmentRange {
            range: run.bytes.clone(),
            alignment,
            last_line_alignment,
        });
    }
    if has_override { ranges } else { Vec::new() }
}

/// Resolve block-owner text indentation and horizontal box insets into the
/// compact text layout's byte coordinates. Returning `None` keeps the ordinary
/// table flow when the current source projection cannot represent the geometry.
pub(super) fn paragraph_indent_ranges(
    block: &LayoutBlock<'_>,
    host: usize,
    source: &Source,
    styles: &[Style],
    indent_basis_width: u32,
    width: u32,
    settings: Settings,
    default_style: &Style,
    default: LineIndent,
    allow_background_insets: bool,
) -> Option<Vec<IndentRange>> {
    paragraph_indent_ranges_impl(
        block,
        host,
        source,
        styles,
        indent_basis_width,
        width,
        settings,
        default_style,
        default,
        allow_background_insets,
        false,
    )
}

/// Resolve indentation on text that has already been composed with generated
/// pseudo content. The caller supplies a layout block whose byte ranges and
/// source projection were produced by the generated-text plan.
pub(super) fn paragraph_indent_ranges_with_mapped_generated_text(
    block: &LayoutBlock<'_>,
    host: usize,
    source: &Source,
    styles: &[Style],
    indent_basis_width: u32,
    width: u32,
    settings: Settings,
    default_style: &Style,
    default: LineIndent,
    allow_background_insets: bool,
) -> Option<Vec<IndentRange>> {
    paragraph_indent_ranges_impl(
        block,
        host,
        source,
        styles,
        indent_basis_width,
        width,
        settings,
        default_style,
        default,
        allow_background_insets,
        true,
    )
}

fn paragraph_indent_ranges_impl(
    block: &LayoutBlock<'_>,
    host: usize,
    source: &Source,
    styles: &[Style],
    indent_basis_width: u32,
    width: u32,
    settings: Settings,
    default_style: &Style,
    default: LineIndent,
    allow_background_insets: bool,
    mapped_generated_text: bool,
) -> Option<Vec<IndentRange>> {
    let mut ranges = Vec::with_capacity(block.styled_text.len());
    let mut has_override = false;
    for run in block.styled_text.iter() {
        if run.bytes.start >= run.bytes.end || block.text.get(run.bytes.clone()).is_none() {
            return None;
        }
        let mut owner = run.element;
        let owner = loop {
            let style = styles.get(owner)?;
            if owner == host
                || matches!(
                    style.display,
                    Display::Block
                        | Display::RunIn
                        | Display::LegacyListItem
                        | Display::ListItem
                        | Display::TableCell
                        | Display::TableCaption
                )
            {
                break owner;
            }
            owner = source.elements.get(owner)?.parent?;
        };
        let style = styles.get(owner)?;
        let (left_inset, right_inset) = if owner == host
            || matches!(style.display, Display::TableCell | Display::TableCaption)
        {
            (0.0, 0.0)
        } else {
            let margin_pixels = |margin| match margin {
                BoxMargin::Auto => 0.0,
                BoxMargin::Length(length) => length.box_pixels_with_settings(width, &settings),
            };
            let left_padding = style.padding[0].box_pixels_with_settings(width, &settings);
            let right_padding = style.padding[1].box_pixels_with_settings(width, &settings);
            let left_margin = margin_pixels(style.horizontal_margin[0]);
            let right_margin = margin_pixels(style.horizontal_margin[1]);
            let border = style
                .borders
                .as_ref()
                .map(|edges| edges.map(|edge| Stroke::read_with_settings(edge, &settings)))
                .unwrap_or_default();
            let left = left_padding + left_margin + border[3].width as f32;
            let right = right_padding + right_margin + border[1].width as f32;
            if !left.is_finite()
                || !right.is_finite()
                || left.abs() > width as f32
                || right.abs() > width as f32
                || left + right >= width as f32
            {
                return None;
            }
            (left, right)
        };
        if (left_inset != 0.0 || right_inset != 0.0)
            && (style.background.is_some() && !allow_background_insets
                || !block.generated.is_empty())
        {
            // Generated-flow boxes still need a separate decoration map. A
            // caller may admit a painted block inset only when its cell painter
            // carries that block's full-width background range.
            return None;
        }
        let indent =
            LineIndent::resolve_with_settings(style, indent_basis_width, width, settings, 0);
        let indent_differs = style.text_indent != default_style.text_indent
            || indent.amount != default.amount
            || indent.hanging != default.hanging
            || indent.common != default.common;
        let mut amount = indent.amount;
        let mut hanging = indent.hanging;
        if indent_differs {
            let requested = style
                .text_indent
                .pixels_with_settings(indent_basis_width, &settings);
            if indent.common != default.common || !requested.is_finite() {
                return None;
            }
            if requested < 0.0 {
                // Negative child indentation borrows only space between the
                // child text edge and the cell's outer edge. A negative cell
                // indent has already consumed part of that padding; a
                // separately padded child needs its own box geometry.
                if owner == host
                    || default.common != 0
                    || style.padding != [crate::book_style::CssLength::default(); 2]
                    || style.vertical_padding != [crate::book_style::CssLength::default(); 2]
                    || style.borders.is_some()
                {
                    return None;
                }
                let owner_text = source
                    .blocks
                    .iter()
                    .find(|candidate| candidate.element == owner)
                    .map_or(block.text, |candidate| candidate.text.as_str());
                let rtl = crate::publisher_padding::paragraph_is_rtl(style.direction, owner_text);
                let owner_indent = default_style
                    .text_indent
                    .box_pixels_with_settings(indent_basis_width, &settings);
                if !owner_indent.is_finite() {
                    return None;
                }
                let leading_padding = default_style.padding[if rtl { 1 } else { 0 }]
                    .box_pixels_with_settings(indent_basis_width, &settings)
                    .max(0.0)
                    + owner_indent.min(0.0);
                let leading_padding = leading_padding.max(0.0);
                let requested_outdent = -style
                    .text_indent
                    .box_pixels_with_settings(indent_basis_width, &settings);
                if !requested_outdent.is_finite() {
                    return None;
                }
                let line_limit =
                    (width as f32 - settings.font_size.min(width as f32 / 2.0)).max(0.0);
                amount = -requested_outdent.min(leading_padding).min(line_limit);
                hanging = style.text_indent.hanging;
            }
            if (!block.generated.is_empty() && !mapped_generated_text)
                || block.styled_text.iter().any(|run| {
                    styles
                        .get(run.element)
                        .is_none_or(|style| style.text_transform != TextTransform::None)
                })
            {
                return None;
            }
            has_override = true;
        }
        has_override |= left_inset != 0.0 || right_inset != 0.0;
        ranges.push(IndentRange {
            range: run.bytes.clone(),
            amount,
            left_inset,
            right_inset,
            options: parley::IndentOptions {
                hanging,
                each_line: false,
            },
        });
    }
    if has_override {
        Some(ranges)
    } else {
        Some(Vec::new())
    }
}

pub(super) fn has_inline_wrapper_box(
    block: &LayoutBlock<'_>,
    source: &Source,
    styles: &[Style],
) -> bool {
    block.styled_text.iter().any(|run| {
        let mut owner = run.element;
        while owner != block.element {
            let Some(style) = styles.get(owner) else {
                break;
            };
            if style.display == Display::Inline && inline_wrapper_has_box(style) {
                return true;
            }
            let Some(parent) = source
                .elements
                .get(owner)
                .and_then(|element| element.parent)
            else {
                break;
            };
            owner = parent;
        }
        false
    })
}

pub(super) fn contains_inline_block(
    block: &LayoutBlock<'_>,
    source: &Source,
    styles: &[Style],
) -> bool {
    block.styled_text.iter().any(|run| {
        let mut owner = run.element;
        while owner != block.element {
            let Some(style) = styles.get(owner) else {
                break;
            };
            if style.display == Display::InlineBlock {
                return true;
            }
            let Some(parent) = source
                .elements
                .get(owner)
                .and_then(|element| element.parent)
            else {
                break;
            };
            owner = parent;
        }
        false
    })
}

pub(super) fn has_supported_inline_block(
    block: &LayoutBlock<'_>,
    source: &Source,
    styles: &[Style],
) -> bool {
    boxes(block, source, styles, MAX_PARAGRAPH_BOXES)
        .is_some_and(|candidates| candidates.iter().any(|candidate| !candidate.inline_wrapper))
}

fn element_depth(source: &Source, root: usize, element: usize) -> Option<usize> {
    let mut current = element;
    let mut depth = 0;
    while current != root {
        depth += 1;
        current = source.elements.get(current)?.parent?;
    }
    Some(depth)
}

fn boxes(
    block: &LayoutBlock<'_>,
    source: &Source,
    styles: &[Style],
    limit: usize,
) -> Option<Vec<Candidate>> {
    boxes_inner(block, source, styles, limit, false, &[])
}

fn boxes_excluding_nested_tables(
    block: &LayoutBlock<'_>,
    source: &Source,
    styles: &[Style],
    limit: usize,
    table_roots: &[usize],
) -> Option<Vec<Candidate>> {
    boxes_inner(block, source, styles, limit, false, table_roots)
}

/// Find atomic inline children in the host flow while leaving text inside
/// floated descendants to the recursively composed float child. This permits
/// a float and an ordinary inline-block sibling to share one source-mapped
/// paragraph without claiming the floated child's text twice.
fn boxes_outside_floated_descendants(
    block: &LayoutBlock<'_>,
    source: &Source,
    styles: &[Style],
    limit: usize,
) -> Option<Vec<Candidate>> {
    boxes_inner(block, source, styles, limit, true, &[])
}

fn boxes_inner(
    block: &LayoutBlock<'_>,
    source: &Source,
    styles: &[Style],
    limit: usize,
    skip_floated_descendants: bool,
    excluded_subtrees: &[usize],
) -> Option<Vec<Candidate>> {
    let mut boxes = BTreeMap::<usize, (Range<usize>, bool)>::new();
    for run in block.styled_text.iter() {
        // Images have their own source anchors and projected inline boxes.
        // Their synthetic placeholder runs must not be treated as a text
        // descendant whose block display invalidates the containing atom.
        if source
            .elements
            .get(run.element)
            .is_some_and(|element| element.tag.eq_ignore_ascii_case("img"))
        {
            continue;
        }
        // Nested table descendants are rendered by their own table plan and
        // enter this flow as atomic boxes. Their flattened source runs must not
        // be rediscovered as paragraph boxes (in particular, a <caption>'s
        // table-specific display is not a host-flow box type).
        if excluded_subtrees
            .iter()
            .any(|&root| element_depth(source, root, run.element).is_some())
        {
            continue;
        }
        // Joined table-cell text can include collapsed separator bytes owned
        // by an ancestor (for example, <body>) between sibling block flows.
        // They are still shaped by the host, but cannot contribute an atomic
        // descendant box because their owner is outside this block's subtree.
        if element_depth(source, block.element, run.element).is_none()
            && block
                .text
                .get(run.bytes.clone())
                .is_some_and(|text| text.chars().all(char::is_whitespace))
        {
            continue;
        }
        if skip_floated_descendants {
            // A block image inside a floated child must not make sibling
            // float discovery reject the whole flow.
            let mut ancestor = run.element;
            let mut in_float = false;
            let mut in_float_block_flow = false;
            while ancestor != block.element {
                let style = styles.get(ancestor)?;
                if style.float_side.is_some() {
                    in_float = true;
                    break;
                }
                if style.display == Display::InlineBlock {
                    break;
                }
                if styles
                    .get(block.element)
                    .is_some_and(|host| host.float_side.is_some())
                    && matches!(style.display, Display::Block | Display::RunIn)
                {
                    in_float_block_flow = true;
                }
                ancestor = source.elements.get(ancestor)?.parent?;
            }
            if in_float || in_float_block_flow {
                continue;
            }
        }
        let mut owner = run.element;
        let mut wrappers = Vec::new();
        let mut outer_wrappers = Vec::new();
        let mut inline_block = None;
        let mut inline_block_child = None;
        while owner != block.element {
            let style = &styles[owner];
            match style.display {
                Display::Inline if inline_wrapper_has_box(style) => {
                    if inline_block.is_some() {
                        outer_wrappers.push(owner);
                    } else {
                        wrappers.push(owner);
                    }
                }
                Display::Ruby if inline_wrapper_has_box(style) => {
                    if inline_block.is_some() {
                        outer_wrappers.push(owner);
                    } else {
                        wrappers.push(owner);
                    }
                }
                Display::Inline | Display::Ruby => {}
                Display::InlineBlock => {
                    // The outermost atomic box at this host owns its nested
                    // inline-block descendants; its child layout discovers
                    // those descendants recursively.
                    inline_block = Some(owner);
                    wrappers.clear();
                }
                Display::Block | Display::RunIn => {
                    // A block descendant of an inline-block belongs to that
                    // atomic child's own layout. Keep it with the candidate
                    // so the child renderer can preserve paragraph features
                    // such as text indentation; block flow outside an
                    // inline-block still requires the regular flow path.
                    let direct_inline_block_host = styles
                        .get(block.element)
                        .filter(|host| host.display == Display::InlineBlock);
                    let mut inline_block_host = direct_inline_block_host;
                    if inline_block_host.is_none() {
                        let mut ancestor = source.elements.get(owner)?.parent?;
                        while ancestor != block.element {
                            if styles.get(ancestor)?.display == Display::InlineBlock {
                                inline_block_host = styles.get(ancestor);
                                break;
                            }
                            ancestor = source.elements.get(ancestor)?.parent?;
                        }
                    }
                    let child_flow_supported = inline_block_host
                        .is_some_and(|host| simple_inline_block_child_flow(style, host));
                    let table_text_container = styles.get(block.element).is_some_and(|host| {
                        matches!(host.display, Display::TableCell | Display::TableCaption)
                    });
                    if !child_flow_supported && !table_text_container {
                        return None;
                    };
                    if direct_inline_block_host.is_some() && inline_block.is_none() {
                        // Keep a direct block child as its own atomic, source-mapped box inside
                        // the inline-block. Its border and padding then participate in the
                        // child layout instead of being lost in the host's flattened text.
                        inline_block_child = Some(owner);
                        wrappers.clear();
                    }
                }

                _ => return None,
            }
            owner = source.elements[owner].parent?;
        }
        if let Some(owner) = inline_block_child {
            if let Some((range, inline_wrapper)) = boxes.get_mut(&owner) {
                if *inline_wrapper || range.end != run.bytes.start {
                    return None;
                }
                range.end = run.bytes.end;
            } else {
                boxes.insert(owner, (run.bytes.clone(), false));
            }
        } else if wrappers.is_empty() {
            if let Some(owner) = inline_block {
                if let Some((range, inline_wrapper)) = boxes.get_mut(&owner) {
                    if *inline_wrapper || range.end != run.bytes.start {
                        return None;
                    }
                    range.end = run.bytes.end;
                } else {
                    boxes.insert(owner, (run.bytes.clone(), false));
                }
            } else if outer_wrappers.is_empty() {
                continue;
            }
        } else {
            for owner in wrappers {
                if let Some((range, inline_wrapper)) = boxes.get_mut(&owner) {
                    // A joined paragraph can insert a collapsed separator between source blocks.
                    // Only ancestor wrappers own that synthetic whitespace; atomic inline-blocks do not.
                    let joined_whitespace = *inline_wrapper
                        && range.end <= run.bytes.start
                        && block
                            .text
                            .get(range.end..run.bytes.start)
                            .is_some_and(|gap| gap.chars().all(char::is_whitespace));
                    if !*inline_wrapper || (!joined_whitespace && range.end != run.bytes.start) {
                        return None;
                    }
                    range.end = run.bytes.end;
                } else {
                    boxes.insert(owner, (run.bytes.clone(), true));
                }
            }
        }
        for owner in outer_wrappers {
            if let Some((range, inline_wrapper)) = boxes.get_mut(&owner) {
                let joined_whitespace = *inline_wrapper
                    && range.end <= run.bytes.start
                    && block
                        .text
                        .get(range.end..run.bytes.start)
                        .is_some_and(|gap| gap.chars().all(char::is_whitespace));
                if !*inline_wrapper || (!joined_whitespace && range.end != run.bytes.start) {
                    return None;
                }
                range.end = run.bytes.end;
            } else {
                boxes.insert(owner, (run.bytes.clone(), true));
            }
        }
        if boxes.len() > limit {
            return None;
        }
    }
    let mut candidates = Vec::with_capacity(boxes.len());
    let mut boxed_bytes = 0usize;
    for (element, (authored, inline_wrapper)) in boxes {
        let text = block.text.get(authored.clone())?;
        let preserves_whitespace = styles[element].preformatted_spaces
            || block.styled_text.iter().any(|run| {
                intersection(&run.bytes, &authored).is_some()
                    && (run.preserve_whitespace || styles[run.element].preformatted_spaces)
            });
        let trimmed = text.trim_matches(|ch: char| ch.is_ascii_whitespace());
        if !preserves_whitespace
            && styles[element].white_space == crate::book_style::WhiteSpace::PreLine
            && (trimmed.contains('\n') || trimmed.contains('\r'))
        {
            return None;
        }
        let content = if preserves_whitespace { text } else { trimmed };
        if !inline_wrapper {
            if content.len() > MAX_BOX_BYTES {
                return None;
            }
            boxed_bytes = boxed_bytes.checked_add(content.len())?;
            if boxed_bytes > MAX_PARAGRAPH_BOX_BYTES {
                return None;
            }
        }
        if !content.is_empty() {
            let start = if preserves_whitespace {
                authored.start
            } else {
                authored.start + text.len()
                    - text
                        .trim_start_matches(|ch: char| ch.is_ascii_whitespace())
                        .len()
            };
            candidates.push(Candidate {
                element,
                authored,
                text: start..start + content.len(),
                inline_wrapper,
                floating: false,
                outer_wrappers: Vec::new(),
                projected_wrappers: Vec::new(),
            });
        }
    }
    // Decorated inline ancestors can paint around bounded atomic children,
    // including mixed layers that wrap individual children and layers that
    // also contain host text. More involved ownership or geometry keeps fallback.
    let mut remove = vec![false; candidates.len()];
    for child in 0..candidates.len() {
        if candidates[child].inline_wrapper {
            continue;
        }
        let matching: Vec<_> = candidates
            .iter()
            .enumerate()
            .filter(|(wrapper, candidate)| {
                *wrapper != child
                    && candidate.inline_wrapper
                    && element_depth(source, candidate.element, candidates[child].element).is_some()
                    && (candidate.text == candidates[child].text
                        || (candidate.text.start < candidates[child].authored.start
                            && candidates[child].authored.end < candidate.text.end))
            })
            .map(|(index, _)| index)
            .collect();
        if matching.is_empty() {
            continue;
        }
        let inner_style = &styles[candidates[child].element];
        let inner_has_no_box = !inline_wrapper_has_box(inner_style)
            && inner_style
                .vertical_margin
                .iter()
                .all(|margin| margin.is_zero());
        let outer_is_bounded = matching.iter().all(|wrapper| {
            let style = &styles[candidates[*wrapper].element];
            style.generated.is_none()
                && style.float_side.is_none()
                && style.image_align == parley::VerticalAlign::BASELINE
                && style.image_width.is_none()
                && style.min_width.is_none()
                && style.image_min_width.is_none()
                && style.image_max_width.is_none()
                && style.min_height.is_none()
                && style.image_height.is_none()
                && style.image_max_height.is_none()
        });
        if inner_has_no_box && outer_is_bounded {
            let mut exact_wrappers = Vec::new();
            let mut projected_wrappers = Vec::new();
            for wrapper in &matching {
                let candidate = &candidates[*wrapper];
                if candidate.text == candidates[child].text {
                    exact_wrappers.push(candidate.element);
                } else {
                    projected_wrappers.push((candidate.element, candidate.authored.clone()));
                }
            }
            exact_wrappers.sort_by_key(|wrapper| {
                core::cmp::Reverse(element_depth(source, block.element, *wrapper).unwrap_or(0))
            });
            projected_wrappers.sort_by_key(|(wrapper, _)| {
                core::cmp::Reverse(element_depth(source, block.element, *wrapper).unwrap_or(0))
            });
            candidates[child].outer_wrappers = exact_wrappers;
            candidates[child].projected_wrappers = projected_wrappers;
            for wrapper in matching {
                remove[wrapper] = true;
            }
        }
    }
    let mut index = 0;
    candidates.retain(|_| {
        let keep = !remove[index];
        index += 1;
        keep
    });
    candidates.sort_by(|a, b| {
        a.authored.start.cmp(&b.authored.start).then_with(|| {
            element_depth(source, block.element, a.element).cmp(&element_depth(
                source,
                block.element,
                b.element,
            ))
        })
    });
    Some(candidates)
}

fn merge_sibling_float_and_atomic_candidates(
    block: &LayoutBlock<'_>,
    source: &Source,
    styles: &[Style],
    floats: Vec<Candidate>,
    block_breaks: &[usize],
    limit: usize,
) -> Option<Vec<Candidate>> {
    if floats.is_empty() {
        return Some(floats);
    }
    let mut atomic = boxes_outside_floated_descendants(block, source, styles, limit)?;
    if atomic.iter().any(|candidate| {
        candidate.inline_wrapper
            || !candidate.projected_wrappers.is_empty()
            || styles[candidate.element].display != Display::InlineBlock
            || candidate.outer_wrappers.iter().any(|wrapper| {
                floats
                    .iter()
                    .any(|float| element_depth(source, *wrapper, float.element).is_some())
            })
    }) {
        return None;
    }
    let mut candidates = floats;
    candidates.append(&mut atomic);
    candidates.sort_by(|a, b| {
        a.authored.start.cmp(&b.authored.start).then_with(|| {
            element_depth(source, block.element, a.element).cmp(&element_depth(
                source,
                block.element,
                b.element,
            ))
        })
    });
    if candidates.len() > limit
        || candidates.iter().any(|candidate| {
            !candidate.floating
                && block_breaks.iter().any(|&separator| {
                    candidate.authored.start <= separator && separator <= candidate.authored.end
                })
        })
        || candidates.iter().enumerate().any(|(index, current)| {
            candidates[index + 1..].iter().any(|other| {
                intersection(&current.authored, &other.authored).is_some()
                    || element_depth(source, current.element, other.element).is_some()
                    || element_depth(source, other.element, current.element).is_some()
            })
        })
    {
        return None;
    }
    Some(candidates)
}

fn text_float_candidates(
    block: &LayoutBlock<'_>,
    source: &Source,
    styles: &[Style],
    block_breaks: &[usize],
) -> Option<Vec<Candidate>> {
    text_float_candidates_with_anchors(block, source, styles, block_breaks, &[])
}

pub(super) fn text_float_candidates_with_anchors(
    block: &LayoutBlock<'_>,
    source: &Source,
    styles: &[Style],
    block_breaks: &[usize],
    atomic_anchors: &[(usize, usize)],
) -> Option<Vec<Candidate>> {
    text_float_candidates_in_scope(block, source, styles, block_breaks, atomic_anchors, false)
}

pub(super) fn text_float_candidates_in_host(
    block: &LayoutBlock<'_>,
    source: &Source,
    styles: &[Style],
    block_breaks: &[usize],
    atomic_anchors: &[(usize, usize)],
    host: &Range<usize>,
) -> Option<Vec<Candidate>> {
    let candidates =
        text_float_candidates_in_scope(block, source, styles, block_breaks, atomic_anchors, true)?;
    let mut scoped = Vec::with_capacity(candidates.len());
    for candidate in candidates {
        let intersects_host =
            candidate.authored.start < host.end && host.start < candidate.authored.end;
        if !intersects_host {
            continue;
        }
        if candidate.authored.start < host.start || candidate.authored.end > host.end {
            return None;
        }
        scoped.push(candidate);
    }
    Some(scoped)
}

fn text_float_candidates_in_scope(
    block: &LayoutBlock<'_>,
    source: &Source,
    styles: &[Style],
    block_breaks: &[usize],
    atomic_anchors: &[(usize, usize)],
    allow_direct_floats: bool,
) -> Option<Vec<Candidate>> {
    let mut ranges = BTreeMap::<usize, Range<usize>>::new();
    for run in block.styled_text.iter() {
        let mut ancestry = Vec::new();
        let mut element = run.element;
        let within_block = loop {
            let Some(node) = source.elements.get(element) else {
                return None;
            };
            ancestry.push(element);
            if element == block.element {
                break true;
            }
            let Some(parent) = node.parent else {
                break false;
            };
            element = parent;
        };
        if !within_block {
            // Joined compact flows can carry text from adjacent table owners.
            // Those runs are not part of this host cell and cannot contribute
            // text floats scoped to it.
            if allow_direct_floats {
                continue;
            }
            return None;
        }
        for element in ancestry
            .into_iter()
            .take_while(|&element| element != block.element)
        {
            let Some(style) = styles.get(element) else {
                return None;
            };
            if style.float_side.is_some() {
                let Some(node) = source.elements.get(element) else {
                    return None;
                };
                if node.tag.eq_ignore_ascii_case("img") || style.flow.suppressed {
                    return None;
                }
                let nested_content_gap = ranges.get(&element).is_some_and(|range| {
                    nested_float_content_gap(
                        block,
                        source,
                        styles,
                        element,
                        range.end,
                        run.bytes.start,
                    )
                });
                match ranges.get_mut(&element) {
                    Some(range) if range.end == run.bytes.start => range.end = run.bytes.end,
                    Some(range)
                        if nested_anchor_gap(
                            block,
                            source,
                            element,
                            range.end,
                            run.bytes.start,
                            atomic_anchors,
                        ) =>
                    {
                        range.end = run.bytes.end;
                    }
                    Some(range)
                        if nested_table_flow_gap(
                            block,
                            source,
                            styles,
                            element,
                            range.end,
                            run.bytes.start,
                            atomic_anchors,
                        ) =>
                    {
                        range.end = run.bytes.end;
                    }
                    Some(range) if nested_content_gap => range.end = run.bytes.end,
                    Some(range)
                        if block_breaks.binary_search(&range.end).is_ok()
                            && range.end.checked_add(1) == Some(run.bytes.start)
                            && block
                                .text
                                .as_bytes()
                                .get(range.end..run.bytes.start)
                                .is_some_and(|gap| gap.len() == 1 && gap[0] == b'\n') =>
                    {
                        range.end = run.bytes.end;
                    }
                    Some(_) => {
                        return None;
                    }
                    None => {
                        ranges.insert(element, run.bytes.clone());
                    }
                }
                break;
            }
        }
    }

    for (&element, range) in &mut ranges {
        loop {
            let start = range.start.checked_sub(NESTED_TABLE_ANCHOR.len());
            let Some(start) = start.filter(|&start| {
                nested_anchor_gap(block, source, element, start, range.start, atomic_anchors)
            }) else {
                break;
            };
            range.start = start;
        }
        loop {
            let Some(end) = range.end.checked_add(NESTED_TABLE_ANCHOR.len()) else {
                return None;
            };
            if !nested_anchor_gap(block, source, element, range.end, end, atomic_anchors) {
                break;
            }
            range.end = end;
        }
    }
    if ranges.is_empty()
        || (!allow_direct_floats
            && !crate::float_layout::has_text_float_ancestor(source, styles, block.element))
    {
        return Some(Vec::new());
    }
    if ranges.len() > MAX_PARAGRAPH_BOXES {
        return None;
    }
    let mut candidates = Vec::with_capacity(ranges.len());
    let mut total = 0usize;
    for (element, authored) in ranges {
        let text = block.text.get(authored.clone())?;
        let trimmed = text.trim_matches(|ch: char| ch.is_ascii_whitespace());
        let start = authored.start + text.len()
            - text
                .trim_start_matches(|ch: char| ch.is_ascii_whitespace())
                .len();
        if trimmed.is_empty()
            || trimmed.contains('\r')
            || trimmed.len() > MAX_BOX_BYTES
            || trimmed.char_indices().any(|(offset, ch)| {
                ch == '\n'
                    && block_breaks.binary_search(&(start + offset)).is_err()
                    && !nested_block_flow_break(
                        block,
                        source,
                        styles,
                        element,
                        start + offset,
                        atomic_anchors,
                    )
            })
        {
            return None;
        }
        total = total.checked_add(trimmed.len())?;
        if total > MAX_PARAGRAPH_BOX_BYTES {
            return None;
        }
        let text = start..start.checked_add(trimmed.len())?;
        candidates.push(Candidate {
            element,
            authored,
            text,
            inline_wrapper: false,
            floating: true,
            outer_wrappers: Vec::new(),
            projected_wrappers: Vec::new(),
        });
    }
    candidates.sort_by_key(|candidate| candidate.authored.start);
    let nested_owner = candidates
        .iter()
        .map(|candidate| {
            candidates.iter().any(|ancestor| {
                ancestor.element != candidate.element
                    && element_depth(source, ancestor.element, candidate.element).is_some()
                    && ancestor.authored.start <= candidate.authored.start
                    && ancestor.authored.end >= candidate.authored.end
            })
        })
        .collect::<Vec<_>>();
    let mut nested_owner_index = 0;
    candidates.retain(|_| {
        let keep = !nested_owner[nested_owner_index];
        nested_owner_index += 1;
        keep
    });
    for (index, current) in candidates.iter().enumerate() {
        if candidates[index + 1..].iter().any(|other| {
            intersection(&current.authored, &other.authored).is_some()
                || element_depth(source, current.element, other.element).is_some()
                || element_depth(source, other.element, current.element).is_some()
        }) {
            return None;
        }
    }

    Some(candidates)
}

fn nested_anchor_gap(
    block: &LayoutBlock<'_>,
    source: &Source,
    owner: usize,
    start: usize,
    end: usize,
    atomic_anchors: &[(usize, usize)],
) -> bool {
    let width = NESTED_TABLE_ANCHOR.len();
    end == start.saturating_add(width)
        && block.text.get(start..end) == Some(NESTED_TABLE_ANCHOR)
        && atomic_anchors.iter().any(|&(element, offset)| {
            offset == start && element_depth(source, owner, element).is_some()
        })
}

/// A nested table contributes a block-flow placeholder surrounded by line
/// separators when it appears inside a floated text owner. Keep the entire
/// bounded separator/anchor run in that float's source range so the child
/// planner can place the table and the surrounding text together.
fn nested_table_flow_gap(
    block: &LayoutBlock<'_>,
    source: &Source,
    styles: &[Style],
    owner: usize,
    start: usize,
    end: usize,
    atomic_anchors: &[(usize, usize)],
) -> bool {
    let Some(gap) = block.text.get(start..end) else {
        return false;
    };
    if gap.len() <= NESTED_TABLE_ANCHOR.len() {
        return false;
    }
    atomic_anchors.iter().any(|&(element, anchor_offset)| {
        if element_depth(source, owner, element).is_none()
            || !styles
                .get(element)
                .is_some_and(|style| matches!(style.display, Display::Table | Display::InlineTable))
        {
            return false;
        }
        let Some(anchor_end) = anchor_offset.checked_add(NESTED_TABLE_ANCHOR.len()) else {
            return false;
        };
        if anchor_offset < start
            || anchor_end > end
            || block.text.get(anchor_offset..anchor_end) != Some(NESTED_TABLE_ANCHOR)
        {
            return false;
        }
        let Some(before) = block.text.get(start..anchor_offset) else {
            return false;
        };
        let Some(after) = block.text.get(anchor_end..end) else {
            return false;
        };
        (before.is_empty() || before == "\n") && (after.is_empty() || after == "\n")
    })
}

/// Reclassified block children project as line boundaries inside a source
/// text block. Keep those boundaries in the owning float's recursive range so
/// the child plan can preserve paragraph and block-image flow.
fn nested_block_flow_break(
    block: &LayoutBlock<'_>,
    source: &Source,
    styles: &[Style],
    owner: usize,
    offset: usize,
    atomic_anchors: &[(usize, usize)],
) -> bool {
    let block_run_owns_break = block.styled_text.iter().any(|run| {
        run.bytes.start <= offset
            && offset < run.bytes.end
            && element_depth(source, owner, run.element).is_some()
            && styles
                .get(run.element)
                .is_some_and(|style| matches!(style.display, Display::Block | Display::RunIn))
    });
    block_run_owns_break
        || block.images.iter().any(|image| {
            element_depth(source, owner, image.element).is_some()
                && (image.offset == offset || image.offset == offset.saturating_add(1))
                && image.display_block
        })
        || atomic_anchors.iter().any(|&(element, anchor_offset)| {
            element_depth(source, owner, element).is_some()
                && styles.get(element).is_some_and(|style| {
                    matches!(style.display, Display::Table | Display::InlineTable)
                })
                && (anchor_offset == offset.saturating_add(1)
                    || anchor_offset.checked_add(NESTED_TABLE_ANCHOR.len()) == Some(offset))
        })
        || atomic_anchors.iter().any(|&(element, image_offset)| {
            element_depth(source, owner, element).is_some()
                && source
                    .elements
                    .get(element)
                    .is_some_and(|node| node.tag.eq_ignore_ascii_case("img"))
                && styles
                    .get(element)
                    .is_some_and(|style| style.display == Display::Block || style.image_full_line)
                && (image_offset == offset || image_offset == offset.saturating_add(1))
        })
}

fn nested_float_content_gap(
    block: &LayoutBlock<'_>,
    source: &Source,
    styles: &[Style],
    owner: usize,
    start: usize,
    end: usize,
) -> bool {
    if start >= end {
        return false;
    }
    let Some(gap) = block.text.get(start..end) else {
        return false;
    };
    let mut nested_runs = Vec::new();
    for run in block
        .styled_text
        .iter()
        .filter(|run| run.bytes.start < end && start < run.bytes.end)
    {
        let mut element = run.element;
        let mut nested_flow_content = false;
        while element != owner {
            let Some(style) = styles.get(element) else {
                return false;
            };
            let Some(node) = source.elements.get(element) else {
                return false;
            };
            // A non-floating replaced image can introduce block separators in
            // the host projection. Keep those bytes inside the owning float's
            // source range so its recursive child plan can place the image.
            if style.float_side.is_some() || node.tag.eq_ignore_ascii_case("img") {
                nested_flow_content = true;
            }
            let Some(parent) = node.parent else {
                return false;
            };
            element = parent;
        }
        if !nested_flow_content || run.bytes.start < start || run.bytes.end > end {
            return false;
        }
        nested_runs.push(run.bytes.clone());
    }
    !nested_runs.is_empty()
        && gap.char_indices().all(|(offset, ch)| {
            ch.is_ascii_whitespace()
                || nested_runs
                    .iter()
                    .any(|range| range.start <= start + offset && start + offset < range.end)
        })
}

pub(super) fn nested_text_float_source_bounds(
    block: &LayoutBlock<'_>,
    source: &Source,
    styles: &[Style],
    block_breaks: &[usize],
) -> Option<Vec<(usize, Range<usize>)>> {
    let atomic_anchors = block
        .images
        .iter()
        .map(|image| (image.element, image.offset))
        .collect::<Vec<_>>();
    Some(
        text_float_candidates_with_anchors(block, source, styles, block_breaks, &atomic_anchors)?
            .into_iter()
            .map(|candidate| (candidate.element, candidate.authored))
            .collect(),
    )
}

struct WrapperFlow {
    source: Range<usize>,
    element: usize,
    start_id: u64,
    end_id: u64,
    start_width: f32,
    end_width: f32,
    decoration: InlineDecoration,
}

struct OuterInlineDecoration {
    source: Range<usize>,
    rtl: bool,
    border: [Stroke; 4],
    padding: [f32; 4],
    margin: [f32; 4],
    gray: Option<u8>,
    start_width: f32,
    end_width: f32,
    start_spacer: u64,
    end_spacer: u64,
}

fn outer_inline_decoration(
    style: &Style,
    source: Range<usize>,
    text: &str,
    width: u32,
    settings: Settings,
    index: usize,
) -> Option<OuterInlineDecoration> {
    let edge =
        |length: crate::book_style::CssLength| length.box_pixels_with_settings(width, &settings);
    let border = style
        .borders
        .as_ref()
        .map_or([Stroke::default(); 4], |edges| {
            std::array::from_fn(|index| {
                let mut stroke = Stroke::read_with_settings(edges[index], &settings);
                if !style.flow.painted {
                    stroke.gray = None;
                }
                stroke
            })
        });
    let padding = [
        style.vertical_padding[0],
        style.padding[1],
        style.vertical_padding[1],
        style.padding[0],
    ]
    .map(edge);
    let horizontal = style.horizontal_margin.map(|margin| match margin {
        BoxMargin::Length(length) => edge(length),
        BoxMargin::Auto => 0.0,
    });
    let vertical = style.vertical_margin.map(edge);
    let margin = [vertical[0], horizontal[1], vertical[1], horizontal[0]];
    let left = margin[3] + padding[3] + border[3].width as f32;
    let right = margin[1] + padding[1] + border[1].width as f32;
    let vertical_start = margin[0] + padding[0] + border[0].width as f32;
    let vertical_end = margin[2] + padding[2] + border[2].width as f32;
    if ![left, right, vertical_start, vertical_end]
        .into_iter()
        .chain(margin)
        .all(f32::is_finite)
        || left.abs() > width as f32
        || right.abs() > width as f32
        || vertical_start.abs() > settings.text_height() as f32
        || vertical_end.abs() > settings.text_height() as f32
    {
        return None;
    }
    let rtl = crate::publisher_padding::paragraph_is_rtl(style.direction, text);
    let (start_width, end_width) = if rtl { (right, left) } else { (left, right) };
    let (start_spacer, end_spacer) = inline_wrapper_spacer_ids(index)?;
    Some(OuterInlineDecoration {
        source,
        rtl,
        border,
        padding,
        margin,
        gray: style.background.filter(|_| style.flow.painted),
        start_width,
        end_width,
        start_spacer,
        end_spacer,
    })
}

fn precomposed_generated_text(block: &LayoutBlock<'_>, plan: &generated::Plan<'_>) -> bool {
    if block.generated.is_empty() {
        return false;
    }

    let detached_ranges = block
        .generated
        .iter()
        .filter(|run| {
            run.host.is_some_and(|host| {
                plan.has_detached_generated_box(host, &run.bytes)
            })
        })
        .map(|run| run.bytes.clone())
        .collect::<Vec<_>>();
    if !detached_ranges.is_empty() {
        return precomposed_generated_text_with_detached_boxes(block, plan, &detached_ranges);
    }

    if plan.text.text != block.text || plan.typography.len() != block.generated.len() {
        return false;
    }
    for (run, generated) in plan.typography.iter().zip(block.generated) {
        if run.bytes != generated.bytes
            || run.host != generated.host
            || !std::ptr::eq(run.style, generated.style)
        {
            return false;
        }
    }

    let mut gaps = Vec::new();
    let mut source_at = 0;
    for segment in &plan.text.segments {
        if segment.source.start < source_at
            || segment.source.end > block.text.len()
            || segment.offset != segment.source.start
            || segment.display_end.is_some()
        {
            return false;
        }
        if source_at < segment.source.start {
            gaps.push(source_at..segment.source.start);
        }
        source_at = segment.source.end;
    }
    if source_at < block.text.len() {
        gaps.push(source_at..block.text.len());
    }

    let mut generated_ranges = block
        .generated
        .iter()
        .map(|run| run.bytes.clone())
        .collect::<Vec<_>>();
    if generated_ranges.iter().any(|range| {
        range.start >= range.end
            || range.end > block.text.len()
            || !block.text.is_char_boundary(range.start)
            || !block.text.is_char_boundary(range.end)
    }) {
        return false;
    }
    generated_ranges.sort_unstable_by_key(|range| (range.start, range.end));
    let mut merged = Vec::<Range<usize>>::with_capacity(generated_ranges.len());
    for range in generated_ranges {
        if let Some(previous) = merged.last_mut()
            && range.start <= previous.end
        {
            previous.end = previous.end.max(range.end);
        } else {
            merged.push(range);
        }
    }
    gaps == merged
}

fn precomposed_generated_text_with_detached_boxes(
    block: &LayoutBlock<'_>,
    plan: &generated::Plan<'_>,
    detached_ranges: &[Range<usize>],
) -> bool {
    let mut detached_ranges = detached_ranges.to_vec();
    detached_ranges.sort_unstable_by_key(|range| (range.start, range.end));
    let mut merged_detached = Vec::<Range<usize>>::with_capacity(detached_ranges.len());
    for range in detached_ranges {
        if range.start >= range.end
            || range.end > block.text.len()
            || !block.text.is_char_boundary(range.start)
            || !block.text.is_char_boundary(range.end)
        {
            return false;
        }
        if let Some(previous) = merged_detached.last_mut()
            && range.start <= previous.end
        {
            previous.end = previous.end.max(range.end);
        } else {
            merged_detached.push(range);
        }
    }

    let mut expected_text = String::with_capacity(block.text.len());
    let mut cursor = 0;
    for range in &merged_detached {
        expected_text.push_str(&block.text[cursor..range.start]);
        cursor = range.end;
    }
    expected_text.push_str(&block.text[cursor..]);
    if plan.text.text != expected_text {
        return false;
    }

    let mut expected_typography = Vec::new();
    for run in block.generated {
        if let Some(detached) = merged_detached
            .iter()
            .find(|range| range.start <= run.bytes.start && run.bytes.end <= range.end)
        {
            if !run
                .host
                .is_some_and(|host| plan.has_detached_generated_box(host, detached))
            {
                return false;
            }
            continue;
        }
        if merged_detached
            .iter()
            .any(|range| run.bytes.start < range.end && range.start < run.bytes.end)
        {
            return false;
        }
        let removed_before = merged_detached
            .iter()
            .filter(|range| range.end <= run.bytes.start)
            .map(|range| range.end - range.start)
            .sum::<usize>();
        let Some(start) = run.bytes.start.checked_sub(removed_before) else {
            return false;
        };
        let Some(end) = run.bytes.end.checked_sub(removed_before) else {
            return false;
        };
        expected_typography.push((start..end, run.style, run.host));
    }
    if expected_typography.len() != plan.typography.len()
        || plan.typography.iter().any(|run| {
            !expected_typography.iter().any(|(bytes, style, host)| {
                run.bytes == *bytes && run.host == *host && std::ptr::eq(run.style, *style)
            })
        })
    {
        return false;
    }

    let mut generated_ranges = block
        .generated
        .iter()
        .map(|run| run.bytes.clone())
        .collect::<Vec<_>>();
    if generated_ranges.iter().any(|range| {
        range.start >= range.end
            || range.end > block.text.len()
            || !block.text.is_char_boundary(range.start)
            || !block.text.is_char_boundary(range.end)
    }) {
        return false;
    }
    generated_ranges.sort_unstable_by_key(|range| (range.start, range.end));
    let mut merged_generated = Vec::<Range<usize>>::with_capacity(generated_ranges.len());
    for range in generated_ranges {
        if let Some(previous) = merged_generated.last_mut()
            && range.start <= previous.end
        {
            previous.end = previous.end.max(range.end);
        } else {
            merged_generated.push(range);
        }
    }

    let mut gaps = Vec::new();
    let mut source_at = 0;
    let mut layout_at = 0;
    for segment in &plan.text.segments {
        if segment.source.start < source_at
            || segment.source.end > block.text.len()
            || segment.offset != layout_at
            || segment.display_end.is_some()
        {
            return false;
        }
        if source_at < segment.source.start {
            gaps.push(source_at..segment.source.start);
        }
        let layout = segment.layout();
        if plan.text.text.get(layout.clone()) != block.text.get(segment.source.clone()) {
            return false;
        }
        source_at = segment.source.end;
        layout_at = layout.end;
    }
    if source_at < block.text.len() {
        gaps.push(source_at..block.text.len());
    }
    gaps == merged_generated && layout_at == plan.text.text.len()
}

fn edge_generated<'a>(
    block: &LayoutBlock<'_>,
    generated: &generated::Plan<'a>,
) -> Option<GeneratedEdges<'a>> {
    if precomposed_generated_text(block, generated) {
        return Some(GeneratedEdges {
            prefix: String::new(),
            prefix_typography: Vec::new(),
            prefix_hosts: Vec::new(),
            insertions: Vec::new(),
            suffix: String::new(),
            suffix_start: block.text.len(),
            suffix_typography: Vec::new(),
            suffix_hosts: Vec::new(),
        });
    }
    if generated.text.segments.is_empty() {
        return None;
    }
    if generated.text.text.len().checked_sub(block.text.len())? > MAX_PARAGRAPH_GENERATED_BYTES {
        return None;
    }
    let mut expected_source = 0;
    let mut expected_layout = 0;
    let mut gaps = Vec::new();
    for segment in &generated.text.segments {
        if segment.source.start != expected_source || segment.offset < expected_layout {
            return None;
        }
        if expected_layout < segment.offset {
            gaps.push((expected_source, expected_layout..segment.offset));
        }
        if generated.text.text.get(segment.layout())? != block.text.get(segment.source.clone())? {
            return None;
        }
        expected_source = segment.source.end;
        expected_layout = segment.layout().end;
    }
    if expected_source != block.text.len() || expected_layout > generated.text.text.len() {
        return None;
    }
    for run in &generated.typography {
        if run.bytes.start > run.bytes.end || run.bytes.end > generated.text.text.len() {
            return None;
        }
    }
    if expected_layout < generated.text.text.len() {
        gaps.push((expected_source, expected_layout..generated.text.text.len()));
    }

    let mut chunks = Vec::with_capacity(gaps.len());
    for (source_at, range) in gaps {
        if range.start == range.end {
            continue;
        }
        let mut typography = Vec::new();
        let mut hosts = Vec::new();
        for run in &generated.typography {
            if run.bytes.end <= range.start || run.bytes.start >= range.end {
                continue;
            }
            if run.bytes.start < range.start || run.bytes.end > range.end {
                return None;
            }
            typography.push(crate::book_style::pseudo::Run {
                bytes: run.bytes.start - range.start..run.bytes.end - range.start,
                style: run.style,
                host: run.host,
            });
            if let Some(host) = run.host
                && !hosts.contains(&host)
            {
                hosts.push(host);
            }
        }
        typography.sort_by_key(|run| run.bytes.start);
        let mut covered = range.start;
        for run in &typography {
            let start = range.start.checked_add(run.bytes.start)?;
            let end = range.start.checked_add(run.bytes.end)?;
            if start != covered || end < start {
                return None;
            }
            covered = end;
        }
        if covered != range.end {
            return None;
        }
        chunks.push(GeneratedInsertion {
            source_at,
            text: generated.text.text[range].to_owned(),
            typography,
            hosts,
        });
    }

    let mut prefix = None;
    let mut suffix = None;
    let mut insertions = Vec::new();
    for chunk in chunks {
        if chunk.source_at == 0 {
            if prefix.replace(chunk).is_some() {
                return None;
            }
        } else if chunk.source_at == block.text.len() {
            if suffix.replace(chunk).is_some() {
                return None;
            }
        } else {
            insertions.push(chunk);
        }
    }
    let prefix = prefix.unwrap_or(GeneratedInsertion {
        source_at: 0,
        text: String::new(),
        typography: Vec::new(),
        hosts: Vec::new(),
    });
    let suffix = suffix.unwrap_or(GeneratedInsertion {
        source_at: block.text.len(),
        text: String::new(),
        typography: Vec::new(),
        hosts: Vec::new(),
    });
    if insertions
        .windows(2)
        .any(|pair| pair[0].source_at > pair[1].source_at)
        || insertions.len() > MAX_PARAGRAPH_GENERATED_INSERTIONS
        || block.ruby.iter().any(|annotation| {
            insertions.iter().any(|chunk| {
                annotation.bytes.start < chunk.source_at && chunk.source_at < annotation.bytes.end
            })
        })
        || block.first_letter.as_ref().is_some_and(|letter| {
            insertions.iter().any(|chunk| {
                letter.bytes.start <= chunk.source_at && chunk.source_at <= letter.bytes.end
            })
        })
    {
        return None;
    }
    Some(GeneratedEdges {
        prefix: prefix.text,
        prefix_typography: prefix.typography,
        prefix_hosts: prefix.hosts,
        insertions,
        suffix: suffix.text,
        suffix_start: 0,
        suffix_typography: suffix.typography,
        suffix_hosts: suffix.hosts,
    })
}

/// Move generated text owned by an atomic inline child or nested text float out
/// of the host paragraph projection and into that child's local text. A
/// mixed-owner insertion at a child boundary is ambiguous and keeps fallback.
fn split_nested_generated<'a>(
    source: &Source,
    candidates: &[Candidate],
    source_text_len: usize,
    generated: Option<GeneratedEdges<'a>>,
) -> Option<(
    Option<GeneratedEdges<'a>>,
    std::collections::HashMap<usize, Vec<GeneratedInsertion<'a>>>,
)> {
    let Some(mut generated) = generated else {
        return Some((None, std::collections::HashMap::new()));
    };
    let mut nested = std::collections::HashMap::<usize, Vec<GeneratedInsertion<'a>>>::new();

    let route = |chunk: &GeneratedInsertion<'a>,
                 nested: &mut std::collections::HashMap<usize, Vec<GeneratedInsertion<'a>>>|
     -> Option<bool> {
        let mut owners = candidates.iter().filter(|candidate| {
            !candidate.inline_wrapper
                && candidate.authored.start <= chunk.source_at
                && chunk.source_at <= candidate.authored.end
                && !chunk.hosts.is_empty()
                && chunk
                    .hosts
                    .iter()
                    .all(|&host| element_depth(source, candidate.element, host).is_some())
        });
        let Some(candidate) = owners.next() else {
            return Some(false);
        };
        if owners.next().is_some() {
            return None;
        }
        nested
            .entry(candidate.element)
            .or_default()
            .push(GeneratedInsertion {
                source_at: chunk.source_at,
                text: chunk.text.clone(),
                typography: chunk
                    .typography
                    .iter()
                    .map(|run| crate::book_style::pseudo::Run {
                        bytes: run.bytes.clone(),
                        style: run.style,
                        host: run.host,
                    })
                    .collect(),
                hosts: chunk.hosts.clone(),
            });
        Some(true)
    };

    let prefix = GeneratedInsertion {
        source_at: 0,
        text: std::mem::take(&mut generated.prefix),
        typography: std::mem::take(&mut generated.prefix_typography),
        hosts: std::mem::take(&mut generated.prefix_hosts),
    };
    if !prefix.text.is_empty() && !route(&prefix, &mut nested)? {
        generated.prefix = prefix.text;
        generated.prefix_typography = prefix.typography;
        generated.prefix_hosts = prefix.hosts;
    }

    let suffix = GeneratedInsertion {
        source_at: source_text_len,
        text: std::mem::take(&mut generated.suffix),
        typography: std::mem::take(&mut generated.suffix_typography),
        hosts: std::mem::take(&mut generated.suffix_hosts),
    };
    if !suffix.text.is_empty() && !route(&suffix, &mut nested)? {
        generated.suffix = suffix.text;
        generated.suffix_typography = suffix.typography;
        generated.suffix_hosts = suffix.hosts;
    }

    let mut host_insertions = Vec::with_capacity(generated.insertions.len());
    for insertion in std::mem::take(&mut generated.insertions) {
        if !route(&insertion, &mut nested)? {
            host_insertions.push(insertion);
        }
    }
    generated.insertions = host_insertions;
    for insertions in nested.values_mut() {
        insertions.sort_by_key(|insertion| insertion.source_at);
        if insertions.len() > MAX_PARAGRAPH_GENERATED_INSERTIONS {
            return None;
        }
    }
    Some((Some(generated), nested))
}

fn nested_float_text_offset(
    source_offset: usize,
    source: &Range<usize>,
    generated: &[GeneratedInsertion<'_>],
    affinity: crate::flow_projection::Affinity,
) -> Option<usize> {
    if source_offset < source.start || source_offset > source.end {
        return None;
    }
    let mut offset = source_offset - source.start;
    for insertion in generated {
        let at = insertion.source_at.clamp(source.start, source.end);
        if at < source_offset || (at == source_offset && affinity == Affinity::After) {
            offset = offset.checked_add(insertion.text.len())?;
        }
    }
    Some(offset)
}

/// Position a source item around generated pseudo text at the same source
/// boundary. The edge host and side determine whether the pseudo content is
/// before or after the item's element in DOM order. Mixed sides or missing
/// edge ownership remain on the normal fallback path.
fn nested_generated_affinity(
    source: &Source,
    edges: &[crate::book_style::pseudo::Edge],
    generated: &[GeneratedInsertion<'_>],
    source_offset: usize,
    item_element: usize,
) -> Option<Affinity> {
    let mut generated_precedes_item = None;
    for insertion in generated
        .iter()
        .filter(|insertion| insertion.source_at == source_offset)
    {
        if insertion.hosts.is_empty() {
            return None;
        }
        for &host in &insertion.hosts {
            let mut found_edge = false;
            for edge in edges
                .iter()
                .filter(|edge| edge.at == source_offset && edge.host == host)
            {
                found_edge = true;
                let item_is_inside_host = element_depth(source, item_element, host).is_some();
                let precedes = match edge.side {
                    crate::book_style::pseudo::Side::Before => host <= item_element,
                    crate::book_style::pseudo::Side::After if item_is_inside_host => false,
                    crate::book_style::pseudo::Side::After => host < item_element,
                };
                if generated_precedes_item.is_some_and(|known| known != precedes) {
                    return None;
                }
                generated_precedes_item = Some(precedes);
            }
            if !found_edge {
                return None;
            }
        }
    }
    Some(if generated_precedes_item.unwrap_or(false) {
        Affinity::After
    } else {
        Affinity::Before
    })
}

fn generated_precedes_element(
    source: &Source,
    styles: &[Style],
    edges: &[crate::book_style::pseudo::Edge],
    insertion: &GeneratedInsertion<'_>,
    item_element: usize,
) -> Option<bool> {
    if insertion.hosts.is_empty() {
        return None;
    }
    let mut result = None;
    for &host in &insertion.hosts {
        let mut exact = edges
            .iter()
            .filter(|edge| edge.host == host && edge.at == insertion.source_at)
            .map(|edge| edge.side);
        let side = if let Some(side) = exact.next() {
            if exact.any(|other| other != side) {
                return None;
            }
            side
        } else {
            let pair = styles.get(host)?.generated.as_ref()?;
            let matches = [
                (crate::book_style::pseudo::Side::Before, pair[0].as_ref()),
                (crate::book_style::pseudo::Side::After, pair[1].as_ref()),
            ]
            .into_iter()
            .filter_map(|(side, generated)| {
                generated
                    .filter(|generated| {
                        !generated.text.is_empty()
                            && (insertion.text == generated.text
                                || insertion.text.contains(&generated.text)
                                || generated.text.contains(&insertion.text))
                    })
                    .map(|_| side)
            })
            .collect::<Vec<_>>();
            let [side] = matches.as_slice() else {
                return None;
            };
            *side
        };
        let item_is_inside_host = element_depth(source, item_element, host).is_some();
        let precedes = match side {
            crate::book_style::pseudo::Side::Before => host <= item_element,
            crate::book_style::pseudo::Side::After if item_is_inside_host => false,
            crate::book_style::pseudo::Side::After => host < item_element,
        };
        if result.is_some_and(|known| known != precedes) {
            return None;
        }
        result = Some(precedes);
    }
    result
}

/// Place a paragraph-gap item around generated text at the same visible
/// boundary. A pseudo host must belong to exactly one of the gap's adjacent
/// source blocks; mixed ownership cannot be represented by one text offset.
fn nested_generated_gap_affinity(
    source: &Source,
    edges: &[crate::book_style::pseudo::Edge],
    generated: &[GeneratedInsertion<'_>],
    source_offset: usize,
    previous_block: usize,
    next_block: usize,
) -> Option<Affinity> {
    let mut generated_precedes_gap = None;
    for insertion in generated
        .iter()
        .filter(|insertion| insertion.source_at == source_offset)
    {
        if insertion.hosts.is_empty() {
            return None;
        }
        for &host in &insertion.hosts {
            if !edges
                .iter()
                .any(|edge| edge.at == source_offset && edge.host == host)
            {
                return None;
            }
            let owner = nested_flow_block_at_gap(source, host, previous_block, next_block)?;
            let precedes_gap = owner == previous_block;
            if generated_precedes_gap.is_some_and(|known| known != precedes_gap) {
                return None;
            }
            generated_precedes_gap = Some(precedes_gap);
        }
    }
    Some(if generated_precedes_gap.unwrap_or(true) {
        Affinity::After
    } else {
        Affinity::Before
    })
}

fn nested_float_source_segments(
    source: &Range<usize>,
    generated: &[GeneratedInsertion<'_>],
    output_len: usize,
) -> Option<Vec<Segment>> {
    let mut segments = Vec::with_capacity(generated.len().saturating_add(1));
    let mut source_at = source.start;
    let mut output_at = 0usize;
    for insertion in generated {
        let insertion_at = insertion.source_at;
        if insertion_at < source.start {
            // Edge pseudo text may be owned by the float while sitting just
            // before its first source-mapped text byte. It belongs at the
            // start of the child layout, but has no source segment of its own.
            if source_at != source.start || !segments.is_empty() {
                return None;
            }
            output_at = output_at.checked_add(insertion.text.len())?;
            continue;
        }
        if insertion_at > source.end {
            // Likewise, trailing edge pseudo text can follow the last mapped
            // byte when the float's authored range includes trailing space.
            if source_at < source.end {
                let len = source.end.checked_sub(source_at)?;
                segments.push(Segment {
                    source: source_at..source.end,
                    offset: output_at,
                    display_end: None,
                });
                output_at = output_at.checked_add(len)?;
                source_at = source.end;
            }
            output_at = output_at.checked_add(insertion.text.len())?;
            continue;
        }
        if insertion_at < source_at {
            return None;
        }
        if source_at < insertion_at {
            let len = insertion_at.checked_sub(source_at)?;
            segments.push(Segment {
                source: source_at..insertion_at,
                offset: output_at,
                display_end: None,
            });
            output_at = output_at.checked_add(len)?;
        }
        output_at = output_at.checked_add(insertion.text.len())?;
        source_at = insertion_at;
    }
    if source_at < source.end {
        segments.push(Segment {
            source: source_at..source.end,
            offset: output_at,
            display_end: None,
        });
        output_at = output_at.checked_add(source.end.checked_sub(source_at)?)?;
    }
    (output_at == output_len).then_some(segments)
}

/// Project generated-style ranges from canonical text into one atomic child's
/// text after nested pseudo-text insertions. Split at each insertion so an
/// outer style never leaks onto text generated by the child itself.
fn generated_typography_for_child<'a>(
    source_runs: &[crate::book_style::pseudo::Run<'a>],
    child_source: &Range<usize>,
    insertions: &[GeneratedInsertion<'_>],
) -> Option<Vec<crate::book_style::pseudo::Run<'a>>> {
    let mut output = Vec::new();
    for run in source_runs {
        let Some(overlap) = intersection(&run.bytes, child_source) else {
            continue;
        };
        let mut boundaries = Vec::with_capacity(insertions.len().saturating_add(2));
        boundaries.push(overlap.start);
        boundaries.extend(
            insertions
                .iter()
                .map(|insertion| insertion.source_at)
                .filter(|&at| overlap.start < at && at < overlap.end),
        );
        boundaries.push(overlap.end);
        boundaries.sort_unstable();
        boundaries.dedup();
        for pair in boundaries.windows(2) {
            let source = pair[0]..pair[1];
            if source.is_empty() {
                continue;
            }
            let start = nested_float_text_offset(
                source.start,
                child_source,
                insertions,
                crate::flow_projection::Affinity::After,
            )?;
            let end = nested_float_text_offset(
                source.end,
                child_source,
                insertions,
                crate::flow_projection::Affinity::Before,
            )?;
            if end.checked_sub(start)? != source.len() {
                return None;
            }
            if output.len() == MAX_PARAGRAPH_GENERATED_TYPOGRAPHY {
                return None;
            }
            output.push(crate::book_style::pseudo::Run {
                bytes: start..end,
                style: run.style,
                host: run.host,
            });
        }
    }
    Some(output)
}

fn nested_float_text<'a>(
    block: &LayoutBlock<'_>,
    source: &Range<usize>,
    authored: &Range<usize>,
    generated: &[GeneratedInsertion<'a>],
) -> Option<(
    String,
    Vec<StyledText>,
    Vec<crate::book_style::pseudo::Run<'a>>,
)> {
    let mut text = String::new();
    let mut runs = Vec::new();
    let mut generated_runs = Vec::new();
    let mut cursor = source.start;
    for insertion in generated {
        if insertion.source_at < authored.start || insertion.source_at > authored.end {
            return None;
        }
        let at = insertion.source_at.clamp(source.start, source.end);
        if at < cursor {
            return None;
        }
        let run_offset = text.len();
        if cursor < at {
            text.push_str(block.text.get(cursor..at)?);
            runs.extend(slice_runs(block, &(cursor..at), run_offset));
        }
        let generated_offset = text.len();
        text.push_str(&insertion.text);
        for run in &insertion.typography {
            let start = generated_offset.checked_add(run.bytes.start)?;
            let end = generated_offset.checked_add(run.bytes.end)?;
            if start > end || end > text.len() {
                return None;
            }
            generated_runs.push(crate::book_style::pseudo::Run {
                bytes: start..end,
                style: run.style,
                host: run.host,
            });
        }
        cursor = at;
        if text.len() > MAX_PARAGRAPH_BOX_BYTES {
            return None;
        }
    }
    if cursor < source.end {
        let run_offset = text.len();
        text.push_str(block.text.get(cursor..source.end)?);
        runs.extend(slice_runs(block, &(cursor..source.end), run_offset));
    }
    if text.is_empty() || text.len() > MAX_PARAGRAPH_BOX_BYTES {
        return None;
    }
    Some((text, runs, generated_runs))
}

fn nested_wrapper_plan<'a>(
    block: &LayoutBlock<'_>,
    source: &Source,
    styles: &'a [Style],
    inline_images: &[InlineImageBox],
    width: u32,
    settings: Settings,
    candidates: &[Candidate],
    remaining: usize,
    generated: Option<GeneratedEdges<'a>>,
) -> Option<Plan<'a>> {
    if candidates.len().checked_mul(2)? > remaining
        || candidates.len() > MAX_PARAGRAPH_BOXES
        || candidates.iter().any(|candidate| !candidate.inline_wrapper)
    {
        return None;
    }
    let mut wrappers = Vec::with_capacity(candidates.len());
    for (index, candidate) in candidates.iter().enumerate() {
        if candidate.authored.start >= candidate.authored.end
            || candidate.authored.end > block.text.len()
        {
            return None;
        }
        let style = &styles[candidate.element];
        let edge = |length: crate::book_style::CssLength| {
            length.box_pixels_with_settings(width, &settings)
        };
        let wrapper_rtl = crate::publisher_padding::paragraph_is_rtl(
            style.direction,
            &block.text[candidate.text.clone()],
        );
        if style.float_side.is_some()
            || style.preformatted_spaces
            || matches!(style.image_height, Some(height) if !matches!(height, ImageLength::Auto))
            || style.min_width.is_some()
            || style.image_max_width.is_some()
            || style.min_height.is_some()
            || style.image_max_height.is_some()
            || matches!(style.image_width, Some(ImageLength::FitContent))
        {
            return None;
        }
        let (start_id, end_id) = inline_wrapper_spacer_ids(index)?;
        let border = style
            .borders
            .as_ref()
            .map_or([Stroke::default(); 4], |edges| {
                std::array::from_fn(|index| {
                    let mut stroke = Stroke::read_with_settings(edges[index], &settings);
                    if !style.flow.painted {
                        stroke.gray = None;
                    }
                    stroke
                })
            });
        let padding = [
            style.vertical_padding[0],
            style.padding[1],
            style.vertical_padding[1],
            style.padding[0],
        ]
        .map(edge);
        let horizontal = style.horizontal_margin.map(|margin| match margin {
            BoxMargin::Length(length) => edge(length),
            BoxMargin::Auto => 0.0,
        });
        let vertical = style.vertical_margin.map(edge);
        let margin = [vertical[0], horizontal[1], vertical[1], horizontal[0]];
        if margin.iter().any(|value| !value.is_finite()) {
            return None;
        }
        let left = margin[3] + padding[3] + border[3].width as f32;
        let right = margin[1] + padding[1] + border[1].width as f32;
        let vertical_start = margin[0] + padding[0] + border[0].width as f32;
        let vertical_end = margin[2] + padding[2] + border[2].width as f32;
        if ![left, right, vertical_start, vertical_end]
            .into_iter()
            .all(f32::is_finite)
            || left.abs() > width as f32
            || right.abs() > width as f32
            || vertical_start.abs() > settings.text_height() as f32
            || vertical_end.abs() > settings.text_height() as f32
            || width as f32
                - padding[1]
                - padding[3]
                - border[1].width as f32
                - border[3].width as f32
                - margin[1]
                - margin[3]
                < 1.0
        {
            return None;
        }
        wrappers.push(WrapperFlow {
            source: candidate.authored.clone(),
            element: candidate.element,
            start_id,
            end_id,
            start_width: if wrapper_rtl { right } else { left },
            end_width: if wrapper_rtl { left } else { right },
            decoration: InlineDecoration {
                source: candidate.authored.clone(),
                layout: None,
                full_width: false,
                outer_box: false,
                rtl: wrapper_rtl,
                border,
                padding,
                margin,
                gray: style.background.filter(|_| style.flow.painted),
                image_offsets: inline_images
                    .iter()
                    .filter(|image| {
                        element_depth(source, candidate.element, image.element).is_some()
                    })
                    .map(|image| image.source_offset)
                    .collect(),
                child_boxes: Vec::new(),
                start_spacer: start_id,
                end_spacer: end_id,
            },
        });
    }

    for (index, current) in wrappers.iter().enumerate() {
        for other in &wrappers[index + 1..] {
            if intersection(&current.source, &other.source).is_some()
                && !(current.source.start <= other.source.start
                    && other.source.end <= current.source.end)
                && !(other.source.start <= current.source.start
                    && current.source.end <= other.source.end)
            {
                return None;
            }
        }
    }

    let mut starts = BTreeMap::<usize, Vec<usize>>::new();
    let mut ends = BTreeMap::<usize, Vec<usize>>::new();
    for (index, wrapper) in wrappers.iter().enumerate() {
        starts.entry(wrapper.source.start).or_default().push(index);
        ends.entry(wrapper.source.end).or_default().push(index);
    }
    for at in starts.values_mut() {
        at.sort_by(|a, b| {
            element_depth(source, block.element, wrappers[*a].element).cmp(&element_depth(
                source,
                block.element,
                wrappers[*b].element,
            ))
        });
    }
    for at in ends.values_mut() {
        at.sort_by(|a, b| {
            element_depth(source, block.element, wrappers[*b].element).cmp(&element_depth(
                source,
                block.element,
                wrappers[*a].element,
            ))
        });
    }
    let mut positions: Vec<_> = starts.keys().chain(ends.keys()).copied().collect();
    positions.sort_unstable();
    positions.dedup();

    let mut plan = Plan::new(generated);
    plan.text.decorations.reserve(wrappers.len());
    plan.items.reserve(wrappers.len() * 2);
    let mut cursor = 0;
    for position in positions {
        if position < cursor {
            return None;
        }
        plan.append(block, cursor..position, &[])?;
        if let Some(at) = ends.get(&position) {
            for &index in at {
                let wrapper = &wrappers[index];
                plan.items.push(InlineBox {
                    id: wrapper.end_id,
                    index: plan.text.text.len(),
                    kind: InlineBoxKind::InFlowEnd,
                    width: wrapper.end_width,
                    height: 0.0,
                    baseline: Some(0.0),
                    vertical_align: parley::VerticalAlign::BASELINE,
                });
            }
        }
        if let Some(at) = starts.get(&position) {
            for &index in at {
                let wrapper = &wrappers[index];
                plan.items.push(InlineBox {
                    id: wrapper.start_id,
                    index: plan.text.text.len(),
                    kind: InlineBoxKind::InFlowStart,
                    width: wrapper.start_width,
                    height: 0.0,
                    baseline: Some(0.0),
                    vertical_align: parley::VerticalAlign::BASELINE,
                });
                plan.text.decorations.push(InlineDecoration {
                    source: wrapper.decoration.source.clone(),
                    layout: None,
                    full_width: false,
                    outer_box: false,
                    rtl: wrapper.decoration.rtl,
                    border: wrapper.decoration.border,
                    padding: wrapper.decoration.padding,
                    margin: wrapper.decoration.margin,
                    gray: wrapper.decoration.gray,
                    image_offsets: wrapper.decoration.image_offsets.clone(),
                    child_boxes: wrapper.decoration.child_boxes.clone(),
                    start_spacer: wrapper.start_id,
                    end_spacer: wrapper.end_id,
                });
            }
        }
        cursor = position;
    }
    plan.append(block, cursor..block.text.len(), &[])?;
    plan.finish_generated()?;
    Some(plan)
}

fn nested_float_identity_matches(
    original: crate::float_layout::Spec,
    resolved: crate::float_layout::Spec,
) -> bool {
    original.owner == resolved.owner
        && original.side == resolved.side
        && original.gray == resolved.gray
}

/// Recompute a nested raster's display dimensions at the width where its
/// containing inline block or table cell is finally composed. The cached
/// grayscale preview is sampled at these dimensions by `Illustration::draw`,
/// so this does not need a second decoded image or another raster cache.
fn nested_raster_display(
    image: NestedRasterFloat,
    source_image: &crate::source::EmbeddedImage,
    style: &Style,
    spec: crate::float_layout::Spec,
    width: u32,
    settings: Settings,
) -> Option<(u32, u32)> {
    let sizing = super::ImageSizing::new_with_float_width(
        source_image,
        settings,
        style,
        false,
        width,
        spec.content_width,
        spec.edges,
        spec.percentage_height,
    );
    // The float planner carries bounded intrinsic-size probes for auto-sized
    // resources. Fixed-size resources may not need that probe, so use their
    // already resolved aspect ratio when recomposing them.
    let (intrinsic_width, intrinsic_height) = image
        .spec
        .intrinsic_size
        .filter(|(width, height)| {
            width.is_finite() && height.is_finite() && *width > 0.0 && *height > 0.0
        })
        .map(|(width, height)| (width.round() as u32, height.round() as u32))
        .unwrap_or(image.display);
    let display = sizing.target(intrinsic_width.max(1), intrinsic_height.max(1));
    (display.0 > 0 && display.1 > 0).then_some(display)
}

pub(super) fn layout_with_nested_raster_floats(
    context: &mut LayoutContext<PaintBrush>,
    fonts: &mut FontContext,
    child: &LayoutBlock<'_>,
    source: &Source,
    styles: &[Style],
    width: u32,
    settings: Settings,
    indent: LineIndent,
    rules: &Rules,
    in_flow_items: &[InlineBox],
    float_images: &[NestedRasterFloat],
    indent_ranges: &[IndentRange],
    initial_contour: Option<crate::float_layout::Contour>,
) -> Option<(
    Layout<PaintBrush>,
    Vec<super::RubyOverlay>,
    Vec<NestedRasterPlacement>,
    f32,
)> {
    if width == 0 || float_images.is_empty() || float_images.len() > MAX_INLINE_IMAGE_BOXES {
        return None;
    }
    let alignment_ranges = if matches!(
        settings.alignment,
        crate::TextAlignment::Publisher | crate::TextAlignment::FootnoteJustify
    ) {
        paragraph_alignment_ranges(child, child.element, source, styles)
    } else {
        Vec::new()
    };
    let mut resolved = Vec::with_capacity(float_images.len());
    let mut items = in_flow_items.to_vec();
    for (anchor_index, image) in float_images.iter().enumerate() {
        if image.source_offset > child.text.len()
            || !child.text.is_char_boundary(image.source_offset)
            || image.display.0 == 0
            || image.display.1 == 0
        {
            return None;
        }
        let source_block_index = image.spec.source_block?;
        let source_block = source.blocks.get(source_block_index)?;
        let source_image = source_block
            .images
            .iter()
            .find(|source_image| source_image.element == image.element)?;
        let spec = crate::float_layout::nested_image_spec(
            source,
            styles,
            source_image,
            source_block,
            width,
            settings,
            source_block_index,
            image.spec.intrinsic_size,
            source_block_index,
        )?;
        if !nested_float_identity_matches(image.spec, spec) {
            return None;
        }
        let display = nested_raster_display(
            *image,
            source_image,
            &styles[image.element],
            spec,
            width,
            settings,
        )?;
        let id = float_image_anchor_id(anchor_index)?;
        if let Some(anchor) = items.iter().find(|item| item.id == id) {
            if anchor.index != image.source_offset {
                return None;
            }
        } else {
            items.push(InlineBox {
                id,
                index: image.source_offset,
                kind: InlineBoxKind::InFlow,
                width: 0.0,
                height: 0.0,
                baseline: Some(0.0),
                vertical_align: parley::VerticalAlign::BASELINE,
            });
        }
        resolved.push((*image, spec, display, image.clear, id));
    }
    items.sort_by_key(|item| item.index);
    resolved.sort_by_key(|(image, _, _, _, _)| (image.source_offset, image.element));

    let mut flow = crate::float_layout::Flow::default();
    let mut placements = Vec::with_capacity(resolved.len());
    for (image, spec, display, clear, anchor_id) in resolved {
        let contour = match (
            initial_contour,
            flow.contour(0.0, width, settings.font_size * 4.0),
        ) {
            (Some(initial), Some(floats)) => Some(initial.combine(floats)?),
            (Some(initial), None) => Some(initial),
            (None, floats) => floats,
        };
        let (preview, _) = layout_with_images_and_alignment_and_indent_ranges(
            context,
            fonts,
            child,
            width,
            settings,
            styles,
            &items,
            indent,
            rules,
            contour,
            &alignment_ranges,
            indent_ranges,
        );
        let line = preview
            .lines()
            .find(|line| {
                line.items().any(
                    |item| matches!(item, PositionedLayoutItem::InlineBox(item) if item.id == anchor_id),
                )
            })
            .or_else(|| {
                // Keep the byte anchor as a defensive fallback for layout
                // providers that omit a zero-size inline marker from line
                // items. The marker is authoritative whenever it survives.
                preview.lines().find(|line| {
                    line.text_range().start <= image.source_offset
                        && image.source_offset < line.text_range().end
                })
            })
            .or_else(|| {
                preview
                    .lines()
                    .find(|line| line.text_range().start >= image.source_offset)
            })
            .or_else(|| {
                (image.source_offset >= preview.text_len())
                    .then(|| preview.lines().last())
                    .flatten()
            });
        let anchor_y = if child.text.is_empty() {
            // An empty child may still produce a line for a zero-size inline
            // marker. Its coordinates can include a parent's contour, so the
            // marker is not a text-flow anchor; use the child top edge.
            0.0
        } else {
            line?.metrics().content_block_min_coord.max(0.0)
        };
        let (outer_left, outer_top) = flow.place_nested(spec, clear, width, anchor_y);
        let content_left = spec.edges.content_left_signed(outer_left);
        let content_top = outer_top + spec.edges.margin[0] as f32 + spec.edges.inset(0) as f32;
        let outer_bottom = content_top
            + display.1 as f32
            + spec.edges.inset(2) as f32
            + spec.edges.margin[2] as f32;
        let mut contour_spec = spec;
        contour_spec.width = contour_spec.width.min(width);
        flow.record(
            contour_spec,
            outer_left.max(0) as u32,
            outer_top,
            outer_bottom,
        )
        .ok()?;
        placements.push(NestedRasterPlacement {
            illustration: image.illustration,
            source_offset: image.source_offset,
            anchor_id,
            display,
            spec,
            outer_left,
            outer_top,
            content_left,
            content_top,
            outer_bottom,
        });
    }
    let contour = match (
        initial_contour,
        flow.contour(0.0, width, settings.font_size * 4.0),
    ) {
        (Some(initial), Some(floats)) => Some(initial.combine(floats)?),
        (Some(initial), None) => Some(initial),
        (None, floats) => floats,
    };
    let (layout, ruby) = layout_with_images_and_alignment_and_indent_ranges(
        context,
        fonts,
        child,
        width,
        settings,
        styles,
        &items,
        indent,
        rules,
        contour,
        &alignment_ranges,
        indent_ranges,
    );
    let line_extent = layout
        .lines()
        .map(|line| line.metrics().content_block_max_coord)
        .fold(layout.height(), f32::max);
    let extent = line_extent.max(flow.finish(0.0));
    Some((layout, ruby, placements, extent))
}

fn apply_float_event_gaps(
    layout: &mut Layout<PaintBrush>,
    event_id: u64,
    event_source_offset: usize,
    gaps: &[(usize, u64, f32)],
) -> Option<f32> {
    let event_line = layout.lines().enumerate().find_map(|(index, line)| {
        line.items().any(|item| {
            matches!(item, PositionedLayoutItem::InlineBox(item) if item.id == event_id)
        }).then_some(index)
    })?;
    let mut same_line_offset = 0.0_f32;
    for &(source_offset, gap_id, requested) in gaps {
        if source_offset > event_source_offset {
            continue;
        }
        let gap_line = layout.lines().enumerate().find_map(|(index, line)| {
            line.items().any(|item| {
                matches!(item, PositionedLayoutItem::InlineBox(item) if item.id == gap_id)
            }).then_some(index)
        })?;
        let offset = match layout.shift_lines_after_inline_box(gap_id, requested) {
            Some((_, offset)) => offset,
            None if gap_line == event_line => requested,
            None => return None,
        };
        if gap_line == event_line {
            same_line_offset += offset;
        }
    }
    same_line_offset.is_finite().then_some(same_line_offset)
}

/// Compose text around nested text and sibling raster floats in a bounded child.
/// The child-flow planner owns the text anchors; this pass resolves both event
/// types in source order against the progressively reduced contour, positions
/// their boxes, then shapes the final source-mapped text around that flow. An
/// auto-width owner is admitted only when its measured text width can contain
/// every nested text float; otherwise normal flow remains the fallback.
fn layout_with_nested_text_floats(
    context: &mut LayoutContext<PaintBrush>,
    fonts: &mut FontContext,
    child: &LayoutBlock<'_>,
    source: &Source,
    width: u32,
    settings: Settings,
    styles: &[Style],
    rules: &Rules,
    plan: &mut Plan<'_>,
    float_images: &[NestedRasterFloat],
    indent: LineIndent,
    indent_ranges: &[IndentRange],
    flow_gaps: &[(usize, u64, f32)],
) -> Option<(
    Layout<PaintBrush>,
    Vec<super::RubyOverlay>,
    Vec<NestedRasterPlacement>,
    f32,
)> {
    if width == 0
        || plan.float_anchors.is_empty()
        || float_images.len() > MAX_INLINE_IMAGE_BOXES
        || plan.float_anchors.len() > MAX_PARAGRAPH_BOXES
    {
        return None;
    }
    let ruby = match projected_ruby(child, &plan.text) {
        Some(ruby) => ruby,
        None => return None,
    };
    let mut host = child
        .text_fragment(
            child.element,
            &plan.text.text,
            std::mem::take(&mut plan.runs),
        )
        .with_joined_ruby(ruby);
    host.generated = &plan.typography;
    host.text_backgrounds = child
        .text_backgrounds
        .iter()
        .flat_map(|background| {
            plan.text.layout_spans(&background.bytes).map(|bytes| {
                crate::flow_view::TextBackground {
                    bytes,
                    gray: background.gray,
                }
            })
        })
        .collect();
    if let Some(letter) = &child.first_letter {
        if letter.rule.placement.is_some() {
            return None;
        }
        let Some(letter_start) = plan.text.layout_offset(letter.bytes.start, Affinity::After) else {
            return None;
        };
        let Some(letter_end) = plan.text.layout_offset(letter.bytes.end, Affinity::Before) else {
            return None;
        };
        if letter_start >= letter_end {
            // The source character was removed from the local flow or its
            // projected range collapsed at a child-box boundary.
            return None;
        }
        host.first_letter = Some(crate::book_style::pseudo::LetterRun {
            bytes: letter_start..letter_end,
            ..letter.clone()
        });
    }
    let alignment_ranges = if matches!(
        settings.alignment,
        crate::TextAlignment::Publisher | crate::TextAlignment::FootnoteJustify
    ) {
        paragraph_alignment_ranges(&host, host.element, source, styles)
    } else {
        Vec::new()
    };
    let mut items = plan.items.clone();
    let mut anchors = plan.float_anchors.clone();
    anchors.sort_by_key(|anchor| (anchor.source_offset, anchor.element));

    #[derive(Clone, Copy)]
    enum Event {
        Text(FloatAnchor),
        Raster {
            image: NestedRasterFloat,
            spec: crate::float_layout::Spec,
            display: (u32, u32),
            anchor_id: u64,
        },
    }

    let mut events = Vec::with_capacity(anchors.len() + float_images.len());
    for anchor in anchors {
        events.push((anchor.source_offset, anchor.element, Event::Text(anchor)));
    }
    for (anchor_index, image) in float_images.iter().copied().enumerate() {
        if image.source_offset > host.text.len()
            || !host.text.is_char_boundary(image.source_offset)
            || image.display.0 == 0
            || image.display.1 == 0
        {
            return None;
        }
        let source_block_index = image.spec.source_block?;
        let source_block = source.blocks.get(source_block_index)?;
        let source_image = source_block
            .images
            .iter()
            .find(|source_image| source_image.element == image.element)?;
        let spec = crate::float_layout::nested_image_spec(
            source,
            styles,
            source_image,
            source_block,
            width,
            settings,
            source_block_index,
            image.spec.intrinsic_size,
            source_block_index,
        )?;
        if !nested_float_identity_matches(image.spec, spec) {
            return None;
        }
        let display = nested_raster_display(
            image,
            source_image,
            &styles[image.element],
            spec,
            width,
            settings,
        )?;
        let anchor_id = float_image_anchor_id(anchor_index)?;
        items.push(InlineBox {
            id: anchor_id,
            index: image.source_offset,
            kind: InlineBoxKind::InFlow,
            width: 0.0,
            height: 0.0,
            baseline: Some(0.0),
            vertical_align: parley::VerticalAlign::BASELINE,
        });
        events.push((
            image.source_offset,
            image.element,
            Event::Raster {
                image,
                spec,
                display,
                anchor_id,
            },
        ));
    }
    items.sort_by_key(|item| item.index);
    events.sort_by_key(|(source_offset, element, _)| (*source_offset, *element));

    let mut flow = crate::float_layout::Flow::default();
    let mut placements = Vec::with_capacity(float_images.len());
    for (_, _, event) in events {
        let contour = flow.contour(0.0, width, settings.font_size * 4.0);
        let mut preview = layout_with_images_and_alignment_ranges(
            context,
            fonts,
            &host,
            width,
            settings,
            styles,
            &items,
            LineIndent::default(),
            rules,
            contour,
            &alignment_ranges,
        )
        .0;
        let (event_source_offset, event_id) = match &event {
            Event::Text(anchor) => (anchor.source_offset, anchor.item_id),
            Event::Raster {
                image, anchor_id, ..
            } => (image.source_offset, *anchor_id),
        };
        let same_line_offset = apply_float_event_gaps(
            &mut preview,
            event_id,
            event_source_offset,
            flow_gaps,
        )?;
        match event {
            Event::Text(anchor) => {
                let line = preview
                    .lines()
                    .find(|line| {
                        line.items().any(|item| {
                            matches!(item, PositionedLayoutItem::InlineBox(item) if item.id == anchor.item_id)
                        })
                    })
                    .or_else(|| {
                        preview.lines().find(|line| {
                            line.text_range().start <= anchor.source_offset
                                && anchor.source_offset < line.text_range().end
                        })
                    })
                    .or_else(|| {
                        preview
                            .lines()
                            .find(|line| line.text_range().start >= anchor.source_offset)
                    })
                    .or_else(|| {
                        (anchor.source_offset >= preview.text_len())
                            .then(|| preview.lines().last())
                            .flatten()
                    });
                let line_y = line
                    .map(|line| line.metrics().content_block_min_coord.max(0.0))
                    .or_else(|| host.text.is_empty().then_some(0.0));
                let Some(line_y) = line_y else {
                    return None;
                };
                let line_y = line_y + same_line_offset;
                let (outer_left, outer_top) =
                    flow.place_nested(anchor.spec, anchor.clear, width, line_y);
                let content_left = anchor.spec.edges.content_left_signed(outer_left);
                let content_top = outer_top
                    + anchor.spec.edges.margin[0] as f32
                    + anchor.spec.edges.inset(0) as f32;
                let Some(boxed) = plan.text.boxes.get_mut(anchor.box_id) else {
                    return None;
                };
                let outer_bottom = content_top
                    + boxed.content_height()
                    + anchor.spec.edges.inset(2) as f32
                    + anchor.spec.edges.margin[2] as f32;
                boxed.set_float_position(content_left as f32, content_top);
                let mut contour_spec = anchor.spec;
                contour_spec.width = contour_spec.width.min(width);
                if flow.record(
                    contour_spec,
                    outer_left.max(0) as u32,
                    outer_top,
                    outer_bottom,
                ).is_err() {
                    return None;
                }
            }
            Event::Raster {
                image,
                spec,
                display,
                anchor_id,
            } => {
                let line = preview
                    .lines()
                    .find(|line| {
                        line.items().any(|item| {
                            matches!(item, PositionedLayoutItem::InlineBox(item) if item.id == anchor_id)
                        })
                    })
                    .or_else(|| {
                        preview.lines().find(|line| {
                            line.text_range().start <= image.source_offset
                                && image.source_offset < line.text_range().end
                        })
                    })
                    .or_else(|| {
                        preview
                            .lines()
                            .find(|line| line.text_range().start >= image.source_offset)
                    })
                    .or_else(|| {
                        (image.source_offset >= preview.text_len())
                            .then(|| preview.lines().last())
                            .flatten()
                    });
                let anchor_y = match line {
                    Some(line) => line.metrics().content_block_min_coord.max(0.0),
                    None if host.text.is_empty() => 0.0,
                    None => return None,
                } + same_line_offset;
                let (outer_left, outer_top) = flow.place_nested(spec, image.clear, width, anchor_y);
                let content_left = spec.edges.content_left_signed(outer_left);
                let content_top =
                    outer_top + spec.edges.margin[0] as f32 + spec.edges.inset(0) as f32;
                let outer_bottom = content_top
                    + display.1 as f32
                    + spec.edges.inset(2) as f32
                    + spec.edges.margin[2] as f32;
                let mut contour_spec = spec;
                contour_spec.width = contour_spec.width.min(width);
                flow.record(
                    contour_spec,
                    outer_left.max(0) as u32,
                    outer_top,
                    outer_bottom,
                )
                .ok()?;
                placements.push(NestedRasterPlacement {
                    illustration: image.illustration,
                    source_offset: image.source_offset,
                    anchor_id,
                    display,
                    spec,
                    outer_left,
                    outer_top,
                    content_left,
                    content_top,
                    outer_bottom,
                });
            }
        }
    }
    let contour = flow.contour(0.0, width, settings.font_size * 4.0);
    let mapped_indent_ranges = indent_ranges
        .iter()
        .flat_map(|range| {
            plan.text.layout_spans(&range.range).map(|bytes| {
                let mut range = range.clone();
                range.range = bytes;
                range
            })
        })
        .collect::<Vec<_>>();
    let (layout, ruby) = layout_with_images_and_alignment_and_indent_ranges(
        context,
        fonts,
        &host,
        width,
        settings,
        styles,
        &items,
        indent,
        rules,
        contour,
        &alignment_ranges,
        &mapped_indent_ranges,
    );
    let line_extent = layout
        .lines()
        .map(|line| line.metrics().content_block_max_coord)
        .fold(layout.height(), f32::max);
    let extent = line_extent.max(flow.finish(0.0));
    Some((layout, ruby, placements, extent))
}

#[allow(clippy::too_many_arguments)]
pub(super) fn plan<'a>(
    context: &mut LayoutContext<PaintBrush>,
    fonts: &mut FontContext,
    block: &LayoutBlock<'a>,
    source: &Source,
    styles: &'a [Style],
    width: u32,
    settings: Settings,
    rules: &Rules,
    remaining: usize,
    source_inline_items: &[InlineBox],
    block_breaks: &[usize],
    block_break_slots: &[(usize, usize)],
    inline_images: &[InlineImageBox],
    nested_raster_floats: &[NestedRasterFloat],
    generated: Option<&generated::Plan<'a>>,
    nested_flow_boxes: &mut [Option<NestedFlowBox>],
    allow_direct_host_floats: bool,
) -> Option<Plan<'a>> {
    let generated_plan = generated;
    let generated = match generated_plan {
        Some(plan) => edge_generated(block, plan).map(Some),
        None => Some(None),
    };
    let generated = generated?;
    let has_unmapped_generated_content = generated.is_none()
        && (styles
            .get(block.element)
            .is_some_and(|style| style.generated.is_some())
            || block.pseudo_edges.iter().any(|edge| {
                styles
                    .get(edge.host)
                    .is_some_and(|style| style.generated.is_some())
            }));
    if remaining == 0
        || has_unmapped_generated_content
        || inline_images.len() > MAX_INLINE_IMAGE_BOXES
        || inline_images.iter().any(|image| {
            image.item.kind != InlineBoxKind::InFlow && image.item.kind != InlineBoxKind::Block
        })
    {
        return None;
    }
    let atomic_anchors = nested_flow_boxes
        .iter()
        .filter_map(Option::as_ref)
        .map(|flow_box| (flow_box.element, flow_box.source_offset))
        .chain(
            block
                .images
                .iter()
                .map(|image| (image.element, image.offset)),
        )
        .chain(
            inline_images
                .iter()
                .map(|image| (image.element, image.source_offset)),
        )
        .chain(
            nested_raster_floats
                .iter()
                .map(|image| (image.element, image.source_offset)),
        )
        .collect::<Vec<_>>();
    let float_candidates_result = if allow_direct_host_floats {
        let host_range = 0..block.text.len();
        text_float_candidates_in_host(
            block,
            source,
            styles,
            block_breaks,
            &atomic_anchors,
            &host_range,
        )
    } else {
        text_float_candidates_with_anchors(block, source, styles, block_breaks, &atomic_anchors)
    };
    let Some(float_candidates) = float_candidates_result else {
        return None;
    };
    if !float_candidates.is_empty()
        && (settings.float_mode == crate::FloatMode::Ignore
            || float_candidates.len() > remaining.min(MAX_PARAGRAPH_BOXES))
    {
        return None;
    }
    let nested_table_roots = nested_flow_boxes
        .iter()
        .filter_map(|flow_box| flow_box.as_ref().map(|flow_box| flow_box.element))
        .filter(|&element| {
            styles
                .get(element)
                .is_some_and(|style| matches!(style.display, Display::InlineTable | Display::Table))
        })
        .collect::<Vec<_>>();
    let mut candidates = if float_candidates.is_empty() {
        let candidates = boxes_excluding_nested_tables(
            block,
            source,
            styles,
            remaining.min(MAX_PARAGRAPH_BOXES),
            &nested_table_roots,
        );
        let Some(candidates) = candidates else {
            return None;
        };
        candidates
    } else if settings.inline_block_mode == InlineBlockMode::Ignore {
        float_candidates
    } else {
        let candidates = merge_sibling_float_and_atomic_candidates(
            block,
            source,
            styles,
            float_candidates,
            block_breaks,
            remaining.min(MAX_PARAGRAPH_BOXES),
        );
        let Some(candidates) = candidates else {
            return None;
        };
        candidates
    };
    for candidate in &mut candidates {
        for source_offset in nested_raster_floats
            .iter()
            .filter(|image| element_depth(source, candidate.element, image.element).is_some())
            .map(|image| image.source_offset)
            .chain(
                inline_images
                    .iter()
                    .filter(|image| {
                        element_depth(source, candidate.element, image.element).is_some()
                    })
                    .map(|image| image.source_offset),
            )
        {
            if source_offset < candidate.authored.start
                && candidate.text.start == candidate.authored.start
                && block
                    .text
                    .get(source_offset..candidate.authored.start)
                    .is_some_and(|gap| gap.chars().all(char::is_whitespace))
            {
                candidate.authored.start = source_offset;
                candidate.text.start = source_offset;
            } else if source_offset > candidate.authored.end
                && candidate.text.end == candidate.authored.end
                && block
                    .text
                    .get(candidate.authored.end..source_offset)
                    .is_some_and(|gap| gap.chars().all(char::is_whitespace))
            {
                candidate.authored.end = source_offset;
                candidate.text.end = source_offset;
            }
        }
    }
    if let Some(generated) = generated.as_ref() {
        for candidate in &mut candidates {
            for insertion in &generated.insertions {
                if insertion.hosts.is_empty()
                    || !insertion
                        .hosts
                        .iter()
                        .all(|&host| element_depth(source, candidate.element, host).is_some())
                {
                    continue;
                }
                let source_offset = insertion.source_at;
                if source_offset < candidate.authored.start
                    && candidate.text.start == candidate.authored.start
                    && block
                        .text
                        .get(source_offset..candidate.authored.start)
                        .is_some_and(|gap| gap.chars().all(char::is_whitespace))
                {
                    candidate.authored.start = source_offset;
                    candidate.text.start = source_offset;
                } else if source_offset > candidate.authored.end
                    && candidate.text.end == candidate.authored.end
                    && block
                        .text
                        .get(candidate.authored.end..source_offset)
                        .is_some_and(|gap| gap.chars().all(char::is_whitespace))
                {
                    candidate.authored.end = source_offset;
                    candidate.text.end = source_offset;
                }
            }
        }
    }
    let has_precomposed_generated_text =
        generated_plan.is_some_and(|plan| precomposed_generated_text(block, plan));
    let mut routed_precomposed_generated = Vec::new();
    if has_precomposed_generated_text {
        for candidate in &mut candidates {
            loop {
                let previous = candidate.authored.clone();
                for run in block.generated {
                    let Some(host) = run.host else { continue };
                    if element_depth(source, candidate.element, host).is_none() {
                        continue;
                    }
                    if run.bytes.end == candidate.authored.start
                        && run.bytes.start < candidate.authored.start
                    {
                        candidate.authored.start = run.bytes.start;
                    }
                    if run.bytes.start == candidate.authored.end
                        && run.bytes.end > candidate.authored.end
                    {
                        candidate.authored.end = run.bytes.end;
                    }
                }
                if candidate.authored == previous {
                    break;
                }
            }
        }
    }
    let inline_block_child_flow = styles
        .get(block.element)
        .is_some_and(|style| style.display == Display::InlineBlock);
    let candidates: Vec<_> = candidates
        .into_iter()
        .filter(|candidate| {
            candidate.inline_wrapper
                || candidate.floating
                || inline_block_child_flow
                    && matches!(
                        styles[candidate.element].display,
                        Display::Block | Display::RunIn
                    )
                || !nested_raster_floats.is_empty()
                || settings.inline_block_mode != InlineBlockMode::Ignore
        })
        .collect();

    if candidates.is_empty() {
        if nested_table_roots.is_empty() {
            return None;
        }
    }
    let has_generated_edge_text = generated.as_ref().is_some_and(|generated| {
        !generated.prefix.is_empty()
            || !generated.insertions.is_empty()
            || !generated.suffix.is_empty()
    });
    if has_generated_edge_text
        && candidates
            .iter()
            .any(|candidate| !candidate.projected_wrappers.is_empty())
    {
        return None;
    }
    let split = split_nested_generated(source, &candidates, block.text.len(), generated);
    let Some((mut generated, mut nested_generated)) = split else {
        return None;
    };
    if has_precomposed_generated_text {
        for candidate in &candidates {
            let owned = nested_generated.entry(candidate.element).or_default();
            for (run_index, run) in block.generated.iter().enumerate() {
                let Some(host) = run.host else { continue };
                if element_depth(source, candidate.element, host).is_none() {
                    continue;
                }
                let source_at = if candidate.authored.start <= run.bytes.start
                    && run.bytes.end <= candidate.text.start
                {
                    Some(candidate.text.start)
                } else if candidate.text.end <= run.bytes.start
                    && run.bytes.end <= candidate.authored.end
                {
                    Some(candidate.text.end)
                } else {
                    None
                };
                let Some(source_at) = source_at else {
                    continue;
                };
                let text = block.text.get(run.bytes.clone())?.to_owned();
                owned.push(GeneratedInsertion {
                    source_at,
                    text: text.clone(),
                    typography: vec![crate::book_style::pseudo::Run {
                        bytes: 0..text.len(),
                        style: run.style,
                        host: Some(host),
                    }],
                    hosts: vec![host],
                });
                routed_precomposed_generated.push(run_index);
            }
            owned.sort_by_key(|insertion| insertion.source_at);
        }
    }
    if let Some(edges) = generated.as_mut() {
        for insertion in &mut edges.insertions {
            let mut owners = candidates.iter().filter(|candidate| {
                candidate.authored.start <= insertion.source_at
                    && insertion.source_at <= candidate.authored.end
            });
            let Some(candidate) = owners.next() else {
                continue;
            };
            if owners.next().is_some()
                || insertion.hosts.is_empty()
                || insertion
                    .hosts
                    .iter()
                    .all(|&host| element_depth(source, candidate.element, host).is_some())
            {
                continue;
            }
            let Some(precedes_candidate) = generated_precedes_element(
                source,
                styles,
                block.pseudo_edges,
                insertion,
                candidate.element,
            ) else {
                return None;
            };
            insertion.source_at = if precedes_candidate {
                candidate.text.start
            } else {
                candidate.text.end
            };
        }
        edges
            .insertions
            .sort_by_key(|insertion| insertion.source_at);
    }
    let rejects_nested_generated = generated.as_ref().is_some_and(|generated| {
        generated
            .prefix_hosts
            .iter()
            .chain(&generated.suffix_hosts)
            .any(|host| {
                candidates
                    .iter()
                    .any(|candidate| element_depth(source, candidate.element, *host).is_some())
            })
            || generated.insertions.iter().any(|insertion| {
                insertion.hosts.iter().any(|host| {
                    candidates
                        .iter()
                        .any(|candidate| element_depth(source, candidate.element, *host).is_some())
                })
            })
    });
    if rejects_nested_generated {
        return None;
    }
    let rejects_generated_image = generated.as_ref().is_some_and(|generated| {
        inline_images.iter().any(|image| {
            let coincides_with_generated = generated
                .insertions
                .iter()
                .any(|insertion| insertion.source_at == image.source_offset)
                || image.source_offset == 0 && !generated.prefix.is_empty()
                || image.source_offset == block.text.len() && !generated.suffix.is_empty();
            coincides_with_generated
                && !candidates.iter().any(|candidate| {
                    !candidate.inline_wrapper
                        && candidate.authored.start <= image.source_offset
                        && image.source_offset <= candidate.authored.end
                        && element_depth(source, candidate.element, image.element).is_some()
                })
        })
    });
    if rejects_generated_image {
        return None;
    }
    let rejects_block_image = inline_images
        .iter()
        .filter(|image| image.item.kind == InlineBoxKind::Block)
        .any(|image| {
            candidates.iter().any(|candidate| {
                !candidate.inline_wrapper
                    && candidate.text.start < image.source_offset
                    && image.source_offset < candidate.text.end
                    && element_depth(source, candidate.element, image.element).is_none()
            })
        });
    if rejects_block_image {
        return None;
    }
    let rejects_ruby = block.ruby.iter().any(|annotation| {
        candidates.iter().any(|candidate| {
            !candidate.inline_wrapper
                && intersection(&candidate.authored, &annotation.bytes).is_some()
                && !(candidate.text.start <= annotation.bytes.start
                    && annotation.bytes.end <= candidate.text.end)
        })
    });
    if rejects_ruby {
        return None;
    }
    let rejects_first_letter = block.first_letter.as_ref().is_some_and(|letter| {
        if letter.rule.placement.is_some() {
            let nested_float_initial = matches!(
                letter.rule.placement,
                Some(
                    crate::book_style::pseudo::Placement::Float(_)
                        | crate::book_style::pseudo::Placement::Numeric(..)
                )
            );
            return candidates.iter().any(|candidate| {
                !candidate.inline_wrapper
                    && intersection(&candidate.authored, &letter.bytes).is_some()
                    && !(nested_float_initial
                        && candidate.floating
                        && candidate.text.start <= letter.bytes.start
                        && letter.bytes.end <= candidate.text.end)
            });
        }
        candidates.iter().any(|candidate| {
            !candidate.inline_wrapper
                && intersection(&candidate.authored, &letter.bytes).is_some()
                && intersection(&candidate.text, &letter.bytes).is_none()
        })
    });
    if rejects_first_letter {
        return None;
    }
    let rejects_wrapper_image = candidates.iter().any(|candidate| {
        candidate
            .outer_wrappers
            .iter()
            .chain(
                candidate
                    .projected_wrappers
                    .iter()
                    .map(|(wrapper, _)| wrapper),
            )
            .any(|wrapper| {
                inline_images.iter().any(|image| {
                    element_depth(source, *wrapper, image.element).is_some()
                        && element_depth(source, candidate.element, image.element).is_none()
                })
            })
    });
    if rejects_wrapper_image {
        return None;
    }
    let nested = candidates.iter().enumerate().any(|(index, current)| {
        candidates[index + 1..]
            .iter()
            .any(|other| intersection(&current.authored, &other.authored).is_some())
    });
    if nested {
        let nested = nested_wrapper_plan(
            block,
            source,
            styles,
            inline_images,
            width,
            settings,
            &candidates,
            remaining,
            generated,
        );

        let mut plan = nested?;
        plan.attach_source_generated_typography(block.generated)?;
        plan.attach_images(inline_images, remaining)?;
        return Some(plan);
    }

    let mut plan = Plan::new(generated);
    let mut start = 0;
    let boxed_ranges = candidates
        .iter()
        .filter(|candidate| !candidate.inline_wrapper)
        .map(|candidate| candidate.authored.clone())
        .collect::<Vec<_>>();
    let mut owned_images = Vec::new();
    let mut projected_decorations = Vec::new();
    let mut remaining_items = remaining;
    for candidate in &candidates {
        let element = candidate.element;
        let bytes = candidate.text.clone();
        let child_generated = nested_generated
            .get(&element)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let candidate_style = styles.get(element)?;
        let (child_text, mut child_runs, mut child_generated_runs, raw_source_map) = if !candidate
            .inline_wrapper
            && candidate_style.preformatted_spaces
            && block.raw_whitespace.is_some()
        {
            if !child_generated.is_empty()
                || !block.generated.is_empty()
                || block
                    .first_letter
                    .as_ref()
                    .is_some_and(|letter| intersection(&bytes, &letter.bytes).is_some())
                || block
                    .ruby
                    .iter()
                    .any(|annotation| intersection(&bytes, &annotation.bytes).is_some())
                || block.images.iter().any(|image| {
                    bytes.start <= image.offset
                        && image.offset <= bytes.end
                        && element_depth(source, element, image.element).is_some()
                })
                || inline_images.iter().any(|image| {
                    bytes.start <= image.source_offset
                        && image.source_offset <= bytes.end
                        && element_depth(source, element, image.element).is_some()
                })
                || nested_raster_floats.iter().any(|image| {
                    bytes.start <= image.source_offset
                        && image.source_offset <= bytes.end
                        && element_depth(source, element, image.element).is_some()
                })
                || block.pseudo_edges.iter().any(|edge| {
                    element_depth(source, element, edge.host).is_some()
                        && styles
                            .get(edge.host)
                            .is_some_and(|style| style.generated.is_some())
                })
            {
                return None;
            }
            let (source_map, runs) = raw_whitespace::preformatted_inline_child(
                block,
                source,
                element,
                bytes.clone(),
                styles,
            )?;
            (source_map.text.clone(), runs, Vec::new(), Some(source_map))
        } else {
            let child = nested_float_text(block, &bytes, &candidate.authored, child_generated);
            let Some((text, runs, generated_runs)) = child else {
                return None;
            };
            (text, runs, generated_runs, None)
        };
        if !candidate.inline_wrapper && !block.generated.is_empty() {
            child_generated_runs.extend(generated_typography_for_child(
                block.generated,
                &bytes,
                child_generated,
            )?);
            if child_generated_runs.len() > MAX_PARAGRAPH_GENERATED_TYPOGRAPHY {
                return None;
            }
            child_generated_runs.sort_by_key(|run| (run.bytes.start, run.bytes.end));
        }
        let source_range = if candidate.inline_wrapper {
            candidate.authored.clone()
        } else if has_precomposed_generated_text && candidate.authored != bytes {
            // Precomposed pseudo text is present in the joined block string,
            // but belongs inside this float's child layout. Skip those bytes
            // in the host flow while keeping the child's source range mapped.
            candidate.authored.clone()
        } else {
            bytes.clone()
        };
        if plan
            .append(block, start..source_range.start, &boxed_ranges)
            .is_none()
        {
            return None;
        }
        let style = &styles[element];
        let outer_decorations = candidate
            .outer_wrappers
            .iter()
            .enumerate()
            .map(|(index, wrapper)| {
                outer_inline_decoration(
                    &styles[*wrapper],
                    candidate.authored.clone(),
                    &block.text[bytes.clone()],
                    width,
                    settings,
                    plan.text.decorations.len().checked_add(index)?,
                )
            })
            .collect::<Option<Vec<_>>>()?;
        let projected_outer_decorations = candidate
            .projected_wrappers
            .iter()
            .enumerate()
            .map(|(index, (wrapper, source_range))| {
                outer_inline_decoration(
                    &styles[*wrapper],
                    source_range.clone(),
                    &block.text[source_range.clone()],
                    width,
                    settings,
                    plan.text
                        .decorations
                        .len()
                        .checked_add(outer_decorations.len())?
                        .checked_add(index)?,
                )
            })
            .collect::<Option<Vec<_>>>()?;
        remaining_items = remaining_items.checked_sub(
            outer_decorations
                .len()
                .checked_add(projected_outer_decorations.len())?
                .checked_mul(2)?,
        )?;
        let child_width_declared = style
            .image_width
            .and_then(ImageLength::css_length)
            .is_some();
        let height_constraints = [style.min_height, style.image_height, style.image_max_height];
        if style.float_side.is_some() != candidate.floating
            || (candidate.inline_wrapper
                && (style.min_width.is_some()
                    || style.image_min_width.is_some()
                    || style.image_max_width.is_some()
                    || style.min_height.is_some()
                    || style
                        .image_height
                        .is_some_and(|height| !matches!(height, ImageLength::Auto))
                    || style.image_max_height.is_some()))
            || height_constraints
                .into_iter()
                .flatten()
                .any(|height| matches!(height, ImageLength::FitContent))
            || height_constraints
                .into_iter()
                .flatten()
                .filter_map(ImageLength::css_length)
                .any(|length| matches!(length, crate::book_style::CssLength::Fraction(_)))
            || matches!(style.image_width, Some(ImageLength::FitContent))
        {
            return None;
        }
        let edge = |length: crate::book_style::CssLength| {
            length.box_pixels_with_settings(width, &settings)
        };
        let border = style
            .borders
            .as_ref()
            .map_or([Stroke::default(); 4], |edges| {
                std::array::from_fn(|index| {
                    let mut stroke = Stroke::read_with_settings(edges[index], &settings);
                    if !style.flow.painted {
                        stroke.gray = None;
                    }
                    stroke
                })
            });
        let padding = [
            style.vertical_padding[0],
            style.padding[1],
            style.vertical_padding[1],
            style.padding[0],
        ]
        .map(edge);
        let horizontal = style.horizontal_margin.map(|margin| match margin {
            BoxMargin::Length(length) => edge(length),
            BoxMargin::Auto => 0.0,
        });
        let vertical = style.vertical_margin.map(edge);
        let margin = [vertical[0], horizontal[1], vertical[1], horizontal[0]];
        if margin.iter().any(|value| !value.is_finite()) {
            return None;
        }
        let horizontal = padding[1] + padding[3] + border[1].width as f32 + border[3].width as f32;
        let vertical = padding[0] + padding[2] + border[0].width as f32 + border[2].width as f32;
        let outer_inline_edges: f32 = outer_decorations
            .iter()
            .map(|decoration| decoration.start_width + decoration.end_width)
            .sum();
        let available = width as f32 - horizontal - margin[1] - margin[3] - outer_inline_edges;
        if available < 1.0 {
            return None;
        }
        let allow_nested_float_overflow = candidate.floating
            && crate::float_layout::has_text_float_ancestor(source, styles, block.element)
            && style
                .image_width
                .and_then(ImageLength::css_length)
                .is_some();
        if candidate.inline_wrapper {
            if remaining_items < 2 {
                return None;
            }
            let wrapper_rtl = crate::publisher_padding::paragraph_is_rtl(
                style.direction,
                &block.text[bytes.clone()],
            );
            let left = margin[3] + padding[3] + border[3].width as f32;
            let right = margin[1] + padding[1] + border[1].width as f32;
            let (start_edge, end_edge) = if wrapper_rtl {
                (right, left)
            } else {
                (left, right)
            };
            let vertical_start = margin[0] + padding[0] + border[0].width as f32;
            let vertical_end = margin[2] + padding[2] + border[2].width as f32;
            let extent_limit = width as f32;
            let vertical_limit = settings.text_height() as f32;
            if ![left, right, vertical_start, vertical_end]
                .into_iter()
                .all(f32::is_finite)
                || left.abs() > extent_limit
                || right.abs() > extent_limit
                || vertical_start.abs() > vertical_limit
                || vertical_end.abs() > vertical_limit
            {
                return None;
            }
            let layout_start = plan.text.text.len();
            if layout_start.checked_add(source_range.len()).is_none() {
                return None;
            }
            let (start_spacer, end_spacer) =
                inline_wrapper_spacer_ids(plan.text.decorations.len())?;
            plan.items.push(InlineBox {
                id: start_spacer,
                index: layout_start,
                kind: InlineBoxKind::InFlowStart,
                width: start_edge,
                height: 0.0,
                baseline: Some(0.0),
                vertical_align: parley::VerticalAlign::BASELINE,
            });
            plan.append(block, source_range.clone(), &[])?;
            let layout_end = plan.text.text.len();
            plan.items.push(InlineBox {
                id: end_spacer,
                index: layout_end,
                kind: InlineBoxKind::InFlowEnd,
                width: end_edge,
                height: 0.0,
                baseline: Some(0.0),
                vertical_align: parley::VerticalAlign::BASELINE,
            });
            remaining_items -= 2;
            plan.text.decorations.push(InlineDecoration {
                source: source_range.clone(),
                layout: None,
                full_width: false,
                outer_box: false,
                rtl: wrapper_rtl,
                border,
                padding,
                margin,
                gray: style.background.filter(|_| style.flow.painted),
                image_offsets: inline_images
                    .iter()
                    .filter(|image| element_depth(source, element, image.element).is_some())
                    .map(|image| image.source_offset)
                    .collect(),
                child_boxes: Vec::new(),
                start_spacer,
                end_spacer,
            });
            start = source_range.end;
            continue;
        }

        let mut child_image_items = Vec::new();
        let mut child_gap_items = Vec::new();
        let mut child_image_refs = Vec::new();
        let mut child_image_elements = HashMap::new();
        for image in inline_images.iter().filter(|image| {
            candidate.authored.start <= image.source_offset
                && image.source_offset <= candidate.authored.end
                && element_depth(source, candidate.element, image.element).is_some()
        }) {
            if image.source_offset < bytes.start || image.source_offset > bytes.end {
                return None;
            }
            if image.item.width > available {
                return None;
            }
            let id = INLINE_IMAGE_ID_BASE.checked_sub(image.illustration as u64)?;
            let mut item = image.item.clone();
            let image_affinity = if generated_plan.is_some() {
                Affinity::Before
            } else {
                nested_generated_affinity(
                    source,
                    block.pseudo_edges,
                    child_generated,
                    image.source_offset,
                    image.element,
                )?
            };
            item.id = id;
            item.index = if let Some(generated) = generated_plan {
                let image_offset =
                    generated.artwork_offset(source, image.element, image.source_offset);
                let child_start = generated.artwork_offset(source, candidate.element, bytes.start);
                image_offset.checked_sub(child_start)?
            } else {
                nested_float_text_offset(
                    image.source_offset,
                    &bytes,
                    child_generated,
                    image_affinity,
                )?
            };
            child_image_items.push(item);
            child_image_elements.insert(id, image.element);
            child_image_refs.push(InlineImageRef {
                id,
                source_offset: image.source_offset - bytes.start,
                illustration: image.illustration,
            });
            owned_images.push(image.illustration);
        }
        let child_raster_floats_result = nested_raster_floats
            .iter()
            .copied()
            .filter(|image| {
                candidate.authored.start <= image.source_offset
                    && image.source_offset <= candidate.authored.end
                    && element_depth(source, candidate.element, image.element).is_some()
            })
            .map(|mut image| {
                let affinity = nested_generated_affinity(
                    source,
                    block.pseudo_edges,
                    child_generated,
                    image.source_offset,
                    image.element,
                )?;
                image.source_offset = nested_float_text_offset(
                    image.source_offset,
                    &bytes,
                    child_generated,
                    affinity,
                )?;
                Some(image)
            })
            .collect::<Option<Vec<_>>>();
        let Some(child_raster_floats) = child_raster_floats_result else {
            return None;
        };
        if child_raster_floats.iter().any(|image| {
            image
                .spec
                .source_block
                .and_then(|index| source.blocks.get(index))
                .is_none_or(|source_block| source_block.key != block.key)
        }) {
            return None;
        }
        let child_break_count = block_breaks
            .iter()
            .filter(|&&separator| bytes.start <= separator && separator < bytes.end)
            .count();
        for (gap_index, &separator) in block_breaks.iter().enumerate() {
            if !(bytes.start <= separator && separator < bytes.end) {
                continue;
            }
            let id = float_block_gap_id(gap_index)?;
            let source_item = source_inline_items.iter().find(|item| item.id == id)?;
            let mut item = (*source_item).clone();
            let (previous, next) = *block_break_slots.get(gap_index)?;
            let affinity = nested_generated_gap_affinity(
                source,
                block.pseudo_edges,
                child_generated,
                separator,
                previous,
                next,
            )?;
            item.index = nested_float_text_offset(separator, &bytes, child_generated, affinity)?;
            child_gap_items.push(item);
        }
        let mut child_recursive_gap_items = child_gap_items.clone();
        let mut child_block_breaks = Vec::with_capacity(child_gap_items.len());
        let mut child_block_break_slots = Vec::with_capacity(child_gap_items.len());
        for (local_index, gap) in child_recursive_gap_items.iter_mut().enumerate() {
            let source_index = float_block_gap_index(gap.id)?;
            child_block_break_slots.push(*block_break_slots.get(source_index)?);
            gap.id = float_block_gap_id(local_index)?;
            child_block_breaks.push(gap.index);
        }
        if child_block_breaks.windows(2).any(|pair| pair[0] > pair[1]) {
            return None;
        }
        for (gap_index, &separator) in block_breaks
            .iter()
            .enumerate()
            .filter(|(_, separator)| bytes.start <= **separator && **separator < bytes.end)
        {
            let (previous, next) = *block_break_slots.get(gap_index)?;
            let affinity = nested_generated_gap_affinity(
                source,
                block.pseudo_edges,
                child_generated,
                separator,
                previous,
                next,
            )?;
            let local = nested_float_text_offset(separator, &bytes, child_generated, affinity)?;
            if let Some(run) = child_runs
                .iter_mut()
                .find(|run| run.bytes.start <= local && local < run.bytes.end)
            {
                // Joined paragraph separators have no authored child owner;
                // shape their zero-ink break with the nested float's style.
                run.element = element;
            } else {
                // A separator can sit in collapsed leading whitespace before
                // the first authored text run in an inline-block child. Keep
                // that byte in the child's flow so an image-only preceding
                // block can still anchor its nested raster float.
                let character = child_text.get(local..)?.chars().next()?;
                if !character.is_whitespace() {
                    return None;
                }
                child_runs.push(StyledText {
                    bytes: local..local.checked_add(character.len_utf8())?,
                    element,
                    language: block.language,
                    hyphenation_language: source
                        .elements
                        .get(element)
                        .and_then(|owner| owner.resolved_hyphenation_language),
                    preserve_whitespace: true,
                });
                child_runs.sort_unstable_by_key(|run| run.bytes.start);
            }
        }
        let child_ruby = block
            .ruby
            .iter()
            .filter_map(|mut annotation| {
                (bytes.start <= annotation.bytes.start && annotation.bytes.end <= bytes.end)
                    .then_some(annotation)
            })
            .map(|mut annotation| {
                annotation.bytes = nested_float_text_offset(
                    annotation.bytes.start,
                    &bytes,
                    child_generated,
                    Affinity::After,
                )?
                    ..nested_float_text_offset(
                        annotation.bytes.end,
                        &bytes,
                        child_generated,
                        Affinity::Before,
                    )?;
                Some(annotation)
            })
            .collect::<Option<Vec<_>>>()?;
        let child_first_letter = if let Some(letter) = &block.first_letter {
            if let Some(range) = intersection(&bytes, &letter.bytes) {
                if child_generated.iter().any(|insertion| {
                    range.start <= insertion.source_at && insertion.source_at <= range.end
                }) {
                    return None;
                }
                Some(crate::book_style::pseudo::LetterRun {
                    bytes: nested_float_text_offset(
                        range.start,
                        &bytes,
                        child_generated,
                        Affinity::After,
                    )?
                        ..nested_float_text_offset(
                            range.end,
                            &bytes,
                            child_generated,
                            Affinity::Before,
                        )?,
                    ..letter.clone()
                })
            } else {
                None
            }
        } else {
            None
        };
        let mut child = block
            .text_fragment(element, &child_text, child_runs.clone())
            .with_joined_ruby(child_ruby.clone());
        child.generated = &child_generated_runs;
        child.first_letter = child_first_letter.clone();
        let nested_float_candidates =
            text_float_candidates(&child, source, styles, &child_block_breaks);
        let Some(nested_float_candidates) = nested_float_candidates else {
            return None;
        };
        let nested_grid_indices = nested_flow_boxes
            .iter()
            .enumerate()
            .filter_map(|(index, flow_box)| {
                let flow_box = flow_box.as_ref()?;
                (candidate.floating
                    && candidate.authored.start <= flow_box.source_offset
                    && flow_box.source_offset < candidate.authored.end
                    && element_depth(source, candidate.element, flow_box.element).is_some())
                .then_some(index)
            })
            .collect::<Vec<_>>();

        let inner_candidates = if nested_float_candidates.is_empty() {
            if nested_grid_indices.is_empty() {
                let Some(candidates) = boxes(&child, source, styles, MAX_PARAGRAPH_BOXES) else {
                    return None;
                };
                candidates
            } else {
                // The atomic nested table is carried in `nested_flow_boxes`
                // and composed by the child grid plan below. `boxes()` sees
                // its placeholder in text but cannot build a table candidate.
                Vec::new()
            }
        } else if settings.inline_block_mode == InlineBlockMode::Ignore {
            nested_float_candidates
        } else {
            let merged = merge_sibling_float_and_atomic_candidates(
                &child,
                source,
                styles,
                nested_float_candidates,
                &child_block_breaks,
                MAX_PARAGRAPH_BOXES,
            );
            merged?
        };
        let raster_owner_counts: Vec<_> = child_raster_floats
            .iter()
            .map(|image| {
                inner_candidates
                    .iter()
                    .filter(|candidate| {
                        element_depth(source, candidate.element, image.element).is_some()
                    })
                    .count()
            })
            .collect();
        let nested_float_flow_child = !inner_candidates.is_empty()
            && inner_candidates.iter().any(|candidate| candidate.floating)
            && inner_candidates.iter().all(|candidate| {
                !candidate.inline_wrapper
                    && candidate.projected_wrappers.is_empty()
                    && (candidate.floating
                        || styles[candidate.element].display == Display::InlineBlock)
            })
            && child_image_items
                .iter()
                .all(|image| matches!(image.kind, InlineBoxKind::InFlow | InlineBoxKind::Block))
            && child_gap_items.len() == child_break_count
            && raster_owner_counts.iter().all(|&owners| owners <= 1)
            && child_first_letter
                .as_ref()
                .is_none_or(|letter| letter.rule.placement.is_none());

        if inner_candidates.iter().any(|candidate| {
            candidate.inline_wrapper
                && !child_inline_wrapper_is_supported(
                    &styles[candidate.element],
                    child_width_declared,
                )
        }) {
            return None;
        }
        let (nested_candidate_raster_floats, current_raster_floats) = if nested_float_flow_child {
            let mut nested = Vec::new();
            let mut current = Vec::new();
            for (image, &owners) in child_raster_floats
                .iter()
                .copied()
                .zip(&raster_owner_counts)
            {
                if owners == 0 {
                    current.push(image);
                } else {
                    nested.push(image);
                }
            }
            (nested, current)
        } else {
            (Vec::new(), child_raster_floats.clone())
        };
        remaining_items = remaining_items.checked_sub(current_raster_floats.len())?;
        plan.nested_items = plan.nested_items.checked_add(current_raster_floats.len())?;
        let same_byte_image_gap = child_image_items
            .iter()
            .any(|image| child_gap_items.iter().any(|gap| gap.index == image.index));
        let mut child_flow_items = child_image_items.clone();
        child_flow_items.extend(child_gap_items.iter().cloned());
        let mut child_flow_order = HashMap::new();
        if same_byte_image_gap {
            for gap in &child_gap_items {
                if !child_image_items
                    .iter()
                    .any(|image| image.index == gap.index)
                {
                    continue;
                }
                let gap_index = float_block_gap_index(gap.id)?;
                let (previous, next) = *block_break_slots.get(gap_index)?;
                if previous >= next {
                    return None;
                }
                child_flow_order.insert(
                    gap.id,
                    nested_flow_order_key(previous, None, true, source.elements.len())?,
                );
            }
            for image in &child_image_items {
                if !child_gap_items.iter().any(|gap| gap.index == image.index) {
                    continue;
                }
                let image_element = *child_image_elements.get(&image.id)?;
                let mut image_block = None;
                for gap in child_gap_items
                    .iter()
                    .filter(|gap| gap.index == image.index)
                {
                    let gap_index = float_block_gap_index(gap.id)?;
                    let (previous, next) = *block_break_slots.get(gap_index)?;
                    let owner = nested_flow_block_at_gap(source, image_element, previous, next)?;
                    if image_block.is_some_and(|current| current != owner) {
                        return None;
                    }
                    image_block = Some(owner);
                }
                child_flow_order.insert(
                    image.id,
                    nested_flow_order_key(
                        image_block?,
                        Some(image_element),
                        false,
                        source.elements.len(),
                    )?,
                );
            }
            child_flow_items.sort_by(|left, right| {
                left.index.cmp(&right.index).then_with(|| {
                    child_flow_order
                        .get(&left.id)
                        .cmp(&child_flow_order.get(&right.id))
                })
            });
        } else {
            child_flow_items.sort_by_key(|item| item.index);
        }
        let child_inline_images = if inner_candidates.is_empty() {
            if nested_grid_indices.is_empty() {
                remaining_items = remaining_items.checked_sub(child_flow_items.len())?;
                plan.nested_items = plan.nested_items.checked_add(child_gap_items.len())?;
            }
            None
        } else {
            let images: Vec<_> = inline_images
                .iter()
                .filter(|image| {
                    candidate.authored.start <= image.source_offset
                        && image.source_offset <= candidate.authored.end
                        && element_depth(source, candidate.element, image.element).is_some()
                })
                .map(|image| {
                    let affinity = nested_generated_affinity(
                        source,
                        block.pseudo_edges,
                        child_generated,
                        image.source_offset,
                        image.element,
                    )?;
                    let source_offset = nested_float_text_offset(
                        image.source_offset,
                        &bytes,
                        child_generated,
                        affinity,
                    )?;
                    let mut item = image.item.clone();
                    item.index = source_offset;
                    Some(InlineImageBox {
                        source_offset,
                        element: image.element,
                        illustration: image.illustration,
                        item,
                    })
                })
                .collect::<Option<Vec<_>>>()?;
            if images.len() != child_image_items.len()
                || images.len().checked_add(child_gap_items.len())? != child_flow_items.len()
            {
                return None;
            }
            Some(images)
        };

        let nested_grid_plan = if nested_grid_indices.is_empty() {
            None
        } else {
            // Keep this composition bounded to a text float whose atomic child
            // flow events are nested table anchors, in-flow images, and
            // source-ordered paragraph gaps. Generated child text maps around
            // those anchors; ambiguous ties, nested boxed descendants, and
            // unsupported ownership retain fallback.
            if !inner_candidates.is_empty() {
                return None;
            }
            let mut nested = Plan::new(None);
            nested.text.text = child_text.clone();
            nested.runs = child_runs.clone();
            let source_segments =
                nested_float_source_segments(&bytes, child_generated, child_text.len());
            nested.text.segments = source_segments?;
            nested.typography = child_generated_runs
                .iter()
                .map(|run| crate::book_style::pseudo::Run {
                    bytes: run.bytes.clone(),
                    style: run.style,
                    host: run.host,
                })
                .collect();
            nested
                .text
                .inline_images
                .extend(child_image_refs.iter().cloned());
            nested.items.extend(child_image_items.iter().cloned());
            nested.items.extend(child_gap_items.iter().cloned());
            let mut nested_event_order = child_flow_order.clone();
            for index in &nested_grid_indices {
                let mut flow_box = nested_flow_boxes.get_mut(*index)?.take()?;
                let table_affinity = nested_generated_affinity(
                    source,
                    block.pseudo_edges,
                    child_generated,
                    flow_box.source_offset,
                    flow_box.element,
                )?;
                let local_offset = nested_float_text_offset(
                    flow_box.source_offset,
                    &bytes,
                    child_generated,
                    table_affinity,
                )?;
                if local_offset > child_text.len()
                    || !child_text.is_char_boundary(local_offset)
                    || child_text
                        .get(local_offset..)?
                        .get(..NESTED_TABLE_ANCHOR.len())
                        != Some(NESTED_TABLE_ANCHOR)
                {
                    return None;
                }
                let mut table_order = None;
                for gap in child_gap_items
                    .iter()
                    .filter(|gap| gap.index == local_offset)
                {
                    let gap_index = float_block_gap_index(gap.id)?;
                    let (previous, next) = *block_break_slots.get(gap_index)?;
                    let table_block =
                        nested_flow_block_at_gap(source, flow_box.element, previous, next)?;
                    let gap_order =
                        nested_flow_order_key(previous, None, true, source.elements.len())?;
                    let table_event_order = nested_flow_order_key(
                        table_block,
                        Some(flow_box.element),
                        false,
                        source.elements.len(),
                    )?;
                    if nested_event_order
                        .insert(gap.id, gap_order)
                        .is_some_and(|existing| existing != gap_order)
                        || table_order
                            .replace(table_event_order)
                            .is_some_and(|existing| existing != table_event_order)
                    {
                        return None;
                    }
                }
                let tied_gap = child_gap_items.iter().find(|gap| gap.index == local_offset);
                let mut tied_images = child_image_items
                    .iter()
                    .filter(|image| image.index == local_offset)
                    .peekable();
                if tied_images.peek().is_some() && table_order.is_none() {
                    table_order = Some(flow_box.element);
                }
                for image in tied_images {
                    let image_element = *child_image_elements.get(&image.id)?;
                    if element_depth(source, flow_box.element, image_element).is_some()
                        || element_depth(source, image_element, flow_box.element).is_some()
                    {
                        return None;
                    }
                    let image_order = if let Some(gap) = tied_gap {
                        let gap_index = float_block_gap_index(gap.id)?;
                        let (previous, next) = *block_break_slots.get(gap_index)?;
                        let image_block =
                            nested_flow_block_at_gap(source, image_element, previous, next)?;
                        nested_flow_order_key(
                            image_block,
                            Some(image_element),
                            false,
                            source.elements.len(),
                        )?
                    } else {
                        image_element
                    };
                    if nested_event_order
                        .insert(image.id, image_order)
                        .is_some_and(|existing| existing != image_order)
                    {
                        return None;
                    }
                }
                let item_index = nested.text.boxes.len();
                let mut item = flow_box.item;
                item.id = u64::try_from(item_index).ok()?;
                item.index = local_offset;
                flow_box.text_box.source =
                    local_offset..local_offset.checked_add(NESTED_TABLE_ANCHOR.len())?;
                if let Some(table_order) = table_order
                    && nested_event_order
                        .insert(item.id, table_order)
                        .is_some_and(|existing| existing != table_order)
                {
                    return None;
                }
                nested.items.push(item);
                nested.text.boxes.push(flow_box.text_box);
                nested.nested_flow_placements.push((
                    flow_box.child_index,
                    0,
                    u64::try_from(item_index).ok()?,
                ));
            }
            nested.items.sort_by(|left, right| {
                left.index.cmp(&right.index).then_with(|| {
                    nested_event_order
                        .get(&left.id)
                        .cmp(&nested_event_order.get(&right.id))
                })
            });
            for items in nested.items.windows(2) {
                if items[0].index == items[1].index {
                    match (
                        nested_event_order.get(&items[0].id),
                        nested_event_order.get(&items[1].id),
                    ) {
                        (Some(left), Some(right)) if left != right => {}
                        _ => return None,
                    }
                }
            }
            Some(nested)
        };
        let mut inner_plan_counted = false;
        let intrinsic_nested_plan =
            if nested_grid_plan.is_none() && nested_float_flow_child && !child_width_declared {
                child_inline_images.as_ref().and_then(|images| {
                    self::plan(
                        context,
                        fonts,
                        &child,
                        source,
                        styles,
                        available.ceil() as u32,
                        settings,
                        rules,
                        remaining_items,
                        &child_recursive_gap_items,
                        &child_block_breaks,
                        &child_block_break_slots,
                        images,
                        &nested_candidate_raster_floats,
                        None,
                        &mut [],
                        false,
                    )
                    .filter(|inner| !inner.float_anchors.is_empty())
                })
            } else {
                None
            };

        let mut inner_plan = if let Some(nested_grid) = nested_grid_plan {
            Some(nested_grid)
        } else if let Some(intrinsic) = intrinsic_nested_plan {
            Some(intrinsic)
        } else if !child_width_declared && !nested_float_flow_child {
            if let Some(images) = &child_inline_images {
                if inner_candidates
                    .iter()
                    .any(|candidate| !candidate.inline_wrapper)
                {
                    // Atomic descendants need the recursive paragraph planner
                    // below so their own block edges remain source-mapped.
                    None
                } else {
                    let mut inner = nested_wrapper_plan(
                        &child,
                        source,
                        styles,
                        images,
                        available.ceil() as u32,
                        settings,
                        &inner_candidates,
                        remaining_items,
                        None,
                    )?;
                    inner.attach_generated_typography(&child_generated_runs)?;
                    inner.attach_images(images, remaining_items)?;
                    inner.attach_flow_items(&child_gap_items, remaining_items)?;
                    inner.order_nested_flow_items(&child_flow_items, &child_flow_order)?;
                    remaining_items = remaining_items.checked_sub(inner.items.len())?;
                    plan.nested_items = plan
                        .nested_items
                        .checked_add(inner.items.len().checked_sub(images.len())?)?;
                    inner_plan_counted = true;
                    Some(inner)
                }
            } else {
                None
            }
        } else {
            None
        };
        let natural_items = inner_plan
            .as_ref()
            .map_or(child_flow_items.as_slice(), |inner| inner.items.as_slice());
        let natural_text_width = make_paragraph(
            context,
            fonts,
            &child,
            None,
            settings,
            styles,
            &[],
            natural_items,
            false,
            LineIndent::default(),
            &Opportunities::default(),
            None,
        )
        .calculate_content_widths()
        .max
        .ceil();
        let natural_ruby_width = child
            .ruby
            .iter()
            .filter(|annotation| annotation.bytes.len() <= super::MAX_RUBY_BASE_BYTES)
            .map(|annotation| {
                super::make_annotation(
                    context,
                    fonts,
                    &annotation.annotation,
                    annotation.language,
                    &styles[annotation.element],
                    settings,
                )
                .width()
            })
            .fold(0.0_f32, f32::max);
        let nested_float_width = inner_plan.as_ref().map_or(0.0, |inner| {
            inner
                .float_anchors
                .iter()
                .map(|anchor| anchor.spec.width as f32)
                .fold(0.0_f32, f32::max)
        });
        let nested_raster_width = current_raster_floats
            .iter()
            .map(|image| image.spec.width as f32)
            .fold(0.0_f32, f32::max);
        let natural_width = natural_text_width
            .max(natural_ruby_width)
            .max(nested_float_width)
            .max(nested_raster_width)
            .ceil();
        let declared = style
            .image_width
            .and_then(ImageLength::css_length)
            .map(edge);
        let edges_in_dimensions = style.box_sizing == BoxSizing::BorderBox
            || !candidate.floating && settings.inline_block_mode == InlineBlockMode::Flat;
        let content_width = |width: f32| width - if edges_in_dimensions { horizontal } else { 0.0 };
        let requested_content = if let Some(declared) = declared {
            content_width(declared)
        } else {
            natural_width.min(available)
        };
        let minimum_content = style
            .min_width
            .map(edge)
            .into_iter()
            .chain(style.image_min_width.map(edge))
            .map(content_width)
            .fold(0.0_f32, f32::max);
        let authored_maximum_content = style
            .image_max_width
            .and_then(ImageLength::css_length)
            .map(edge)
            .map(content_width);
        let maximum_content = if allow_nested_float_overflow {
            authored_maximum_content.unwrap_or(f32::INFINITY)
        } else {
            authored_maximum_content.unwrap_or(available).min(available)
        };
        // CSS resolves a min-width larger than max-width in favor of the
        // minimum. Oversized boxes retain the existing text-flow fallback.
        let content = requested_content.min(maximum_content).max(minimum_content);
        if !content.is_finite()
            || content < 1.0
            || content > available && !allow_nested_float_overflow
        {
            return None;
        }
        let child_width = content.ceil().max(1.0) as u32;
        let child_indent =
            LineIndent::resolve_with_settings(style, child_width, child_width, settings, 0);
        let child_indent_ranges = if child.generated.is_empty() {
            paragraph_indent_ranges(
                &child,
                element,
                source,
                styles,
                child_width,
                child_width,
                settings,
                style,
                child_indent,
                false,
            )?
        } else {
            paragraph_indent_ranges_with_mapped_generated_text(
                &child,
                element,
                source,
                styles,
                child_width,
                child_width,
                settings,
                style,
                child_indent,
                false,
            )?
        };
        if inner_plan.as_ref().is_some_and(|inner| {
            inner.nested_flow_placements.iter().any(|(_, _, id)| {
                inner
                    .items
                    .iter()
                    .find(|item| item.id == *id)
                    .is_none_or(|item| item.width > content)
            })
        }) {
            return None;
        }
        if nested_float_flow_child
            && !child_width_declared
            && inner_plan.as_ref().is_some_and(|inner| {
                inner.float_anchors.iter().any(|anchor| {
                    anchor.spec.width > content.ceil() as u32
                        && styles[anchor.element]
                            .image_width
                            .and_then(ImageLength::css_length)
                            .is_none()
                })
            })
        {
            // Rebuild auto-sized descendants at the constrained owner width.
            // Explicitly sized descendants keep their authored width and may
            // overflow an owner capped by max-width; the local float contour
            // clips their exclusion to the owner's available content width.
            inner_plan = None;
        }
        if child_image_items
            .iter()
            .any(|image| !image.width.is_finite() || image.width > content)
        {
            return None;
        }
        let outer_width = content + horizontal + margin[1] + margin[3];
        let decorated_width = outer_width + outer_inline_edges;
        if !decorated_width.is_finite()
            || decorated_width <= 0.0
            || decorated_width > width as f32 && !allow_nested_float_overflow
        {
            return None;
        }
        let child_initial = if child.first_letter.as_ref().is_some_and(|letter| {
            matches!(
                letter.rule.placement,
                Some(
                    crate::book_style::pseudo::Placement::Float(_)
                        | crate::book_style::pseudo::Placement::Numeric(..)
                )
            )
        }) {
            let initial_end = child.first_letter.as_ref()?.bytes.end;
            if child_raster_floats.iter().any(|image| {
                image.source_offset < initial_end
                    || image.source_offset > child.text.len()
                    || !child.text.is_char_boundary(image.source_offset)
            }) || child_flow_items.iter().any(|image| {
                image.kind != InlineBoxKind::InFlow
                    || is_float_block_gap(image.id)
                    || image.index < initial_end
            }) || child_generated_runs
                .iter()
                .any(|run| run.bytes.start < initial_end)
                || !inner_candidates.is_empty()
                || inner_plan.is_some()
                || child_break_count != 0
            {
                return None;
            }
            Some(initial::Plan::new(
                context,
                fonts,
                &child,
                styles,
                settings,
                content.ceil() as u32,
            )?)
        } else {
            None
        };
        if inner_plan.is_none()
            && let Some(images) = &child_inline_images
        {
            let has_nested_atomic_boxes = inner_candidates
                .iter()
                .any(|candidate| !candidate.inline_wrapper);
            let mut inner = if nested_float_flow_child {
                let inner_plan = self::plan(
                    context,
                    fonts,
                    &child,
                    source,
                    styles,
                    content.ceil() as u32,
                    settings,
                    rules,
                    remaining_items,
                    &child_recursive_gap_items,
                    &child_block_breaks,
                    &child_block_break_slots,
                    images,
                    &nested_candidate_raster_floats,
                    None,
                    &mut [],
                    false,
                );
                let inner = inner_plan?;
                if inner.float_anchors.is_empty() {
                    return None;
                }
                inner
            } else if has_nested_atomic_boxes {
                self::plan(
                    context,
                    fonts,
                    &child,
                    source,
                    styles,
                    content.ceil() as u32,
                    settings,
                    rules,
                    remaining_items,
                    &child_recursive_gap_items,
                    &child_block_breaks,
                    &child_block_break_slots,
                    images,
                    &nested_candidate_raster_floats,
                    None,
                    &mut [],
                    false,
                )?
            } else {
                let mut inner = nested_wrapper_plan(
                    &child,
                    source,
                    styles,
                    images,
                    content.ceil() as u32,
                    settings,
                    &inner_candidates,
                    remaining_items,
                    None,
                )?;
                inner.attach_generated_typography(&child_generated_runs)?;
                inner.attach_images(images, remaining_items)?;
                inner.attach_flow_items(&child_gap_items, remaining_items)?;
                inner.order_nested_flow_items(&child_flow_items, &child_flow_order)?;
                inner
            };
            let nested_item_count = inner.items.len().checked_add(inner.nested_items)?;
            remaining_items = remaining_items.checked_sub(nested_item_count)?;
            plan.nested_items = plan
                .nested_items
                .checked_add(inner.items.len().checked_sub(images.len())?)?
                .checked_add(inner.nested_items)?;
            inner_plan = Some(inner);
            inner_plan_counted = true;
        }
        if !inner_plan_counted {
            if let Some(inner) = &inner_plan {
                let nested_item_count = inner.items.len().checked_add(inner.nested_items)?;
                remaining_items = remaining_items.checked_sub(nested_item_count)?;
                let accounted_images = child_inline_images.as_ref().map_or_else(
                    || {
                        if nested_grid_indices.is_empty() {
                            0
                        } else {
                            child_image_items.len()
                        }
                    },
                    |images| images.len(),
                );
                plan.nested_items = plan
                    .nested_items
                    .checked_add(inner.items.len().checked_sub(accounted_images)?)?
                    .checked_add(inner.nested_items)?;
            }
        }
        let nested_flow_item_ids = inner_plan
            .as_ref()
            .map(|inner| inner.nested_flow_placements.clone())
            .unwrap_or_default();
        let (layout, ruby, mut inner_inline_text, nested_raster_placements, height) =
            if let Some(mut initial) = child_initial {
                let mut body = child.text_fragment(
                    element,
                    &initial.text.text,
                    std::mem::take(&mut initial.runs),
                );
                let body_generated_runs = child_generated_runs
                    .iter()
                    .map(|run| {
                        Some(crate::book_style::pseudo::Run {
                            bytes: initial
                                .text
                                .layout_offset(run.bytes.start, Affinity::Before)?
                                ..initial.text.layout_offset(run.bytes.end, Affinity::After)?,
                            style: run.style,
                            host: run.host,
                        })
                    })
                    .collect::<Option<Vec<_>>>()?;
                body.generated = &body_generated_runs;
                let mut body_images = child_flow_items.clone();
                for image in &mut body_images {
                    image.index = initial.text.layout_offset(image.index, Affinity::Before)?;
                }
                if !child.ruby.is_empty() {
                    let Some(annotations) = projected_ruby(&child, &initial.text) else {
                        return None;
                    };
                    body = body.with_joined_ruby(annotations);
                }
                let mut body_floats = child_raster_floats.clone();
                for image in &mut body_floats {
                    image.source_offset = initial
                        .text
                        .layout_offset(image.source_offset, Affinity::Before)?;
                }
                let body_width = content.ceil() as u32;
                let (layout, ruby, nested_raster_placements, height) = if body_floats.is_empty() {
                    let (layout, ruby) = layout_with_images(
                        context,
                        fonts,
                        &body,
                        body_width,
                        settings,
                        styles,
                        &body_images,
                        LineIndent::default(),
                        rules,
                        Some(initial.contour),
                    );
                    let height = layout.height();
                    (layout, ruby, Vec::new(), height)
                } else {
                    layout_with_nested_raster_floats(
                        context,
                        fonts,
                        &body,
                        source,
                        styles,
                        body_width,
                        settings,
                        LineIndent::default(),
                        rules,
                        &body_images,
                        &body_floats,
                        &[],
                        Some(initial.contour),
                    )?
                };
                let height = height.max(initial.text.initial_bounds()?.end);
                (
                    layout,
                    ruby,
                    Some(Box::new(initial.text)),
                    nested_raster_placements,
                    height,
                )
            } else if let Some(mut inner) = inner_plan.take() {
                let (layout, ruby, nested_raster_placements, height) =
                    if !inner.float_anchors.is_empty() {
                        let composed = layout_with_nested_text_floats(
                            context,
                            fonts,
                            &child,
                            source,
                            content.ceil() as u32,
                            settings,
                            styles,
                            rules,
                            &mut inner,
                            &current_raster_floats,
                            child_indent,
                            &child_indent_ranges,
                            &[],
                        );

                        composed?
                    } else if current_raster_floats.is_empty() {
                        let mut decorated_child = block.text_fragment(
                            element,
                            &inner.text.text,
                            std::mem::take(&mut inner.runs),
                        );
                        decorated_child.generated = &inner.typography;
                        decorated_child.first_letter = child_first_letter;
                        decorated_child = decorated_child.with_joined_ruby(child_ruby);
                        let (layout, ruby) = layout_with_images(
                            context,
                            fonts,
                            &decorated_child,
                            content as u32,
                            settings,
                            styles,
                            &inner.items,
                            LineIndent::default(),
                            rules,
                            None,
                        );
                        for (index, line) in layout.lines().enumerate() {
                            // The nested table box is source-mapped inside the
                            // float child. Position its cell boxes from the
                            // shaped inline item before hit-testing or painting
                            // descends through that source map.
                            let _ = inner.text.source_spans_for_line(&line, index == 0);
                        }
                        let height = layout.height();
                        (layout, ruby, Vec::new(), height)
                    } else {
                        let mut decorated_child = block.text_fragment(
                            element,
                            &inner.text.text,
                            std::mem::take(&mut inner.runs),
                        );
                        decorated_child.generated = &inner.typography;
                        decorated_child.first_letter = child_first_letter;
                        decorated_child = decorated_child.with_joined_ruby(child_ruby);
                        layout_with_nested_raster_floats(
                            context,
                            fonts,
                            &decorated_child,
                            source,
                            styles,
                            content as u32,
                            settings,
                            child_indent,
                            rules,
                            &inner.items,
                            &current_raster_floats,
                            &child_indent_ranges,
                            None,
                        )?
                    };
                (
                    layout,
                    ruby,
                    Some(Box::new(inner.text)),
                    nested_raster_placements,
                    height,
                )
            } else if current_raster_floats.is_empty() {
                let (layout, ruby) = layout_with_images(
                    context,
                    fonts,
                    &child,
                    content as u32,
                    settings,
                    styles,
                    &child_flow_items,
                    LineIndent::default(),
                    rules,
                    None,
                );
                let height = layout.height();
                (layout, ruby, None, Vec::new(), height)
            } else {
                let composed = layout_with_nested_raster_floats(
                    context,
                    fonts,
                    &child,
                    source,
                    styles,
                    content as u32,
                    settings,
                    child_indent,
                    rules,
                    &child_flow_items,
                    &current_raster_floats,
                    &child_indent_ranges,
                    None,
                );
                let Some((layout, ruby, placements, height)) = composed else {
                    return None;
                };
                (layout, ruby, None, placements, height)
            };
        let has_raw_source_map = raw_source_map.is_some();
        if let Some(source_map) = raw_source_map {
            if inner_inline_text.is_some() {
                return None;
            }
            inner_inline_text = Some(Box::new(source_map));
        }
        if !has_raw_source_map && inner_inline_text.is_none() && !child_generated.is_empty() {
            let mut source_map = InlineText {
                text: child_text.clone(),
                segments: nested_float_source_segments(&bytes, child_generated, child_text.len())?,
                boxes: Vec::new(),
                decorations: Vec::new(),
                inline_images: Vec::new(),
                generated: true,
                detached_initial: false,
            };
            source_map.localize_source_segments(bytes.start)?;
            inner_inline_text = Some(Box::new(source_map));
        }
        if !has_raw_source_map && let Some(inner) = inner_inline_text.as_deref_mut() {
            let projection = InlineText {
                text: child_text.clone(),
                segments: nested_float_source_segments(&bytes, child_generated, child_text.len())?,
                boxes: Vec::new(),
                decorations: Vec::new(),
                inline_images: Vec::new(),
                generated: false,
                detached_initial: false,
            };
            let independent_inner_boxes = nested_flow_item_ids
                .iter()
                .filter_map(|(_, host_box, item_id)| {
                    (*host_box == 0)
                        .then(|| usize::try_from(*item_id).ok())
                        .flatten()
                })
                .collect::<Vec<_>>();
            let rebased = inner
                .rebase_box_sources_through_skipping_inner(&projection, &independent_inner_boxes);

            rebased?;
        }
        let last_line = layout.lines().last();

        let baseline = last_line?.metrics().baseline;
        let content_box_height = |height: Option<ImageLength>| {
            height
                .and_then(ImageLength::css_length)
                .map(edge)
                .map(|height| height - if edges_in_dimensions { vertical } else { 0.0 })
        };
        let requested_height = content_box_height(style.image_height).unwrap_or(height);
        let min_height = content_box_height(style.min_height).unwrap_or(0.0);
        let max_height = content_box_height(style.image_max_height);
        let constrained_height =
            max_height.map_or(requested_height, |maximum| requested_height.min(maximum));
        let content_height = constrained_height.max(min_height);
        if !height.is_finite()
            || !requested_height.is_finite()
            || !min_height.is_finite()
            || max_height.is_some_and(|maximum| !maximum.is_finite())
            || content_height < height
        {
            // Keep the child layout intact until overflow and clipping have a
            // source-mapped paint and hit-test path.
            return None;
        }
        let painted_height = content_height + vertical;
        let outer_height = painted_height + margin[0] + margin[2];
        if !painted_height.is_finite()
            || painted_height >= settings.text_height() as f32
            || !outer_height.is_finite()
            || outer_height <= 0.0
            || outer_height >= settings.text_height() as f32
        {
            return None;
        }
        if remaining_items == 0 {
            return None;
        }

        let mut outer_hit_expansion = [0.0; 4];
        let mut outer_paint_padding = vec![[0.0; 4]; outer_decorations.len()];
        let mut nested_top = 0.0;
        let mut nested_bottom = 0.0;
        for (index, decoration) in outer_decorations.iter().enumerate() {
            outer_paint_padding[index] = decoration.padding;
            outer_paint_padding[index][0] += nested_top;
            outer_paint_padding[index][2] += nested_bottom;
            nested_top += decoration.padding[0] + decoration.border[0].width as f32;
            nested_bottom += decoration.padding[2] + decoration.border[2].width as f32;
        }
        if !nested_top.is_finite()
            || !nested_bottom.is_finite()
            || nested_top + nested_bottom > settings.text_height() as f32
        {
            return None;
        }
        for decoration in &outer_decorations {
            for side in 0..4 {
                outer_hit_expansion[side] +=
                    decoration.padding[side] + decoration.border[side].width as f32;
            }
        }
        let box_id = plan.text.boxes.len();
        let item_id = u64::try_from(box_id).ok()?;
        for (child_index, _, nested_item_id) in nested_flow_item_ids {
            plan.nested_flow_placements
                .push((child_index, box_id, nested_item_id));
        }
        let float_direction = source.elements[element]
            .parent
            .map_or(style.direction, |parent| styles[parent].direction);
        let spec = if candidate.floating {
            let edges = crate::float_layout::float_box_edges_with_settings(style, width, settings)?;
            let side = style.float_side?.resolve(float_direction);
            let spec_result = crate::float_layout::nested_text_spec(
                element,
                block.key,
                side,
                content as u32,
                edges,
                style.background.filter(|_| style.flow.painted),
            );

            let spec = spec_result?;
            if spec.width > width && !allow_nested_float_overflow {
                return None;
            }
            Some(spec)
        } else {
            None
        };
        for decoration in outer_decorations.iter().rev() {
            plan.items.push(InlineBox {
                id: decoration.start_spacer,
                index: plan.text.text.len(),
                kind: InlineBoxKind::InFlowStart,
                width: decoration.start_width,
                height: 0.0,
                baseline: Some(0.0),
                vertical_align: parley::VerticalAlign::BASELINE,
            });
        }
        plan.items.push(InlineBox {
            id: item_id,
            index: plan.text.text.len(),
            kind: InlineBoxKind::InFlow,
            width: if candidate.floating { 0.0 } else { outer_width },
            height: if candidate.floating {
                0.0
            } else {
                outer_height
            },
            baseline: Some(if candidate.floating {
                0.0
            } else {
                baseline + padding[0] + border[0].width as f32 + margin[0]
            }),
            vertical_align: style.image_align,
        });
        for decoration in &outer_decorations {
            plan.items.push(InlineBox {
                id: decoration.end_spacer,
                index: plan.text.text.len(),
                kind: InlineBoxKind::InFlowEnd,
                width: decoration.end_width,
                height: 0.0,
                baseline: Some(0.0),
                vertical_align: parley::VerticalAlign::BASELINE,
            });
        }
        for (index, decoration) in outer_decorations.iter().enumerate().rev() {
            plan.text.decorations.push(InlineDecoration {
                source: candidate.authored.clone(),
                layout: None,
                full_width: false,
                outer_box: false,
                rtl: decoration.rtl,
                border: decoration.border,
                padding: outer_paint_padding[index],
                margin: decoration.margin,
                gray: decoration.gray,
                image_offsets: Vec::new(),
                child_boxes: vec![box_id],
                start_spacer: decoration.start_spacer,
                end_spacer: decoration.end_spacer,
            });
        }
        for decoration in projected_outer_decorations.iter().rev() {
            plan.text.decorations.push(InlineDecoration {
                source: decoration.source.clone(),
                layout: None,
                full_width: false,
                outer_box: false,
                rtl: decoration.rtl,
                border: decoration.border,
                padding: decoration.padding,
                margin: decoration.margin,
                gray: decoration.gray,
                image_offsets: Vec::new(),
                child_boxes: vec![box_id],
                start_spacer: decoration.start_spacer,
                end_spacer: decoration.end_spacer,
            });
        }
        projected_decorations.extend(projected_outer_decorations);
        if let Some(spec) = spec {
            plan.float_anchors.push(FloatAnchor {
                box_id,
                element: candidate.element,
                item_id,
                source_offset: candidate.text.start,
                spec,
                clear: style.clear.resolve(float_direction),
            });
        }
        remaining_items -= 1;
        start = source_range.end;
        plan.text.boxes.push(TextBox {
            source: bytes,
            layout,
            ruby,
            x: 0.0,
            y: 0.0,
            size: [content, content_height],
            padding,
            outer_hit_expansion,
            border,
            margin,
            gray: style.background.filter(|_| style.flow.painted),
            floating: candidate.floating,
            inline_images: child_image_refs,
            nested_raster_floats: nested_raster_placements,
            cell_decorations: Vec::new(),
            inner_inline_text,
        });
    }
    let appended = plan.append(block, start..block.text.len(), &boxed_ranges);

    appended?;
    let finished = plan.finish_generated();

    finished?;
    let host_generated: Vec<_> = block
        .generated
        .iter()
        .enumerate()
        .filter(|(index, _)| !routed_precomposed_generated.contains(index))
        .map(|(_, run)| crate::book_style::pseudo::Run {
            bytes: run.bytes.clone(),
            style: run.style,
            host: run.host,
        })
        .collect();
    let typography = plan.attach_source_generated_typography(&host_generated);

    typography?;
    let spacers = plan.attach_projected_wrapper_spacers(&projected_decorations, remaining);

    spacers?;
    let host_images: Vec<_> = inline_images
        .iter()
        .filter(|image| !owned_images.contains(&image.illustration))
        .cloned()
        .collect();
    let host_remaining = remaining
        .checked_sub(owned_images.len())?
        .checked_sub(plan.nested_items)?;
    let images_attached = plan.attach_images(&host_images, host_remaining);

    images_attached?;
    let gaps_attached = plan.attach_block_gaps(
        source_inline_items,
        block_breaks,
        &candidates
            .iter()
            .filter(|candidate| candidate.floating)
            .map(|candidate| candidate.text.clone())
            .collect::<Vec<_>>(),
        host_remaining,
    );

    gaps_attached?;
    if let Some(letter) = &block.first_letter {
        let host_has_letter_bytes = plan
            .text
            .segments
            .iter()
            .any(|segment| intersection(&segment.source, &letter.bytes).is_some());
        if !plan.text.source_range_is_mapped_or_boxed(&letter.bytes)
            || (host_has_letter_bytes && plan.text.layout_covering_span(&letter.bytes).is_none())
        {
            return None;
        }
    }

    Some(plan)
}

impl<'a> Plan<'a> {
    pub(super) fn owns_nested_raster(&self, illustration: usize) -> bool {
        self.text
            .boxes
            .iter()
            .any(|child| child.owns_nested_raster(illustration))
    }

    fn new(generated: Option<GeneratedEdges<'a>>) -> Self {
        let (text, typography, generated_insertions, generated_suffix) = match generated {
            Some(generated) => (
                generated.prefix,
                generated.prefix_typography,
                generated.insertions,
                Some(GeneratedSuffix {
                    text: generated.suffix,
                    source_start: generated.suffix_start,
                    typography: generated.suffix_typography,
                }),
            ),
            None => (String::new(), Vec::new(), Vec::new(), None),
        };
        let has_generated = generated_suffix.is_some();
        Self {
            text: InlineText {
                text,
                segments: Vec::new(),
                boxes: Vec::new(),
                decorations: Vec::new(),
                inline_images: Vec::new(),
                generated: has_generated,
                detached_initial: false,
            },
            runs: Vec::new(),
            items: Vec::new(),
            float_anchors: Vec::new(),
            nested_items: 0,
            nested_flow_placements: Vec::new(),
            typography,
            generated_insertions,
            next_generated_insertion: 0,
            generated_suffix,
        }
    }

    fn finish_generated(&mut self) -> Option<()> {
        if self.next_generated_insertion != self.generated_insertions.len() {
            return None;
        }
        let Some(suffix) = self.generated_suffix.take() else {
            return Some(());
        };
        let output_start = self.text.text.len();
        let output_end = output_start.checked_add(suffix.text.len())?;
        for run in suffix.typography {
            let start =
                output_start.checked_add(run.bytes.start.checked_sub(suffix.source_start)?)?;
            let end = output_start.checked_add(run.bytes.end.checked_sub(suffix.source_start)?)?;
            if start > end || end > output_end {
                return None;
            }
            self.typography.push(crate::book_style::pseudo::Run {
                bytes: start..end,
                style: run.style,
                host: run.host,
            });
        }
        self.text.text.push_str(&suffix.text);
        Some(())
    }

    fn attach_projected_wrapper_spacers(
        &mut self,
        wrappers: &[OuterInlineDecoration],
        remaining: usize,
    ) -> Option<()> {
        if self
            .items
            .len()
            .checked_add(wrappers.len().checked_mul(2)?)?
            > remaining
        {
            return None;
        }
        for wrapper in wrappers {
            let start = self
                .text
                .layout_offset(wrapper.source.start, Affinity::Before)?;
            let end = self
                .text
                .layout_offset(wrapper.source.end, Affinity::After)?;
            if start >= end || end > self.text.text.len() {
                return None;
            }
            self.items.push(InlineBox {
                id: wrapper.start_spacer,
                index: start,
                kind: InlineBoxKind::InFlowStart,
                width: wrapper.start_width,
                height: 0.0,
                baseline: Some(0.0),
                vertical_align: parley::VerticalAlign::BASELINE,
            });
            self.items.push(InlineBox {
                id: wrapper.end_spacer,
                index: end,
                kind: InlineBoxKind::InFlowEnd,
                width: wrapper.end_width,
                height: 0.0,
                baseline: Some(0.0),
                vertical_align: parley::VerticalAlign::BASELINE,
            });
        }
        self.items.sort_by_key(|item| item.index);
        Some(())
    }

    fn attach_images(&mut self, images: &[InlineImageBox], remaining: usize) -> Option<()> {
        if self.items.len().checked_add(images.len())? > remaining {
            return None;
        }
        for image in images {
            let offset = self
                .text
                .layout_offset(image.source_offset, Affinity::Before)?;
            let id = INLINE_IMAGE_ID_BASE.checked_sub(image.illustration as u64)?;
            let mut item = image.item.clone();
            item.id = id;
            item.index = offset;
            self.items.push(item);
            self.text.inline_images.push(InlineImageRef {
                id,
                source_offset: image.source_offset,
                illustration: image.illustration,
            });
        }
        self.items.sort_by_key(|item| item.index);
        Some(())
    }

    fn attach_generated_typography(
        &mut self,
        runs: &[crate::book_style::pseudo::Run<'a>],
    ) -> Option<()> {
        for run in runs {
            if run.bytes.start >= run.bytes.end || run.bytes.end > self.text.text.len() {
                return None;
            }
            let start = self.text.layout_offset(run.bytes.start, Affinity::After)?;
            let end = self.text.layout_offset(run.bytes.end, Affinity::Before)?;
            if start >= end {
                return None;
            }
            self.typography.push(crate::book_style::pseudo::Run {
                bytes: start..end,
                style: run.style,
                host: run.host,
            });
        }
        self.typography.sort_by_key(|run| run.bytes.start);
        Some(())
    }

    fn attach_source_generated_typography(
        &mut self,
        runs: &[crate::book_style::pseudo::Run<'a>],
    ) -> Option<()> {
        for run in runs {
            if run.bytes.start >= run.bytes.end
                || !self.text.source_range_is_mapped_or_boxed(&run.bytes)
            {
                return None;
            }
            for bytes in self.text.layout_spans(&run.bytes) {
                if self.typography.len() == MAX_PARAGRAPH_GENERATED_TYPOGRAPHY {
                    return None;
                }
                if !self.typography.iter().any(|existing| {
                    existing.bytes == bytes
                        && std::ptr::eq(existing.style, run.style)
                        && existing.host == run.host
                }) {
                    self.typography.push(crate::book_style::pseudo::Run {
                        bytes,
                        style: run.style,
                        host: run.host,
                    });
                }
            }
        }
        self.typography
            .sort_by_key(|run| (run.bytes.start, run.bytes.end));
        Some(())
    }

    fn attach_flow_items(&mut self, items: &[InlineBox], remaining: usize) -> Option<()> {
        if self.items.len().checked_add(items.len())? > remaining {
            return None;
        }
        for source_item in items {
            let mut item = source_item.clone();
            item.index = self.text.layout_offset(item.index, Affinity::After)?;
            self.items.push(item);
        }
        self.items.sort_by_key(|item| item.index);
        Some(())
    }

    fn attach_block_gaps(
        &mut self,
        source_items: &[InlineBox],
        block_breaks: &[usize],
        child_ranges: &[Range<usize>],
        remaining: usize,
    ) -> Option<()> {
        for (gap_index, &separator) in block_breaks.iter().enumerate() {
            if child_ranges
                .iter()
                .any(|range| range.start <= separator && separator < range.end)
            {
                continue;
            }
            let id = float_block_gap_id(gap_index)?;
            let source_item = source_items.iter().find(|item| item.id == id)?;
            let mut item = (*source_item).clone();
            item.index = self.text.layout_offset(separator, Affinity::Before)?;
            self.items.push(item);
        }
        if self.items.len() > remaining {
            return None;
        }
        self.items.sort_by_key(|item| item.index);
        Some(())
    }

    fn order_nested_flow_items(
        &mut self,
        source_items: &[InlineBox],
        source_order: &HashMap<u64, usize>,
    ) -> Option<()> {
        let mut projected_indices = HashMap::with_capacity(source_items.len());
        for source_item in source_items {
            let item = self.items.iter().find(|item| item.id == source_item.id)?;
            if self
                .items
                .iter()
                .any(|other| is_inline_wrapper_spacer(other.id) && other.index == item.index)
            {
                // Wrapper edges add a third event at this byte. Keep that
                // source-order combination on the bounded fallback.
                return None;
            }
            projected_indices.insert(source_item.id, item.index);
        }
        for gap in source_items
            .iter()
            .filter(|item| is_float_block_gap(item.id))
        {
            let gap_index = *projected_indices.get(&gap.id)?;
            for image in source_items.iter().filter(|item| {
                !is_float_block_gap(item.id) && projected_indices.get(&item.id) == Some(&gap_index)
            }) {
                if !source_order.contains_key(&gap.id) || !source_order.contains_key(&image.id) {
                    // Projection can collapse distinct source offsets. If
                    // their order was not proven before projection, fall back.
                    return None;
                }
            }
        }
        self.items
            .sort_by_key(|item| (item.index, source_order.get(&item.id).copied().unwrap_or(0)));
        Some(())
    }
}

impl<'a> Plan<'a> {
    fn append(
        &mut self,
        block: &LayoutBlock<'_>,
        source: Range<usize>,
        boxed_ranges: &[Range<usize>],
    ) -> Option<()> {
        if source.start > source.end || source.end > block.text.len() {
            return None;
        }
        if source.is_empty() {
            while self.next_generated_insertion < self.generated_insertions.len() {
                let insertion = &self.generated_insertions[self.next_generated_insertion];
                if insertion.source_at < source.start {
                    return None;
                }
                if insertion.source_at > source.start {
                    break;
                }
                let output_start = self.text.text.len();
                let output_end = output_start.checked_add(insertion.text.len())?;
                self.text.text.push_str(&insertion.text);
                for run in &insertion.typography {
                    let start = output_start.checked_add(run.bytes.start)?;
                    let end = output_start.checked_add(run.bytes.end)?;
                    if start > end || end > output_end {
                        return None;
                    }
                    self.typography.push(crate::book_style::pseudo::Run {
                        bytes: start..end,
                        style: run.style,
                        host: run.host,
                    });
                }
                self.next_generated_insertion += 1;
            }
            return Some(());
        }
        let mut cursor = source.start;
        while self.next_generated_insertion < self.generated_insertions.len() {
            let source_at = self.generated_insertions[self.next_generated_insertion].source_at;
            if source_at < cursor {
                return None;
            }
            if source_at >= source.end {
                break;
            }
            let (source_at, text, typography) = {
                let insertion = &self.generated_insertions[self.next_generated_insertion];
                (
                    insertion.source_at,
                    insertion.text.clone(),
                    insertion
                        .typography
                        .iter()
                        .map(|run| crate::book_style::pseudo::Run {
                            bytes: run.bytes.clone(),
                            style: run.style,
                            host: run.host,
                        })
                        .collect::<Vec<_>>(),
                )
            };
            Self::append_source(self, block, cursor..source_at, boxed_ranges);
            let output_start = self.text.text.len();
            let output_end = output_start.checked_add(text.len())?;
            self.text.text.push_str(&text);
            for run in &typography {
                let start = output_start.checked_add(run.bytes.start)?;
                let end = output_start.checked_add(run.bytes.end)?;
                if start > end || end > output_end {
                    return None;
                }
                self.typography.push(crate::book_style::pseudo::Run {
                    bytes: start..end,
                    style: run.style,
                    host: run.host,
                });
            }
            cursor = source_at;
            self.next_generated_insertion += 1;
        }
        Self::append_source(self, block, cursor..source.end, boxed_ranges);
        Some(())
    }

    fn append_source(
        &mut self,
        block: &LayoutBlock<'_>,
        source: Range<usize>,
        boxed_ranges: &[Range<usize>],
    ) {
        if source.is_empty() {
            return;
        }
        let offset = self.text.text.len();
        self.runs.extend(
            slice_runs(block, &source, offset)
                .into_iter()
                .filter(|run| {
                    let start = source.start + run.bytes.start - offset;
                    let end = source.start + run.bytes.end - offset;
                    // Extraction may assign collapsed boundary whitespace to the next
                    // node. Use the host style on that whitespace outside the box.
                    !boxed_ranges
                        .iter()
                        .any(|child| child.start <= start && end <= child.end)
                }),
        );
        self.text.text.push_str(&block.text[source.clone()]);
        self.text.segments.push(Segment {
            source,
            offset,
            display_end: None,
        });
    }
}

impl InlineText {
    pub(crate) fn decoration_fragments(
        &self,
        layout: &Layout<PaintBrush>,
    ) -> Vec<InlineDecorationFragment> {
        let mut spacers = BTreeMap::<u64, (usize, f32, f32)>::new();
        for (line_index, line) in layout.lines().enumerate() {
            for item in line.items() {
                if let PositionedLayoutItem::InlineBox(item) = item
                    && is_inline_wrapper_spacer(item.id)
                {
                    spacers.insert(item.id, (line_index, item.x, item.width));
                }
            }
        }
        let mut fragments = Vec::new();
        for decoration in &self.decorations {
            let rtl = decoration.rtl;
            let ranges: Vec<_> = decoration.layout.clone().map_or_else(
                || self.layout_spans(&decoration.source).collect(),
                |range| vec![range],
            );
            let mut by_line = BTreeMap::<usize, Vec<BoundingBox>>::new();
            for range in ranges {
                if !range.is_empty() {
                    let start =
                        Cursor::from_byte_index(layout, range.start, TextAffinity::Downstream);
                    let end = Cursor::from_byte_index(layout, range.end, TextAffinity::Upstream);
                    if start.index() != range.start || end.index() != range.end {
                        continue;
                    }
                    Selection::new(start, end).geometry_with(layout, |bounds, line| {
                        by_line.entry(line).or_default().push(bounds);
                    });
                }
            }
            for (line_index, line) in layout.lines().enumerate() {
                for item in line.items() {
                    let PositionedLayoutItem::InlineBox(item) = item else {
                        continue;
                    };
                    let contains_image = self
                        .inline_images
                        .iter()
                        .find(|image| image.id == item.id)
                        .is_some_and(|image| {
                            decoration.image_offsets.contains(&image.source_offset)
                        });
                    let contains_child = decoration.child_boxes.contains(&(item.id as usize));
                    if contains_image || contains_child {
                        by_line
                            .entry(line_index)
                            .or_default()
                            .push(BoundingBox::new(
                                f64::from(item.x),
                                f64::from(item.y),
                                f64::from(item.x + item.width),
                                f64::from(item.y + item.height),
                            ));
                    }
                }
            }
            if !decoration.child_boxes.is_empty() {
                for bounds in by_line.values_mut() {
                    if bounds.len() > 1 {
                        let mut positions = bounds.iter();
                        let Some(first) = positions.next() else {
                            continue;
                        };
                        let (mut x0, mut y0, mut x1, mut y1) =
                            (first.x0, first.y0, first.x1, first.y1);
                        for bounds in positions {
                            x0 = x0.min(bounds.x0);
                            y0 = y0.min(bounds.y0);
                            x1 = x1.max(bounds.x1);
                            y1 = y1.max(bounds.y1);
                        }
                        let combined = BoundingBox::new(x0, y0, x1, y1);
                        bounds.clear();
                        bounds.push(combined);
                    }
                }
            }
            if decoration.outer_box {
                let mut bounds = by_line.values().flatten();
                let Some(first) = bounds.next() else {
                    continue;
                };
                let (mut x0, mut y0, mut x1, mut y1) = (first.x0, first.y0, first.x1, first.y1);
                for bounds in bounds {
                    x0 = x0.min(bounds.x0);
                    y0 = y0.min(bounds.y0);
                    x1 = x1.max(bounds.x1);
                    y1 = y1.max(bounds.y1);
                }
                let fragment = InlineDecorationFragment {
                    x0: (if decoration.full_width {
                        0.0
                    } else {
                        x0 as f32
                    }) + decoration.margin[3],
                    x1: if decoration.full_width {
                        layout.layout_max_advance()
                    } else {
                        x1 as f32
                    } - decoration.margin[1],
                    y0: y0 as f32 + decoration.margin[0],
                    y1: y1 as f32 - decoration.margin[2],
                    border: decoration.border,
                    gray: decoration.gray,
                };
                if [fragment.x0, fragment.x1, fragment.y0, fragment.y1]
                    .into_iter()
                    .all(f32::is_finite)
                    && fragment.x0 < fragment.x1
                    && fragment.y0 < fragment.y1
                {
                    fragments.push(fragment);
                }
                continue;
            }
            let Some(first_geometry_line) = by_line.keys().next().copied() else {
                continue;
            };
            let Some(last_geometry_line) = by_line.keys().next_back().copied() else {
                continue;
            };
            if decoration.full_width {
                let top = by_line
                    .values()
                    .flatten()
                    .map(|bounds| bounds.y0 as f32)
                    .fold(f32::INFINITY, f32::min)
                    - decoration.padding[0]
                    - decoration.border[0].width as f32;
                let bottom = by_line
                    .values()
                    .flatten()
                    .map(|bounds| bounds.y1 as f32)
                    .fold(f32::NEG_INFINITY, f32::max)
                    + decoration.padding[2]
                    + decoration.border[2].width as f32;
                let fragment = InlineDecorationFragment {
                    x0: decoration.margin[3]
                        - decoration.padding[3]
                        - decoration.border[3].width as f32,
                    x1: layout.layout_max_advance() - decoration.margin[1]
                        + decoration.padding[1]
                        + decoration.border[1].width as f32,
                    y0: top,
                    y1: bottom,
                    border: decoration.border,
                    gray: decoration.gray,
                };
                if [fragment.x0, fragment.x1, fragment.y0, fragment.y1]
                    .into_iter()
                    .all(f32::is_finite)
                    && fragment.x0 < fragment.x1
                    && fragment.y0 < fragment.y1
                {
                    fragments.push(fragment);
                }
                continue;
            }
            let start_spacer = spacers.get(&decoration.start_spacer).copied();
            let end_spacer = spacers.get(&decoration.end_spacer).copied();
            // Selection geometry can include a one-pixel caret sliver at the
            // wrapper's byte boundary. If that sliver lies inside an edge
            // spacer, it is not part of the selected text bounds.
            by_line.retain(|_, bounds| {
                bounds.retain(|bounds| {
                    let thin = bounds.x1 - bounds.x0 <= 1.0;
                    !thin
                        || ![start_spacer, end_spacer]
                            .into_iter()
                            .flatten()
                            .any(|(_, x, width)| {
                                bounds.x0 >= f64::from(x) - 1.0
                                    && bounds.x1 <= f64::from(x + width) + 1.0
                            })
                });
                !bounds.is_empty()
            });
            let first_line = start_spacer.map_or(first_geometry_line, |position| position.0);
            let last_line = end_spacer.map_or(last_geometry_line, |position| position.0);
            let spacer_positions_follow_direction = match (start_spacer, end_spacer) {
                (Some((start_line, start_x, start_width)), Some((end_line, end_x, end_width)))
                    if start_line == end_line =>
                {
                    if rtl {
                        start_x >= end_x + end_width - 1.0
                    } else {
                        start_x + start_width <= end_x + 1.0
                    }
                }
                _ => true,
            };
            let left_margin = decoration.margin[3];
            let right_margin = decoration.margin[1];
            let left_padding_border = decoration.padding[3] + decoration.border[3].width as f32;
            let right_padding_border = decoration.padding[1] + decoration.border[1].width as f32;
            let vertical_start = decoration.padding[0] + decoration.border[0].width as f32;
            let vertical_end = decoration.padding[2] + decoration.border[2].width as f32;
            for (line, mut bounds) in by_line {
                bounds.sort_by(|a, b| a.x0.total_cmp(&b.x0));
                let mut merged: Vec<BoundingBox> = Vec::with_capacity(bounds.len());
                for bounds in bounds {
                    if let Some(previous) = merged.last_mut()
                        && bounds.x0 <= previous.x1 + 1.0
                    {
                        previous.x1 = previous.x1.max(bounds.x1);
                        previous.y0 = previous.y0.min(bounds.y0);
                        previous.y1 = previous.y1.max(bounds.y1);
                    } else {
                        merged.push(bounds);
                    }
                }
                let last_rect = merged.len().saturating_sub(1);
                for (index, bounds) in merged.into_iter().enumerate() {
                    let is_start =
                        line == first_line && if rtl { index == last_rect } else { index == 0 };
                    let is_end =
                        line == last_line && if rtl { index == 0 } else { index == last_rect };
                    let mut border = decoration.border;
                    if rtl {
                        if !is_start {
                            border[1] = Stroke::default();
                        }
                        if !is_end {
                            border[3] = Stroke::default();
                        }
                    } else {
                        if !is_start {
                            border[3] = Stroke::default();
                        }
                        if !is_end {
                            border[1] = Stroke::default();
                        }
                    }
                    let fragment = InlineDecorationFragment {
                        x0: if rtl && is_end {
                            if spacer_positions_follow_direction {
                                end_spacer
                                    .map_or(bounds.x0 as f32 - left_padding_border, |(_, x, _)| {
                                        x + left_margin
                                    })
                            } else {
                                bounds.x0 as f32 - left_padding_border
                            }
                        } else if !rtl && is_start {
                            if spacer_positions_follow_direction {
                                start_spacer.map_or(bounds.x0 as f32 + left_margin, |(_, x, _)| {
                                    x + left_margin
                                })
                            } else {
                                bounds.x0 as f32 - left_padding_border
                            }
                        } else {
                            bounds.x0 as f32
                        },
                        x1: if rtl && is_start {
                            if spacer_positions_follow_direction {
                                start_spacer
                                    .map_or(bounds.x1 as f32 - right_margin, |(_, x, width)| {
                                        x + width - right_margin
                                    })
                            } else {
                                bounds.x1 as f32 + right_padding_border
                            }
                        } else if !rtl && is_end {
                            if spacer_positions_follow_direction {
                                end_spacer.map_or(
                                    bounds.x1 as f32 + right_padding_border,
                                    |(_, x, width)| x + width - right_margin,
                                )
                            } else {
                                bounds.x1 as f32 + right_padding_border
                            }
                        } else {
                            bounds.x1 as f32
                        },
                        y0: bounds.y0 as f32 - vertical_start,
                        y1: bounds.y1 as f32 + vertical_end,
                        border,
                        gray: decoration.gray,
                    };
                    if [fragment.x0, fragment.x1, fragment.y0, fragment.y1]
                        .into_iter()
                        .all(f32::is_finite)
                        && fragment.x0 <= fragment.x1
                        && fragment.y0 < fragment.y1
                    {
                        fragments.push(fragment);
                    }
                }
            }
        }
        fragments
    }
}
