//! A compact bounded grid box for supported tables inside joined notes.
use super::{InlineImageBox, InlineText, Segment, TextBox, slice_runs};
use crate::{
    Settings,
    book_style::{BoxMargin, BoxSizing, CssLength, ImageLength, Style, flow::Display},
    flow_view::{LayoutBlock, LayoutRuby},
    parley_layout::{
        Illustration, LineIndent, PaintBrush, RubyOverlay,
        layout_with_images_and_alignment_and_indent_ranges,
        layout_with_images_and_alignment_ranges, make_paragraph_with_alignment_and_indent_ranges,
        make_paragraph_with_alignment_ranges, note_inline::Table,
    },
    source::Source,
    table_borders::{Frame, Stroke},
    table_layout::{Cell, vertical::CellAlignment},
    vertical_padding::Fill,
};
use parley::{
    FontContext, InlineBox, InlineBoxKind, Layout, LayoutContext, PositionedInlineBox,
    PositionedLayoutItem, VerticalAlign,
};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;

const MAX_INLINE_TABLE_CELLS: usize = 64;
const MAX_NESTED_INLINE_TABLE_CHILDREN: usize = 64;

#[derive(Clone)]
pub(in crate::parley_layout) struct Image {
    pub(in crate::parley_layout) cell: Option<Cell>,
    pub(in crate::parley_layout) id: u64,
    pub(in crate::parley_layout) element: usize,
    pub(in crate::parley_layout) offset: usize,
    pub(in crate::parley_layout) display: (u32, u32),
    pub(in crate::parley_layout) nested_float: Option<super::NestedRasterFloat>,
    pub(in crate::parley_layout) space_after: bool,
    pub(in crate::parley_layout) kind: InlineBoxKind,
    pub(in crate::parley_layout) vertical_align: VerticalAlign,
}

struct CellImage {
    item: InlineBox,
    display: (u32, u32),
    element: usize,
    illustration: usize,
    source_offset: usize,
    nested_float: Option<super::NestedRasterFloat>,
}

#[derive(Clone, Copy)]
struct ImagePlacement {
    id: usize,
    x: f32,
    y: f32,
    display: (u32, u32),
    float_decoration: Option<FloatDecorationPlacement>,
}

#[derive(Clone, Copy)]
struct FloatDecorationPlacement {
    spec: crate::float_layout::Spec,
    outer_left: f32,
    outer_top: f32,
    outer_bottom: f32,
}

impl FloatDecorationPlacement {
    fn around_content(
        spec: crate::float_layout::Spec,
        content_left: f32,
        content_top: f32,
        content_height: f32,
    ) -> Self {
        Self {
            spec,
            outer_left: content_left - spec.edges.margin[3] as f32 - spec.edges.inset(3) as f32,
            outer_top: content_top - spec.edges.margin[0] as f32 - spec.edges.inset(0) as f32,
            outer_bottom: content_top
                + content_height
                + spec.edges.inset(2) as f32
                + spec.edges.margin[2] as f32,
        }
    }
}

struct OuterBorderSegment {
    side: usize,
    start: f32,
    end: f32,
    edge: f32,
    stroke: Stroke,
}

struct OutsideMarker {
    offset: usize,
    baseline: Option<f32>,
    element: usize,
    depth: usize,
    size: f32,
    width: f32,
    separation: f32,
    kind: crate::list_marker::MarkerKind,
    layout: Option<Layout<PaintBrush>>,
}

/// Resolve the bounded horizontal sizing supported for an atomic inline-block
/// reconstructed as an anonymous CSS-table cell. Its returned natural width
/// participates in track sizing; the minimum prevents a declared inline-block
/// width from being silently compressed when the table is fitted to the page.
fn inline_block_cell_widths(
    style: &Style,
    natural: f32,
    min_content: f32,
    padding: [f32; 4],
    available: u32,
    settings: Settings,
    separate_borders: bool,
    rules: [Stroke; 4],
) -> Option<(f32, f32)> {
    if style.display != Display::InlineBlock {
        return Some((natural, 0.0));
    }
    let has_constraints = style.image_width.is_some()
        || style.min_width.is_some()
        || style.image_min_width.is_some()
        || style.image_max_width.is_some();
    if !has_constraints {
        return Some((natural, 0.0));
    }
    // Collapsed cell borders are resolved between adjacent tracks. Until their
    // half-border insets are represented in the inline-block box model, retain
    // the ordinary-flow fallback for a width-constrained box using them.
    if !separate_borders && rules.iter().any(|edge| edge.width > 0) {
        return None;
    }
    let horizontal_insets = padding[1] + padding[3];
    let content_length = |value: f32| {
        if style.box_sizing == BoxSizing::BorderBox {
            value - horizontal_insets
        } else {
            value
        }
    };
    let font_size = style.font_pixels(settings);
    let declared = style
        .image_width
        .and_then(ImageLength::css_length)
        .map(|length| content_length(length.box_pixels(available, font_size)));
    let css_minimum = [style.min_width, style.image_min_width]
        .into_iter()
        .flatten()
        .map(|length| content_length(length.box_pixels_with_settings(available, &settings)))
        .fold(0.0_f32, f32::max);
    let maximum = style
        .image_max_width
        .and_then(ImageLength::css_length)
        .map(|length| content_length(length.box_pixels(available, font_size)))
        .unwrap_or((available as f32 - horizontal_insets).max(0.0));
    let requested = declared.unwrap_or(natural);
    // CSS resolves a minimum that exceeds the maximum in favor of the minimum.
    let resolved = requested.min(maximum).max(css_minimum);

    if !resolved.is_finite()
        || resolved < 1.0
        || resolved < min_content
        || resolved + horizontal_insets > available as f32
    {
        return None;
    }
    let fixed_minimum = if declared.is_some() || css_minimum > 0.0 {
        resolved
    } else {
        min_content
    };
    Some((resolved, fixed_minimum))
}

/// Resolve supported absolute height constraints for an atomic inline-block
/// reconstructed as a table cell. Content that would overflow the resolved
/// box remains on the ordinary-flow path, where overflow behavior is preserved.
fn inline_block_cell_height(
    style: &Style,
    natural: f32,
    padding: [f32; 4],
    child_vertical_edges: [f32; 2],
    available: u32,
    settings: Settings,
    separate_borders: bool,
    rules: [Stroke; 4],
    percentage_height: Option<u32>,
) -> Option<f32> {
    if style.display != Display::InlineBlock {
        return Some(natural);
    }
    let resolve = |value: ImageLength| match value {
        ImageLength::Fraction(fraction) => percentage_height.map(|height| {
            CssLength::Fraction(fraction).box_pixels_with_settings(height, &settings)
        }),
        _ => value
            .css_length()
            .map(|length| length.box_pixels_with_settings(available, &settings)),
    };
    let declared = style
        .image_height
        .filter(|value| !matches!(value, ImageLength::Auto))
        .and_then(resolve);
    let minimum = style.min_height.and_then(resolve);
    let maximum = style
        .image_max_height
        .filter(|value| !matches!(value, ImageLength::Auto))
        .and_then(resolve);
    if declared.is_none() && minimum.is_none() && maximum.is_none() {
        return Some(natural);
    }
    // Collapsed borders consume shared row geometry. Keep constrained boxes
    // with those borders on the full-flow path until their insets are modeled.
    if !separate_borders && rules.iter().any(|edge| edge.width > 0) {
        return None;
    }
    let parent_vertical_insets = padding[0] + padding[2];
    let child_vertical_insets = child_vertical_edges[0] + child_vertical_edges[1];
    let content_length = |value: f32| {
        if style.box_sizing == BoxSizing::BorderBox {
            value - parent_vertical_insets - child_vertical_insets
        } else {
            value - child_vertical_insets
        }
    };
    let declared = declared.map(content_length);
    let minimum = minimum.map(content_length).unwrap_or(0.0);
    let maximum = maximum.map(content_length).unwrap_or(f32::INFINITY);
    // CSS gives min-height precedence when it exceeds max-height.
    let resolved = declared.unwrap_or(natural).min(maximum).max(minimum);
    if !resolved.is_finite() || resolved < natural || resolved < 0.0 {
        return None;
    }
    Some(resolved)
}

pub(in crate::parley_layout) struct Plan {
    pub(in crate::parley_layout) text: InlineText,
    pub(in crate::parley_layout) runs: Vec<crate::source::StyledText>,
    pub(in crate::parley_layout) item: InlineBox,
    element: usize,
    content_size: [f32; 2],
    margin: [f32; 4],
    vertical_rules: Vec<(f32, Range<f32>, Stroke)>,
    horizontal_rules: Vec<(f32, f32, f32, Stroke)>,
    images: Vec<ImagePlacement>,
    markers: Vec<super::super::PaintedMarker>,
    ruby: Vec<RubyOverlay>,
    border: [Stroke; 4],
    outer_border_segments: Vec<OuterBorderSegment>,
    grid_frame: Range<f32>,
    background: Option<u8>,
    nested: Vec<NestedGridPlan>,
}

struct NestedGridPlan {
    host_range: Range<usize>,
    child_range: Range<usize>,
    item_id: u64,
    plan: Box<Plan>,
}

/// Find a table host at any depth in a text-box tree and return its origin in
/// the root text's coordinate space. Nested atomic boxes (for example, a
/// floated text box inside a reconstructed table cell) own their own inline
/// text maps, so nested table plans cannot assume their host is a direct child.
fn find_text_box_mut<'a>(
    text: &'a mut InlineText,
    source: &Range<usize>,
    origin: (f32, f32),
) -> Option<(&'a mut super::TextBox, (f32, f32))> {
    for child in &mut text.boxes {
        let child_origin = (origin.0 + child.x, origin.1 + child.y);
        if child.source.start == source.start && child.source.end == source.end {
            return Some((child, child_origin));
        }
        if let Some(inner) = child.inner_inline_text.as_deref_mut()
            && let Some(found) = find_text_box_mut(inner, source, child_origin)
        {
            return Some(found);
        }
    }
    None
}

fn add_source_base(range: &mut Range<usize>, base: usize) -> Option<()> {
    range.start = range.start.checked_add(base)?;
    range.end = range.end.checked_add(base)?;
    Some(())
}

fn rebase_inline_text_sources(text: &mut InlineText, base: usize) -> Option<()> {
    for child in &mut text.boxes {
        add_source_base(&mut child.source, base)?;
        if let Some(inner) = child.inner_inline_text.as_deref_mut() {
            rebase_inline_text_sources(inner, base)?;
        }
    }
    Some(())
}

/// A child table is laid out in a zero-based source fragment. Rebase its cell
/// boxes and nested host ranges when attaching it to the containing document so
/// selection and recursive placement continue to address canonical bytes.
fn rebase_plan_sources(plan: &mut Plan, base: usize) -> Option<()> {
    rebase_inline_text_sources(&mut plan.text, base)?;
    for nested in &mut plan.nested {
        add_source_base(&mut nested.host_range, base)?;
        add_source_base(&mut nested.child_range, base)?;
        // Nested plans were already rebased into this plan's coordinate space
        // when they were attached; only this fragment's new outer base remains.
        rebase_plan_sources(&mut nested.plan, base)?;
    }
    Some(())
}

fn move_table_top_margin_to_host_flow(plan: &mut Plan) -> Option<f32> {
    let margin = plan.margin[0];
    let height = plan.item.height - margin;
    let baseline = plan.item.baseline? - margin;
    if !margin.is_finite() || !height.is_finite() || height <= 0.0 || !baseline.is_finite() {
        return None;
    }
    plan.margin[0] = 0.0;
    plan.item.height = height;
    plan.item.baseline = Some(baseline);
    Some(margin)
}

fn move_table_bottom_margin_to_host_flow(plan: &mut Plan) -> Option<f32> {
    let margin = plan.margin[2];
    let height = plan.item.height - margin;
    if !margin.is_finite() || !height.is_finite() || height <= 0.0 {
        return None;
    }
    plan.margin[2] = 0.0;
    plan.item.height = height;
    Some(margin)
}

fn empty_inline_text() -> InlineText {
    InlineText {
        text: String::new(),
        segments: Vec::new(),
        boxes: Vec::new(),
        decorations: Vec::new(),
        inline_images: Vec::new(),
        generated: false,
        detached_initial: false,
    }
}

fn local_range(range: &Range<usize>, base: usize) -> Option<Range<usize>> {
    Some(range.start.checked_sub(base)?..range.end.checked_sub(base)?)
}

fn localize_table(table: &Table, base: usize) -> Option<Table> {
    Some(Table {
        key: table.key,
        element: table.element,
        row_sources: table.row_sources.clone(),
        inline_tracks: table.inline_tracks,
        cells: table
            .cells
            .iter()
            .map(|(element, range, cell)| Some((*element, local_range(range, base)?, *cell)))
            .collect::<Option<Vec<_>>>()?,
        inline_blocks: table
            .inline_blocks
            .iter()
            .map(|member| {
                Some(super::super::note_inline::InlineTableInlineBlock {
                    element: member.element,
                    row: member.row,
                    range: local_range(&member.range, base)?,
                    cell: member.cell,
                })
            })
            .collect::<Option<Vec<_>>>()?,
        markers: table
            .markers
            .iter()
            .map(|marker| {
                Some(super::super::note_inline::TableMarker {
                    offset: marker.offset.checked_sub(base)?,
                    element: marker.element,
                    depth: marker.depth,
                    label: marker.label.clone(),
                    cell: marker.cell,
                })
            })
            .collect::<Option<Vec<_>>>()?,
        flow_breaks: table
            .flow_breaks
            .iter()
            .map(|boundary| {
                Some(super::super::note_inline::TableFlowBreak {
                    cell: boundary.cell,
                    offset: boundary.offset.checked_sub(base)?,
                    previous_block: boundary.previous_block,
                    next_block: boundary.next_block,
                })
            })
            .collect::<Option<Vec<_>>>()?,
        children: table
            .children
            .iter()
            .map(|child| {
                Some(super::super::note_inline::NestedTable {
                    table: Box::new(localize_table(&child.table, base)?),
                    host_cell: child.host_cell,
                    range: local_range(&child.range, base)?,
                })
            })
            .collect::<Option<Vec<_>>>()?,
        captions: table
            .captions
            .iter()
            .map(|caption| {
                Some(super::super::note_inline::TableCaption {
                    element: caption.element,
                    range: local_range(&caption.range, base)?,
                    bottom: caption.bottom,
                    cell: caption.cell,
                    source_cell: caption.source_cell,
                })
            })
            .collect::<Option<Vec<_>>>()?,
    })
}

fn table_owns_image(table: &Table, image: &Image) -> bool {
    table.cells.iter().any(|(_, range, cell)| {
        range.start <= image.offset
            && image.offset <= range.end
            && image.cell.map_or_else(
                || {
                    !table.children.iter().any(|child| {
                        child.range.start <= image.offset && image.offset <= child.range.end
                    })
                },
                |image_cell| *cell == image_cell,
            )
    }) || table.captions.iter().any(|caption| {
        image.cell.is_some_and(|image_cell| {
            caption.cell == Some(image_cell) || caption.source_cell == Some(image_cell)
        }) && caption.range.start <= image.offset
            && image.offset <= caption.range.end
    }) || table
        .children
        .iter()
        .any(|child| table_owns_image(&child.table, image))
}

fn table_directly_owns_image(table: &Table, image: &Image) -> bool {
    table.cells.iter().any(|(_, range, cell)| {
        range.start <= image.offset
            && image.offset <= range.end
            && image.cell.map_or_else(
                || {
                    !table.children.iter().any(|child| {
                        child.range.start <= image.offset && image.offset <= child.range.end
                    })
                },
                |image_cell| *cell == image_cell,
            )
    }) || table.captions.iter().any(|caption| {
        image.cell.is_some_and(|image_cell| {
            caption.cell == Some(image_cell) || caption.source_cell == Some(image_cell)
        }) && caption.range.start <= image.offset
            && image.offset <= caption.range.end
    })
}

/// Add caption text as full-width visual rows while preserving the source table
/// grid identities. The compact joined flow already carries each caption's
/// source range and stable synthetic cell identity; only the layout copy gets
/// shifted row coordinates.
fn table_with_caption_rows(table: &Table) -> Option<(Table, HashMap<Cell, Cell>)> {
    let mut layout = table.clone();
    if layout.captions.is_empty() {
        return Some((layout, HashMap::new()));
    }
    let columns = usize::from(layout.cells.first()?.2.columns);
    let rtl = layout.cells.first()?.2.rtl;
    if columns == 0 {
        return None;
    }
    let top_count = layout
        .captions
        .iter()
        .filter(|caption| !caption.bottom)
        .count();
    let bottom_count = layout.captions.len().checked_sub(top_count)?;
    let data_rows = layout
        .cells
        .iter()
        .map(|(_, _, cell)| cell.after_row)
        .max()?
        .max(layout.row_sources.as_ref().map_or(0, Vec::len));
    let total_rows = top_count
        .checked_add(data_rows)?
        .checked_add(bottom_count)?;
    if total_rows > super::super::MAX_INLINE_TABLE_ROWS {
        return None;
    }

    let mut shifted_cells = HashMap::new();
    for (_, _, cell) in &mut layout.cells {
        let source_cell = *cell;
        cell.row = cell.row.checked_add(top_count)?;
        cell.after_row = cell.after_row.checked_add(top_count)?;
        shifted_cells.insert(source_cell, *cell);
    }
    for marker in &mut layout.markers {
        marker.cell = *shifted_cells.get(&marker.cell)?;
    }
    for member in &mut layout.inline_blocks {
        member.cell = *shifted_cells.get(&member.cell)?;
    }
    for child in &mut layout.children {
        child.host_cell = *shifted_cells.get(&child.host_cell)?;
    }
    if let Some(sources) = &mut layout.row_sources {
        let mut shifted = vec![crate::table_layout::TableRowSource::default(); top_count];
        shifted.extend(sources.iter().copied());
        shifted.resize(total_rows, crate::table_layout::TableRowSource::default());
        *sources = shifted;
    }

    let mut top_row = 0usize;
    let mut bottom_row = top_count + data_rows;
    for caption in &mut layout.captions {
        let identity = caption.cell?;
        if usize::from(identity.columns) != columns || identity.rtl != rtl {
            return None;
        }
        let row = if caption.bottom {
            let row = bottom_row;
            bottom_row = bottom_row.checked_add(1)?;
            row
        } else {
            let row = top_row;
            top_row = top_row.checked_add(1)?;
            row
        };
        let cell = identity.caption_at(row)?;
        caption.source_cell = Some(identity);
        caption.cell = Some(cell);
        layout
            .cells
            .push((caption.element, caption.range.clone(), cell));
    }
    let caption_cells: HashMap<_, _> = layout
        .captions
        .iter()
        .filter_map(|caption| Some((caption.source_cell?, caption.cell?)))
        .collect();
    for boundary in &mut layout.flow_breaks {
        boundary.cell = shifted_cells
            .get(&boundary.cell)
            .or_else(|| caption_cells.get(&boundary.cell))
            .copied()?;
    }
    layout
        .cells
        .sort_unstable_by_key(|(_, range, cell)| (cell.row, cell.column, range.start));
    Some((layout, shifted_cells))
}

fn nested_children_for_cell<'a>(
    table: &'a Table,
    cell: Cell,
) -> Vec<&'a super::super::note_inline::NestedTable> {
    let mut children = table
        .children
        .iter()
        .filter(|child| {
            child.host_cell == cell
                && !table.inline_blocks.iter().any(|member| {
                    member.cell == cell
                        && member.element != child.table.element
                        && member.range.start <= child.range.start
                        && child.range.end <= member.range.end
                })
        })
        .collect::<Vec<_>>();
    children.sort_by_key(|child| child.range.start);
    children
}

struct NestedCellProjection<'a> {
    text: String,
    runs: Vec<crate::source::StyledText>,
    generated: Vec<crate::book_style::pseudo::Run<'a>>,
    inline_text: InlineText,
    item_indexes: Vec<usize>,
    first_letter: Option<crate::book_style::pseudo::LetterRun<'a>>,
    ruby: Vec<LayoutRuby<'a>>,
    backgrounds: Vec<crate::flow_view::TextBackground>,
    decorations: Vec<super::generated::DecorationRange<'a>>,
}

fn project_nested_cell_images(
    images: &[CellImage],
    host: &Range<usize>,
    children: &[&super::super::note_inline::NestedTable],
    projection: &NestedCellProjection<'_>,
) -> Option<Vec<super::InlineImageBox>> {
    images
        .iter()
        .filter(|image| image.nested_float.is_none())
        .filter(|image| {
            !children.iter().any(|child| {
                child.range.start <= image.source_offset && image.source_offset < child.range.end
            })
        })
        .map(|image| {
            let source_offset = image.source_offset.checked_sub(host.start)?;
            let mut item = image.item.clone();
            item.index = projection
                .inline_text
                .layout_offset(source_offset, crate::flow_projection::Affinity::After)?;
            Some(super::InlineImageBox {
                source_offset: item.index,
                element: image.element,
                illustration: image.illustration,
                item,
            })
        })
        .collect()
}

fn push_projected_generated_run<'a>(
    output: &mut Vec<crate::book_style::pseudo::Run<'a>>,
    inline_text: &InlineText,
    host: &Range<usize>,
    source_range: Range<usize>,
    run: &crate::book_style::pseudo::Run<'a>,
) -> Option<()> {
    let local =
        source_range.start.checked_sub(host.start)?..source_range.end.checked_sub(host.start)?;
    let mut spans = inline_text.layout_spans(&local);
    let bytes = spans.next()?;
    if spans.next().is_some() || bytes.len() != source_range.len() {
        return None;
    }
    output.push(crate::book_style::pseudo::Run {
        bytes,
        style: run.style,
        host: run.host,
    });
    Some(())
}

/// Preserve source-mapped generated typography on host text and nested table
/// text, splitting a run around atomic child ranges before mapping it.
fn projected_generated_runs<'a>(
    block: &LayoutBlock<'a>,
    host: &Range<usize>,
    children: &[&super::super::note_inline::NestedTable],
    inline_text: &InlineText,
) -> Option<Vec<crate::book_style::pseudo::Run<'a>>> {
    let mut output = Vec::new();
    for run in block.generated {
        let Some(clipped) = super::intersection(&run.bytes, host) else {
            continue;
        };
        let mut cursor = clipped.start;
        for child in children {
            if child.range.end <= cursor || child.range.start >= clipped.end {
                continue;
            }
            let before_child = cursor..child.range.start.min(clipped.end);
            if !before_child.is_empty() {
                push_projected_generated_run(&mut output, inline_text, host, before_child, run)?;
            }
            cursor = cursor.max(child.range.end.min(clipped.end));
            if cursor >= clipped.end {
                break;
            }
        }
        if cursor < clipped.end {
            push_projected_generated_run(&mut output, inline_text, host, cursor..clipped.end, run)?;
        }
    }
    Some(output)
}

/// Keep prose around nested tables in the host cell's layout while mapping
/// its source bytes around atomic inline boxes. Bounded generated pseudo boxes
/// are reprojected with the same map when their ranges do not cross a child.
fn nested_cell_projection<'a>(
    block: &LayoutBlock<'a>,
    source: &Source,
    owner: usize,
    host: &Range<usize>,
    children: &[&super::super::note_inline::NestedTable],
    joined_decorations: &[super::generated::DecorationRange<'a>],
) -> Option<NestedCellProjection<'a>> {
    if children.is_empty() || children.len() > MAX_NESTED_INLINE_TABLE_CHILDREN {
        return None;
    }
    let mut validation_cursor = host.start;
    for child in children {
        if child.range.is_empty()
            || child.range.start < validation_cursor
            || child.range.end > host.end
        {
            return None;
        }
        validation_cursor = child.range.end;
    }
    let mut text = String::with_capacity(host.len());
    let mut runs = Vec::new();
    let mut segments = Vec::with_capacity(children.len() + 1);
    let mut item_indexes = Vec::with_capacity(children.len());
    let mut cursor = host.start;
    for child in children {
        if child.range.is_empty() || child.range.start < cursor || child.range.end > host.end {
            return None;
        }
        let gap = cursor..child.range.start;
        if !gap.is_empty() {
            let offset = text.len();
            text.push_str(block.text.get(gap.clone())?);
            runs.extend(slice_runs(block, &gap, offset));
            segments.push(Segment {
                source: gap.start - host.start..gap.end - host.start,
                offset,
                display_end: None,
            });
        }
        item_indexes.push(text.len());
        text.push_str(super::NESTED_TABLE_ANCHOR);
        cursor = child.range.end;
    }
    let suffix = cursor..host.end;
    if !suffix.is_empty() {
        let offset = text.len();
        text.push_str(block.text.get(suffix.clone())?);
        runs.extend(slice_runs(block, &suffix, offset));
        segments.push(Segment {
            source: suffix.start - host.start..suffix.end - host.start,
            offset,
            display_end: None,
        });
    }
    let inline_text = InlineText {
        text: text.clone(),
        segments,
        boxes: Vec::new(),
        decorations: Vec::new(),
        inline_images: Vec::new(),
        generated: false,
        detached_initial: false,
    };
    let generated = projected_generated_runs(block, host, children, &inline_text)?;
    let first_letter = if let Some(letter) = block.first_letter.as_ref() {
        if let Some(clipped) = super::intersection(&letter.bytes, host) {
            if clipped != letter.bytes {
                return None;
            }
            let child_owned = children.iter().any(|child| {
                child.range.start <= letter.bytes.start && letter.bytes.end <= child.range.end
            });
            if child_owned {
                None
            } else if children
                .iter()
                .any(|child| super::intersection(&letter.bytes, &child.range).is_some())
                || letter.rule.placement.is_some()
            {
                return None;
            } else {
                let local = letter.bytes.start.checked_sub(host.start)?
                    ..letter.bytes.end.checked_sub(host.start)?;
                let mut spans = inline_text.layout_spans(&local);
                let bytes = spans.next()?;
                if spans.next().is_some() || bytes.len() != letter.bytes.len() {
                    return None;
                }
                Some(crate::book_style::pseudo::LetterRun {
                    bytes,
                    ..letter.clone()
                })
            }
        } else {
            None
        }
    } else {
        None
    };
    let mut ruby = Vec::new();
    for mut annotation in cell_ruby(block, host)? {
        let inside_child = children.iter().any(|child| {
            let child_local = child.range.start - host.start..child.range.end - host.start;
            child_local.start <= annotation.bytes.start && annotation.bytes.end <= child_local.end
        });
        if inside_child {
            continue;
        }
        let mut spans = inline_text.layout_spans(&annotation.bytes);
        let bytes = spans.next()?;
        if spans.next().is_some() || bytes.len() != annotation.bytes.len() {
            return None;
        }
        annotation.bytes = bytes;
        ruby.push(annotation);
    }
    let backgrounds =
        projected_cell_text_backgrounds(&cell_text_backgrounds(block, host), &inline_text);
    let decorations = project_nested_cell_decorations(
        source,
        owner,
        host,
        children,
        &inline_text,
        joined_decorations,
    )?;
    Some(NestedCellProjection {
        text,
        runs,
        generated,
        inline_text,
        item_indexes,
        first_letter,
        ruby,
        backgrounds,
        decorations,
    })
}

/// Rebase host-cell list markers into the projected paragraph around nested
/// table boxes. A marker anchored anywhere in a replaced child range uses the
/// child's atomic inline box as its line anchor; child-owned markers are
/// collected by the child cell and stay in the recursive child plan.
fn project_nested_cell_markers(
    markers: &mut [OutsideMarker],
    host: &Range<usize>,
    children: &[&super::super::note_inline::NestedTable],
    projection: &NestedCellProjection<'_>,
) -> Option<()> {
    for marker in markers {
        let source_offset = marker.offset;
        let mut child_anchor = None;
        for (index, child) in children.iter().enumerate() {
            let start = child.range.start.checked_sub(host.start)?;
            let end = child.range.end.checked_sub(host.start)?;
            if start <= source_offset && source_offset < end {
                child_anchor = Some(*projection.item_indexes.get(index)?);
                break;
            }
        }
        marker.offset = match child_anchor {
            Some(offset) => offset,
            None => projection
                .inline_text
                .layout_offset(source_offset, crate::flow_projection::Affinity::Before)?,
        };
    }
    Some(())
}

/// Carry paragraph spacers through a nested-table projection. A gap at a
/// child's start is ordered before its atomic box; a bounded negative gap
/// there shifts the child and later flow together. Interior gaps and image
/// collisions keep the ordinary fallback.
#[derive(Default)]
struct ProjectedCellFlow {
    items: Vec<InlineBox>,
    negative_offsets: Vec<(u64, f32, usize)>,
    /// Negative gaps exactly at a nested child's start move that atomic box
    /// and later flow together, instead of anchoring only after the gap line.
    leading_child_offsets: Vec<(usize, f32)>,
}

fn project_nested_cell_flow_items(
    flow: &CellFlow,
    host: &Range<usize>,
    children: &[&super::super::note_inline::NestedTable],
    projection: &NestedCellProjection<'_>,
    host_images: &[super::InlineImageBox],
) -> Option<ProjectedCellFlow> {
    if flow.breaks.len() != flow.items.len() || flow.breaks.len() != flow.slots.len() {
        return None;
    }
    let project_offset = |source_offset: usize| -> Option<(usize, bool)> {
        let mut child_anchor = None;
        let mut before_child = false;
        for (index, child) in children.iter().enumerate() {
            let start = child.range.start.checked_sub(host.start)?;
            let end = child.range.end.checked_sub(host.start)?;
            let item_index = *projection.item_indexes.get(index)?;
            if source_offset == start {
                child_anchor = Some(item_index);
                before_child = true;
                break;
            }
            if source_offset == end {
                child_anchor = Some(item_index.checked_add(super::NESTED_TABLE_ANCHOR.len())?);
                break;
            }
            if start < source_offset && source_offset < end {
                return None;
            }
        }
        let target = child_anchor.or_else(|| {
            projection
                .inline_text
                .layout_offset(source_offset, crate::flow_projection::Affinity::Before)
        })?;
        Some((target, before_child))
    };
    let mut projected = Vec::with_capacity(flow.items.len());
    for (&source_offset, item) in flow.breaks.iter().zip(&flow.items) {
        if item.index != source_offset || source_offset >= host.len() {
            return None;
        }
        if children.iter().any(|child| {
            child.range.start < host.start + source_offset
                && host.start + source_offset < child.range.end
        }) {
            // The nested table's own flow plan owns spacers anchored inside
            // its source range; projecting them into the parent would split
            // the atomic inline item.
            continue;
        }
        let (target, _) = project_offset(source_offset)?;
        let precedes_child = children.iter().enumerate().any(|(index, child)| {
            child
                .range
                .start
                .checked_sub(host.start)
                .is_some_and(|start| {
                    source_offset == start && projection.item_indexes.get(index) == Some(&target)
                })
        });
        if (projection.item_indexes.contains(&target) && !precedes_child)
            || host_images.iter().any(|image| image.item.index == target)
            || projected
                .iter()
                .any(|item: &InlineBox| item.index == target)
        {
            return None;
        }
        let mut item = item.clone();
        item.index = target;
        projected.push(item);
    }
    let mut negative_offsets = Vec::with_capacity(flow.negative_offsets.len());
    let mut leading_child_offsets = Vec::new();
    for &(id, requested, source_offset) in &flow.negative_offsets {
        if source_offset >= host.len() {
            return None;
        }
        let absolute_offset = host.start.checked_add(source_offset)?;
        if children
            .iter()
            .any(|child| child.range.start < absolute_offset && absolute_offset < child.range.end)
        {
            continue;
        }
        let (target, before_child) = project_offset(source_offset)?;
        if host_images.iter().any(|image| image.item.index == target) {
            return None;
        }
        if before_child {
            let child_index = children.iter().position(|child| {
                child
                    .range
                    .start
                    .checked_sub(host.start)
                    .is_some_and(|start| start == source_offset)
            })?;
            if !projected
                .iter()
                .any(|item| item.id == id && item.index == target)
            {
                return None;
            }
            leading_child_offsets.push((child_index, requested));
            continue;
        }
        if !projected
            .iter()
            .any(|item| item.id == id && item.index == target)
        {
            return None;
        }
        negative_offsets.push((id, requested, target));
    }
    Some(ProjectedCellFlow {
        items: projected,
        negative_offsets,
        leading_child_offsets,
    })
}

fn nested_table_plan<'a>(
    context: &mut LayoutContext<PaintBrush>,
    fonts: &mut FontContext,
    block: &LayoutBlock<'_>,
    source: &Source,
    child: &super::super::note_inline::NestedTable,
    images: &[Image],
    width: u32,
    settings: Settings,
    styles: &'a [Style],
    user_rules: &crate::user_hyphenation::Rules,
    block_margins: Option<&[crate::block_margins::Space]>,
    block_margin_slots: Option<&[usize]>,
    normal_gap: f32,
    joined_decorations: &[super::generated::DecorationRange<'a>],
) -> Option<Plan> {
    if child.range.is_empty() {
        return None;
    }
    let child_decorations = generated_decorations_for_cell(
        joined_decorations,
        source,
        child.table.element,
        &child.range,
    )?;
    let child_text = block.text.get(child.range.clone())?;
    let child_generated = block
        .generated
        .iter()
        .filter_map(|run| {
            let bytes = super::intersection(&run.bytes, &child.range)?;
            Some(crate::book_style::pseudo::Run {
                bytes: bytes.start.checked_sub(child.range.start)?
                    ..bytes.end.checked_sub(child.range.start)?,
                style: run.style,
                host: run.host,
            })
        })
        .collect::<Vec<_>>();
    let mut child_ruby = Vec::new();
    for mut annotation in block.ruby.iter() {
        if annotation.bytes.end <= child.range.start || annotation.bytes.start >= child.range.end {
            continue;
        }
        if annotation.bytes.start < child.range.start || annotation.bytes.end > child.range.end {
            return None;
        }
        annotation.bytes = annotation.bytes.start.checked_sub(child.range.start)?
            ..annotation.bytes.end.checked_sub(child.range.start)?;
        child_ruby.push(annotation);
    }
    let child_first_letter = if let Some(letter) = block.first_letter.as_ref() {
        if let Some(clipped) = super::intersection(&letter.bytes, &child.range) {
            if clipped != letter.bytes || letter.rule.placement.is_some() {
                return None;
            }
            Some(crate::book_style::pseudo::LetterRun {
                bytes: clipped.start.checked_sub(child.range.start)?
                    ..clipped.end.checked_sub(child.range.start)?,
                ..letter.clone()
            })
        } else {
            None
        }
    } else {
        None
    };
    let child_backgrounds = cell_text_backgrounds(block, &child.range);
    let mut child_block = block
        .text_fragment(
            child.table.element,
            child_text,
            slice_runs(block, &child.range, 0),
        )
        .with_joined_ruby(child_ruby)
        .with_text_backgrounds(child_backgrounds);
    child_block.generated = &child_generated;
    child_block.first_letter = child_first_letter;
    let child_table = localize_table(&child.table, child.range.start)?;
    let child_images = images
        .iter()
        .filter(|image| {
            child.range.start <= image.offset
                && image.offset <= child.range.end
                && table_owns_image(&child.table, image)
        })
        .map(|image| {
            let mut image = image.clone();
            image.offset = image.offset.checked_sub(child.range.start)?;
            Some(image)
        })
        .collect::<Option<Vec<_>>>()?;
    plan(
        context,
        fonts,
        &child_block,
        source,
        &child_table,
        &child_images,
        width,
        settings,
        styles,
        user_rules,
        block_margins,
        block_margin_slots,
        normal_gap,
        &child_decorations,
        true,
    )
}

fn line_inline_box(layout: &Layout<PaintBrush>, id: u64) -> Option<(usize, PositionedInlineBox)> {
    layout.lines().enumerate().find_map(|(line_index, line)| {
        line.items().find_map(|item| match item {
            PositionedLayoutItem::InlineBox(item) if item.id == id => {
                Some((line_index, item.clone()))
            }
            _ => None,
        })
    })
}

fn shift_nested_table_top_margin(
    layout: &mut Layout<PaintBrush>,
    child_item_id: u64,
    requested: f32,
) -> Option<(usize, f32)> {
    line_inline_box(layout, child_item_id)?;
    // Move only the inline table on its line. Neighboring text keeps its
    // baseline; following lines receive the margin through the host flow.
    layout.shift_inline_box(child_item_id, requested)?;
    layout.shift_lines_after_inline_box_exact(child_item_id, requested)
}

fn shift_nested_table_bottom_margin(
    layout: &mut Layout<PaintBrush>,
    child_item_id: u64,
    requested: f32,
) -> Option<(usize, f32)> {
    line_inline_box(layout, child_item_id)?;
    layout.shift_lines_after_inline_box_exact(child_item_id, requested)
}

fn nested_grid_cell_layout(
    context: &mut LayoutContext<PaintBrush>,
    fonts: &mut FontContext,
    block: &LayoutBlock<'_>,
    source_projection: &InlineText,
    source: &Source,
    element: usize,
    width: u32,
    border_width: u32,
    style: &Style,
    nested_items: &[InlineBox],
    item_indexes: &[usize],
    nested_elements: &[usize],
    nested_order_offsets: &[usize],
    nested_flow_boxes: &mut [Option<super::NestedFlowBox>],
    // Image and child order offsets use this fragment's coordinates before
    // generated pseudo replacements are removed.
    host_images: &[super::InlineImageBox],
    host_flow_items: &[InlineBox],
    host_flow_slots: &[(usize, usize)],
    host_raster_floats: &[super::NestedRasterFloat],
    host_negative_offsets: &[(u64, f32, usize)],
    leading_table_margins: &[(usize, f32)],
    trailing_table_margins: &[(usize, f32)],
    decorations: &[super::generated::DecorationRange<'_>],
    mut markers: Option<&mut [OutsideMarker]>,
    settings: Settings,
    styles: &[Style],
    user_rules: &crate::user_hyphenation::Rules,
) -> Option<(
    Layout<PaintBrush>,
    Vec<RubyOverlay>,
    InlineText,
    usize,
    Vec<super::NestedRasterPlacement>,
    Vec<super::NestedFlowPlacement>,
    f32,
)> {
    let cell_width = width.max(1);
    let indent = LineIndent::resolve_with_settings(style, border_width, cell_width, settings, 0);
    if nested_items.len() != item_indexes.len()
        || nested_items.len() != nested_elements.len()
        || nested_items.len() != nested_order_offsets.len()
        || nested_items.len() != nested_flow_boxes.len()
    {
        return None;
    }
    let generated_result =
        super::generated::Plan::from_joined_fragment(block, decorations.to_vec());
    let mut generated = match generated_result {
        Some(generated) => generated,
        None => {
            return None;
        }
    };
    let generated_margin_limit = (settings.text_height() as f32 / 2.0).max(1.0);
    if !generated.attach_generated_pseudo_boxes(
        context,
        fonts,
        block,
        source,
        cell_width,
        settings,
        generated_margin_limit,
        styles,
        user_rules,
    ) || !generated.attach_inline_box_edges(source, styles, cell_width, &settings)
    {
        return None;
    }
    let mut flow_items = host_flow_items.to_vec();
    flow_items.sort_by_key(|item| item.index);
    let mut block_breaks = Vec::with_capacity(flow_items.len());
    let mut block_break_slots = Vec::with_capacity(flow_items.len());
    let mut flow_id_map = std::collections::HashMap::with_capacity(flow_items.len());
    for (index, item) in flow_items.iter_mut().enumerate() {
        let old_id = item.id;
        let old_index = super::float_block_gap_index(old_id)?;
        let id = super::float_block_gap_id(index)?;
        block_breaks.push(item.index);
        block_break_slots.push(*host_flow_slots.get(old_index)?);
        flow_id_map.insert(old_id, id);
        item.id = id;
    }
    let atomic_anchors = nested_flow_boxes
        .iter()
        .filter_map(Option::as_ref)
        .map(|flow_box| (flow_box.element, flow_box.source_offset))
        .collect::<Vec<_>>();
    let host_range = 0..block.text.len();
    let candidates_result = super::text_float_candidates_in_host(
        block,
        source,
        styles,
        &block_breaks,
        &atomic_anchors,
        &host_range,
    );
    let candidates = candidates_result?;
    if !candidates.is_empty() {
        let indent_ranges_result = if block.generated.is_empty() {
            super::paragraph_indent_ranges(
                block,
                element,
                source,
                styles,
                border_width,
                cell_width,
                settings,
                style,
                indent,
                false,
            )
        } else {
            super::paragraph_indent_ranges_with_mapped_generated_text(
                block,
                element,
                source,
                styles,
                border_width,
                cell_width,
                settings,
                style,
                indent,
                false,
            )
        };
        let indent_ranges = indent_ranges_result?;
        let mut float_flow_gaps = std::collections::HashMap::<usize, Vec<(usize, u64, f32)>>::new();
        let mut leading_float_gaps = Vec::<(usize, usize, u64, f32)>::new();
        let mut host_negative_offsets_outside = Vec::new();
        for &(old_id, requested, offset) in host_negative_offsets {
            let mut owners = candidates.iter().enumerate().filter(|(_, candidate)| {
                candidate.authored.start <= offset && offset < candidate.authored.end
            });
            if let Some((candidate_index, candidate)) = owners.next() {
                if owners.next().is_some() || !candidate.floating {
                    return None;
                }
                float_flow_gaps.entry(candidate_index).or_default().push((
                    offset,
                    *flow_id_map.get(&old_id)?,
                    requested,
                ));
            } else {
                let mut following_floats = candidates.iter().filter(|candidate| {
                    candidate.floating
                        && candidate.authored.start >= offset
                        && block
                            .text
                            .get(offset..candidate.authored.start)
                            .is_some_and(|gap| gap.chars().all(char::is_whitespace))
                });
                if let Some(candidate) = following_floats.next()
                    && following_floats.next().is_none()
                {
                    leading_float_gaps.push((
                        candidate.element,
                        offset,
                        *flow_id_map.get(&old_id)?,
                        requested,
                    ));
                }
                host_negative_offsets_outside.push((old_id, requested, offset));
            }
        }
        let raster_floats = host_raster_floats
            .iter()
            .map(|image| {
                let mut image = *image;
                image.source_offset = source_projection
                    .layout_offset(image.source_offset, crate::flow_projection::Affinity::After)?;
                Some(image)
            })
            .collect::<Option<Vec<_>>>();
        let raster_floats = raster_floats?;
        let float_owned_image_count = host_images
            .iter()
            .filter(|image| {
                candidates.iter().any(|candidate| {
                    candidate.authored.start <= image.source_offset
                        && image.source_offset <= candidate.authored.end
                        && super::element_depth(source, candidate.element, image.element).is_some()
                })
            })
            .count();
        let plan_result = super::plan(
            context,
            fonts,
            block,
            source,
            styles,
            cell_width,
            settings,
            user_rules,
            super::MAX_CHAPTER_BOXES,
            &flow_items,
            &block_breaks,
            &block_break_slots,
            host_images,
            &raster_floats,
            Some(&generated),
            nested_flow_boxes,
            true,
        );
        let mut plan = plan_result?;
        if plan.float_anchors.is_empty()
            || plan.float_anchors.iter().any(|anchor| {
                !plan
                    .text
                    .boxes
                    .get(anchor.box_id)
                    .is_some_and(|child| child.floating)
            })
        {
            return None;
        }
        for (candidate_index, mut gaps) in float_flow_gaps {
            let candidate = candidates.get(candidate_index)?;
            let anchor = plan.float_anchors.iter().find(|anchor| {
                anchor.element == candidate.element && anchor.source_offset == candidate.text.start
            })?;
            gaps.sort_by_key(|(offset, _, _)| *offset);
            let gaps = gaps
                .into_iter()
                .map(|(offset, id, requested)| (id, requested, offset))
                .collect::<Vec<_>>();
            plan.text
                .boxes
                .get_mut(anchor.box_id)?
                .shift_float_flow_gaps(&gaps)?;
        }
        let mut float_event_gaps = Vec::with_capacity(leading_float_gaps.len());
        for (element, _source_offset, gap_id, requested) in leading_float_gaps {
            let anchor = plan.float_anchors.iter().find(|anchor| anchor.element == element)?;
            float_event_gaps.push((anchor.source_offset, gap_id, requested));
        }
        float_event_gaps.sort_by_key(|(source_offset, _, _)| *source_offset);
        let nested_box_base = plan.text.boxes.len();
        let direct_item_limit = super::MAX_CHAPTER_BOXES
            .checked_sub(plan.nested_items)?
            .checked_sub(float_owned_image_count)?;
        let mut nested_flow_placements = Vec::new();
        let mut direct_index = 0usize;
        for (index, slot) in nested_flow_boxes.iter_mut().enumerate() {
            if slot.is_none() {
                continue;
            }
            let mut item = nested_items.get(index)?.clone();
            let item_id = nested_box_base.checked_add(direct_index)?;
            item.id = u64::try_from(item_id).ok()?;
            item.index = *item_indexes.get(index)?;
            plan.attach_flow_items(&[item], direct_item_limit)?;
            nested_flow_placements.push(super::NestedFlowPlacement {
                child_index: index,
                host_range: None,
                item_id: u64::try_from(item_id).ok()?,
            });
            direct_index = direct_index.checked_add(1)?;
        }
        let negative_offsets = host_negative_offsets_outside
            .iter()
            .map(|&(old_id, requested, offset)| {
                Some((
                    *flow_id_map.get(&old_id)?,
                    requested,
                    plan.text
                        .layout_offset(offset, crate::flow_projection::Affinity::After)?,
                ))
            })
            .collect::<Option<Vec<_>>>()?;
        let current_raster_floats = raster_floats
            .iter()
            .copied()
            .filter(|image| !plan.owns_nested_raster(image.illustration))
            .map(|mut image| {
                image.source_offset = plan.text.layout_offset(
                    image.source_offset,
                    crate::flow_projection::Affinity::Before,
                )?;
                Some(image)
            })
            .collect::<Option<Vec<_>>>()?;
        let layout_result = super::layout_with_nested_text_floats(
            context,
            fonts,
            block,
            source,
            cell_width,
            settings,
            styles,
            user_rules,
            &mut plan,
            &current_raster_floats,
            indent,
            &indent_ranges,
            &float_event_gaps,
        );
        let (mut layout, mut ruby, mut raster_placements, _) = layout_result?;
        for &(id, requested, source_at) in &negative_offsets {
            let (anchor, offset) = layout.shift_lines_after_inline_box(id, requested)?;
            for overlay in &mut ruby {
                if overlay.line > anchor {
                    overlay.y += offset;
                    overlay.top += offset;
                    overlay.bottom += offset;
                }
            }
            for placement in raster_placements
                .iter_mut()
                .filter(|placement| {
                    placement.source_offset > source_at
                        && !float_event_gaps
                            .iter()
                            .any(|(gap_offset, _, _)| *gap_offset <= placement.source_offset)
                })
            {
                placement.outer_top += offset;
                placement.content_top += offset;
                placement.outer_bottom += offset;
            }
            for float in &plan.float_anchors {
                if float.source_offset > source_at
                    && !float_event_gaps
                        .iter()
                        .any(|(gap_offset, _, _)| *gap_offset <= float.source_offset)
                    && let Some(boxed) = plan.text.boxes.get_mut(float.box_id)
                {
                    boxed.y += offset;
                }
            }
        }
        for &(child_index, requested) in leading_table_margins {
            let item_id = nested_flow_placements
                .iter()
                .find(|placement| placement.child_index == child_index)?
                .item_id;
            let source_at = plan.text.layout_offset(
                *nested_order_offsets.get(child_index)?,
                crate::flow_projection::Affinity::After,
            )?;
            let (anchor, offset) = shift_nested_table_top_margin(&mut layout, item_id, requested)?;
            for overlay in &mut ruby {
                if overlay.line > anchor {
                    overlay.y += offset;
                    overlay.top += offset;
                    overlay.bottom += offset;
                }
            }
            for placement in raster_placements
                .iter_mut()
                .filter(|placement| placement.source_offset > source_at)
            {
                placement.outer_top += offset;
                placement.content_top += offset;
                placement.outer_bottom += offset;
            }
            for float in &plan.float_anchors {
                if float.source_offset > source_at
                    && let Some(boxed) = plan.text.boxes.get_mut(float.box_id)
                {
                    boxed.y += offset;
                }
            }
        }
        for &(child_index, requested) in trailing_table_margins {
            let item_id = nested_flow_placements
                .iter()
                .find(|placement| placement.child_index == child_index)?
                .item_id;
            let source_at = plan.text.layout_offset(
                *nested_order_offsets.get(child_index)?,
                crate::flow_projection::Affinity::After,
            )?;
            let (anchor, offset) =
                shift_nested_table_bottom_margin(&mut layout, item_id, requested)?;
            for overlay in &mut ruby {
                if overlay.line > anchor {
                    overlay.y += offset;
                    overlay.top += offset;
                    overlay.bottom += offset;
                }
            }
            for placement in raster_placements
                .iter_mut()
                .filter(|placement| placement.source_offset > source_at)
            {
                placement.outer_top += offset;
                placement.content_top += offset;
                placement.outer_bottom += offset;
            }
            for float in &plan.float_anchors {
                if float.source_offset > source_at
                    && let Some(boxed) = plan.text.boxes.get_mut(float.box_id)
                {
                    boxed.y += offset;
                }
            }
        }
        // The composed float contour can move nonfloating nested table boxes
        // relative to the initial no-float layout. Refresh their source-mapped
        // positions from the final host lines before returning the row map.
        for (index, line) in layout.lines().enumerate() {
            let _ = plan.text.source_spans_for_line(&line, index == 0);
        }
        for placement in &mut raster_placements {
            placement.source_offset = host_raster_floats
                .iter()
                .find(|image| image.illustration == placement.illustration)?
                .source_offset;
        }
        if let Some(markers) = markers.as_deref_mut() {
            for marker in markers {
                let float_anchor = plan.float_anchors.iter().find(|anchor| {
                    super::element_depth(source, anchor.element, marker.element).is_some()
                        && plan.text.boxes.get(anchor.box_id).is_some_and(|boxed| {
                            boxed.source.start <= marker.offset && marker.offset < boxed.source.end
                        })
                });
                if let Some(anchor) = float_anchor {
                    let boxed = plan.text.boxes.get(anchor.box_id)?;
                    let source_offset = marker.offset.checked_sub(boxed.source.start)?;
                    let layout_offset = if let Some(inner) = boxed.inner_inline_text.as_deref() {
                        inner.layout_offset(
                            source_offset,
                            crate::flow_projection::Affinity::Before,
                        )?
                    } else if boxed.layout.text_len() == boxed.source.len() {
                        source_offset
                    } else {
                        // Generated text changes the local byte positions. Do
                        // not guess a marker line if the float has no map for it.
                        return None;
                    };
                    let line = boxed
                        .layout
                        .lines()
                        .find(|line| {
                            let range = line.text_range();
                            range.start <= layout_offset && layout_offset < range.end
                        })
                        .or_else(|| {
                            boxed
                                .layout
                                .lines()
                                .find(|line| line.text_range().start >= layout_offset)
                        })
                        .or_else(|| boxed.layout.lines().last())?;
                    marker.baseline = Some(boxed.y + line.metrics().baseline);
                } else {
                    marker.offset = plan
                        .text
                        .layout_offset(marker.offset, crate::flow_projection::Affinity::Before)?;
                }
            }
        }
        let mut extent = layout.height();
        extent = extent.max(
            raster_placements
                .iter()
                .map(|placement| placement.outer_bottom)
                .fold(0.0_f32, f32::max),
        );
        for anchor in &plan.float_anchors {
            let boxed = plan.text.boxes.get(anchor.box_id)?;
            extent = extent.max(
                boxed.y
                    + boxed.content_height()
                    + anchor.spec.edges.inset(2) as f32
                    + anchor.spec.edges.margin[2] as f32,
            );
        }
        let mut nested_float_hosts = plan
            .nested_flow_placements
            .iter()
            .map(|(_, host_box, _)| *host_box)
            .collect::<Vec<_>>();
        nested_float_hosts.sort_unstable();
        nested_float_hosts.dedup();
        for host_box in nested_float_hosts {
            let boxed = plan.text.boxes.get_mut(host_box)?;
            let source_start = source_projection
                .visible_offset(boxed.source.start, crate::flow_projection::Affinity::Before)?;
            let inner = boxed.inner_inline_text.as_deref_mut()?;
            inner.rebase_source_map_through(source_projection)?;
            inner.localize_source_segments(source_start)?;
        }
        for boxed in &mut plan.text.boxes {
            let start = source_projection
                .visible_offset(boxed.source.start, crate::flow_projection::Affinity::Before)?;
            let end = source_projection
                .visible_offset(boxed.source.end, crate::flow_projection::Affinity::After)?;
            if start > end {
                return None;
            }
            boxed.source = start..end;
        }
        for (child_index, host_box, item_id) in &plan.nested_flow_placements {
            let host_range = plan.text.boxes.get(*host_box)?.source.clone();
            nested_flow_placements.push(super::NestedFlowPlacement {
                child_index: *child_index,
                host_range: Some(host_range),
                item_id: *item_id,
            });
        }
        plan.text.rebase_source_map_through(source_projection)?;
        return Some((
            layout,
            ruby,
            plan.text,
            nested_box_base,
            raster_placements,
            nested_flow_placements,
            extent,
        ));
    }
    let row = element;
    let indent_basis_width = border_width;
    let range = 0..block.text.len();
    if source_projection.text.len() != block.text.len() {
        return None;
    }
    let cell_text = source_projection.text.as_str();
    let cell_backgrounds = cell_text_backgrounds(block, &range);
    let mut child = block
        .text_fragment(row, cell_text, slice_runs(block, &range, 0))
        .with_joined_ruby(cell_ruby(block, &range)?)
        .with_text_backgrounds(cell_backgrounds.clone());
    child.generated = block.generated;
    child.first_letter = cell_first_letter(block, &range)?;

    let mut flow_items = host_flow_items.to_vec();
    flow_items.sort_by_key(|item| item.index);
    let mut block_breaks = Vec::with_capacity(flow_items.len());
    let mut block_break_slots = Vec::with_capacity(flow_items.len());
    let mut flow_id_map = std::collections::HashMap::with_capacity(flow_items.len());
    for (index, item) in flow_items.iter_mut().enumerate() {
        let old_id = item.id;
        let old_index = super::float_block_gap_index(old_id)?;
        let id = super::float_block_gap_id(index)?;
        block_breaks.push(item.index);
        block_break_slots.push(*host_flow_slots.get(old_index)?);
        flow_id_map.insert(old_id, id);
        item.id = id;
    }
    let negative_offsets = host_negative_offsets
        .iter()
        .map(|&(old_id, requested, offset)| Some((*flow_id_map.get(&old_id)?, requested, offset)))
        .collect::<Option<Vec<_>>>()?;
    let cell_flow = CellFlow {
        breaks: block_breaks.clone(),
        slots: block_break_slots.clone(),
        items: flow_items.clone(),
        negative_offsets,
        outer_vertical_edges: [0.0; 2],
    };
    let raster_floats = host_raster_floats
        .iter()
        .map(|image| {
            let mut image = *image;
            image.source_offset = source_projection
                .layout_offset(image.source_offset, crate::flow_projection::Affinity::After)?;
            Some(image)
        })
        .collect::<Option<Vec<_>>>()?;
    let plan_result = super::plan(
        context,
        fonts,
        &child,
        source,
        styles,
        cell_width,
        settings,
        user_rules,
        super::MAX_CHAPTER_BOXES,
        &flow_items,
        &block_breaks,
        &block_break_slots,
        host_images,
        &raster_floats,
        Some(&generated),
        nested_flow_boxes,
        true,
    );
    let mut plan = plan_result?;
    if plan.float_anchors.iter().any(|anchor| {
        !plan
            .text
            .boxes
            .get(anchor.box_id)
            .is_some_and(|boxed| boxed.floating)
    }) {
        return None;
    }

    let nested_box_base = plan.text.boxes.len();
    let direct_item_limit = super::MAX_CHAPTER_BOXES.checked_sub(plan.nested_items)?;
    let mut nested_flow_placements = Vec::new();
    let mut direct_index = 0usize;
    for (index, slot) in nested_flow_boxes.iter_mut().enumerate() {
        if slot.is_none() {
            continue;
        }
        let mut item = nested_items.get(index)?.clone();
        let item_id = nested_box_base.checked_add(direct_index)?;
        item.id = u64::try_from(item_id).ok()?;
        item.index = *nested_order_offsets.get(index)?;
        plan.attach_flow_items(&[item], direct_item_limit)?;
        nested_flow_placements.push(super::NestedFlowPlacement {
            child_index: index,
            host_range: None,
            item_id: u64::try_from(item_id).ok()?,
        });
        direct_index = direct_index.checked_add(1)?;
    }

    let generated_runs = std::mem::take(&mut plan.typography);
    let projected_ruby = super::projected_ruby(&child, &plan.text)?;
    let mut host = child
        .text_fragment(row, &plan.text.text, std::mem::take(&mut plan.runs))
        .with_joined_ruby(projected_ruby);
    host.generated = &generated_runs;
    host.text_backgrounds = projected_cell_text_backgrounds(&cell_backgrounds, &plan.text);
    let alignment_ranges = if matches!(
        settings.alignment,
        crate::TextAlignment::Publisher | crate::TextAlignment::FootnoteJustify
    ) {
        super::paragraph_alignment_ranges(&host, row, source, styles)
    } else {
        Vec::new()
    };
    let indent_ranges = if host.generated.is_empty() {
        super::paragraph_indent_ranges(
            &host,
            row,
            source,
            styles,
            indent_basis_width,
            cell_width,
            settings,
            style,
            indent,
            false,
        )
    } else {
        super::paragraph_indent_ranges_with_mapped_generated_text(
            &host,
            row,
            source,
            styles,
            indent_basis_width,
            cell_width,
            settings,
            style,
            indent,
            false,
        )
    };
    let indent_ranges = indent_ranges?;
    let mut items = plan.items.clone();
    let mut raster_anchor_ids = vec![None; raster_floats.len()];
    let mut events = Vec::with_capacity(plan.float_anchors.len() + raster_floats.len());
    for (index, anchor) in plan.float_anchors.iter().enumerate() {
        events.push((anchor.source_offset, anchor.element, true, index));
    }
    for (index, image) in raster_floats.iter().enumerate() {
        if plan.owns_nested_raster(image.illustration) {
            continue;
        }
        let id = super::float_image_anchor_id(index)?;
        raster_anchor_ids[index] = Some(id);
        items.push(InlineBox {
            id,
            index: plan.text.layout_offset(
                image.source_offset,
                crate::flow_projection::Affinity::Before,
            )?,
            kind: InlineBoxKind::InFlow,
            width: 0.0,
            height: 0.0,
            baseline: Some(0.0),
            vertical_align: VerticalAlign::BASELINE,
        });
        events.push((image.source_offset, image.element, false, index));
    }
    items.sort_by_key(|item| item.index);
    events.sort_by_key(|&(offset, element, is_text, index)| (offset, element, is_text, index));
    let mut float_flow = crate::float_layout::Flow::default();
    let mut raster_placements = Vec::new();
    for &(_, _, is_text, index) in &events {
        let preview = layout_with_images_and_alignment_and_indent_ranges(
            context,
            fonts,
            &host,
            cell_width,
            settings,
            styles,
            &items,
            indent,
            user_rules,
            float_flow.contour(0.0, cell_width, settings.font_size * 4.0),
            &alignment_ranges,
            &indent_ranges,
        )
        .0;
        let item_id = if is_text {
            plan.float_anchors.get(index)?.item_id
        } else {
            raster_anchor_ids.get(index).copied().flatten()?
        };
        let line_y = preview
            .lines()
            .find(|line| {
                line.items().any(|item| {
                    matches!(item, PositionedLayoutItem::InlineBox(item) if item.id == item_id)
                })
            })
            .map(|line| line.metrics().content_block_min_coord)
            .or_else(|| (!is_text && host.text.is_empty()).then_some(0.0))?;
        let (spec, clear) = if is_text {
            let anchor = plan.float_anchors.get(index)?;
            (anchor.spec, anchor.clear)
        } else {
            let image = raster_floats.get(index)?;
            (image.spec, image.clear)
        };
        let (outer_left, outer_top) = float_flow.place(spec, clear, cell_width, line_y);
        let content_left = spec.edges.content_left(outer_left);
        let content_top = outer_top + spec.edges.margin[0] as f32 + spec.edges.inset(0) as f32;
        let outer_bottom = if is_text {
            let anchor = plan.float_anchors.get(index)?;
            let boxed = plan.text.boxes.get_mut(anchor.box_id)?;
            let bottom = content_top
                + boxed.content_height()
                + spec.edges.inset(2) as f32
                + spec.edges.margin[2] as f32;
            boxed.set_float_position(content_left as f32, content_top);
            bottom
        } else {
            let image = raster_floats.get(index)?;
            let bottom = content_top
                + image.display.1 as f32
                + spec.edges.inset(2) as f32
                + spec.edges.margin[2] as f32;
            raster_placements.push(super::NestedRasterPlacement {
                illustration: image.illustration,
                source_offset: image.source_offset,
                anchor_id: raster_anchor_ids.get(index).copied().flatten()?,
                display: image.display,
                spec,
                outer_left: outer_left as i32,
                outer_top,
                content_left: content_left as i32,
                content_top,
                outer_bottom: bottom,
            });
            bottom
        };
        float_flow
            .record(spec, outer_left, outer_top, outer_bottom)
            .ok()?;
    }
    let (mut layout, mut ruby) = layout_with_images_and_alignment_and_indent_ranges(
        context,
        fonts,
        &host,
        cell_width,
        settings,
        styles,
        &items,
        indent,
        user_rules,
        float_flow.contour(0.0, cell_width, settings.font_size * 4.0),
        &alignment_ranges,
        &indent_ranges,
    );
    let mut extent = float_flow.finish(0.0).max(layout.height());
    if !cell_flow.negative_offsets.is_empty() {
        let gaps_outside_boxes = cell_flow.negative_offsets.iter().all(|&(_, _, gap)| {
            plan.text
                .boxes
                .iter()
                .all(|boxed| gap < boxed.source.start || gap > boxed.source.end)
        });
        let floats_follow_gaps = cell_flow
            .negative_offsets
            .iter()
            .all(|&(_, _, gap)| events.iter().all(|&(offset, _, _, _)| offset > gap));
        if !gaps_outside_boxes || !floats_follow_gaps {
            return None;
        }
        for &(id, requested, source_offset) in &cell_flow.negative_offsets {
            let (anchor, offset) = layout.shift_lines_after_inline_box(id, requested)?;
            for overlay in &mut ruby {
                if overlay.line > anchor {
                    overlay.y += offset;
                    overlay.top += offset;
                    overlay.bottom += offset;
                }
            }
            for float in plan
                .float_anchors
                .iter()
                .filter(|float| float.source_offset > source_offset)
            {
                plan.text.boxes.get_mut(float.box_id)?.y += offset;
            }
            for placement in raster_placements
                .iter_mut()
                .filter(|placement| placement.source_offset > source_offset)
            {
                placement.outer_top += offset;
                placement.content_top += offset;
                placement.outer_bottom += offset;
            }
            extent = (extent + offset).max(0.0);
        }
    }
    for &(child_index, requested) in leading_table_margins {
        let item_id = nested_flow_placements
            .iter()
            .find(|placement| placement.child_index == child_index)?
            .item_id;
        let source_at = plan.text.layout_offset(
            *nested_order_offsets.get(child_index)?,
            crate::flow_projection::Affinity::After,
        )?;
        let (anchor, offset) = shift_nested_table_top_margin(&mut layout, item_id, requested)?;
        for overlay in &mut ruby {
            if overlay.line > anchor {
                overlay.y += offset;
                overlay.top += offset;
                overlay.bottom += offset;
            }
        }
        for float in plan
            .float_anchors
            .iter()
            .filter(|float| float.source_offset > source_at)
        {
            plan.text.boxes.get_mut(float.box_id)?.y += offset;
        }
        for placement in raster_placements
            .iter_mut()
            .filter(|placement| placement.source_offset > source_at)
        {
            placement.outer_top += offset;
            placement.content_top += offset;
            placement.outer_bottom += offset;
        }
        extent = (extent + offset).max(0.0);
    }
    for &(child_index, requested) in trailing_table_margins {
        let item_id = nested_flow_placements
            .iter()
            .find(|placement| placement.child_index == child_index)?
            .item_id;
        let source_at = plan.text.layout_offset(
            *nested_order_offsets.get(child_index)?,
            crate::flow_projection::Affinity::After,
        )?;
        let (anchor, offset) = shift_nested_table_bottom_margin(&mut layout, item_id, requested)?;
        for overlay in &mut ruby {
            if overlay.line > anchor {
                overlay.y += offset;
                overlay.top += offset;
                overlay.bottom += offset;
            }
        }
        for float in plan
            .float_anchors
            .iter()
            .filter(|float| float.source_offset > source_at)
        {
            plan.text.boxes.get_mut(float.box_id)?.y += offset;
        }
        for placement in raster_placements
            .iter_mut()
            .filter(|placement| placement.source_offset > source_at)
        {
            placement.outer_top += offset;
            placement.content_top += offset;
            placement.outer_bottom += offset;
        }
        extent = (extent + offset).max(0.0);
    }
    if !raster_placements.is_empty() {
        extent = extent.max(
            raster_placements
                .iter()
                .map(|placement| placement.outer_bottom)
                .fold(0.0_f32, f32::max),
        );
        for placement in &mut raster_placements {
            placement.source_offset = host_raster_floats
                .iter()
                .find(|image| image.illustration == placement.illustration)?
                .source_offset;
        }
    }
    let mut nested_float_hosts = plan
        .nested_flow_placements
        .iter()
        .map(|(_, host_box, _)| *host_box)
        .collect::<Vec<_>>();
    nested_float_hosts.sort_unstable();
    nested_float_hosts.dedup();
    for host_box in nested_float_hosts {
        let boxed = plan.text.boxes.get_mut(host_box)?;
        let source_start = source_projection
            .visible_offset(boxed.source.start, crate::flow_projection::Affinity::Before)?;
        let inner = boxed.inner_inline_text.as_deref_mut()?;
        inner.rebase_source_map_through(source_projection)?;
        inner.localize_source_segments(source_start)?;
    }
    for boxed in &mut plan.text.boxes {
        let start = source_projection
            .visible_offset(boxed.source.start, crate::flow_projection::Affinity::Before)?;
        let end = source_projection
            .visible_offset(boxed.source.end, crate::flow_projection::Affinity::After)?;
        if start > end {
            return None;
        }
        boxed.source = start..end;
    }
    for (child_index, host_box, item_id) in &plan.nested_flow_placements {
        let host_range = plan.text.boxes.get(*host_box)?.source.clone();
        nested_flow_placements.push(super::NestedFlowPlacement {
            child_index: *child_index,
            host_range: Some(host_range),
            item_id: *item_id,
        });
    }
    plan.text.rebase_source_map_through(source_projection)?;
    Some((
        layout,
        ruby,
        plan.text,
        nested_box_base,
        raster_placements,
        nested_flow_placements,
        extent,
    ))
}

struct CellFlow {
    breaks: Vec<usize>,
    slots: Vec<(usize, usize)>,
    items: Vec<InlineBox>,
    negative_offsets: Vec<(u64, f32, usize)>,
    outer_vertical_edges: [f32; 2],
}

fn compensate_negative_cell_indent(
    style: &Style,
    padding: &mut [f32; 4],
    cell_width: u32,
    rtl: bool,
    settings: Settings,
) {
    let indent = style
        .text_indent
        .box_pixels_with_settings(cell_width, &settings);
    if indent >= 0.0 || !indent.is_finite() {
        return;
    }
    let side = if rtl { 1 } else { 3 };
    padding[side] = (padding[side] + indent).max(0.0);
}

fn raster_floats_follow_negative_gaps(
    flow: &CellFlow,
    placements: &[super::NestedRasterPlacement],
    float_count: usize,
) -> bool {
    placements.len() == float_count
        && flow.negative_offsets.iter().all(|&(_, _, gap)| {
            placements
                .iter()
                .all(|placement| placement.source_offset > gap)
        })
}

fn cell_text_backgrounds(
    block: &LayoutBlock<'_>,
    range: &Range<usize>,
) -> Vec<crate::flow_view::TextBackground> {
    block
        .text_backgrounds
        .iter()
        .filter_map(|background| {
            let bytes = super::intersection(&background.bytes, range)?;
            Some(crate::flow_view::TextBackground {
                bytes: bytes.start - range.start..bytes.end - range.start,
                gray: background.gray,
            })
        })
        .collect()
}

fn cell_has_generated_content(
    block: &LayoutBlock<'_>,
    source: &Source,
    cell_owner: usize,
    range: &Range<usize>,
    styles: &[Style],
    joined_decorations: &[super::generated::DecorationRange<'_>],
) -> bool {
    if block
        .generated
        .iter()
        .any(|run| super::intersection(&run.bytes, range).is_some())
        || block.pseudo_edges.iter().any(|edge| {
            range.start <= edge.at
                && edge.at <= range.end
                && super::element_depth(source, cell_owner, edge.host).is_some()
        })
        || joined_decorations.iter().any(|decoration| {
            super::element_depth(source, cell_owner, decoration.host).is_some()
                && if decoration.range.is_empty() {
                    range.start <= decoration.range.start && decoration.range.start <= range.end
                } else {
                    super::intersection(&decoration.range, range).is_some()
                }
        })
        || styles
            .get(cell_owner)
            .is_some_and(|style| style.generated.is_some())
    {
        return true;
    }
    for run in block.styled_text.iter() {
        if super::intersection(&run.bytes, range).is_none() {
            continue;
        }
        let mut owner = run.element;
        while owner != cell_owner {
            let Some(style) = styles.get(owner) else {
                return true;
            };
            if style.generated.is_some() {
                return true;
            }
            let Some(parent) = source
                .elements
                .get(owner)
                .and_then(|element| element.parent)
            else {
                return true;
            };
            owner = parent;
        }
    }
    false
}

fn cell_block_background_decorations(
    block: &LayoutBlock<'_>,
    source: &Source,
    cell_owner: usize,
    range: &Range<usize>,
    width: u32,
    settings: Settings,
    styles: &[Style],
) -> Vec<super::InlineDecoration> {
    let mut ranges = BTreeMap::<usize, Vec<Range<usize>>>::new();
    for run in block.styled_text.iter() {
        let Some(bytes) = super::intersection(&run.bytes, range) else {
            continue;
        };
        if block.text.get(bytes.clone()).is_none() {
            continue;
        }
        let mut owner = run.element;
        while owner != cell_owner {
            let Some(style) = styles.get(owner) else {
                break;
            };
            if matches!(
                style.display,
                Display::Block | Display::RunIn | Display::LegacyListItem | Display::ListItem
            ) && style.flow.painted
                && (style.background.is_some() || style.borders.is_some())
            {
                ranges
                    .entry(owner)
                    .or_default()
                    .push(bytes.start - range.start..bytes.end - range.start);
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
    }

    let mut decorations = Vec::new();
    for (owner, mut ranges) in ranges {
        let Some(style) = styles.get(owner) else {
            continue;
        };
        let margin_pixels = |margin| match margin {
            BoxMargin::Auto => 0.0,
            BoxMargin::Length(length) => length.box_pixels_with_settings(width, &settings),
        };
        let left_margin = margin_pixels(style.horizontal_margin[0]);
        let right_margin = margin_pixels(style.horizontal_margin[1]);
        let left_padding = style.padding[0].box_pixels_with_settings(width, &settings);
        let right_padding = style.padding[1].box_pixels_with_settings(width, &settings);
        let top_padding = style.vertical_padding[0].box_pixels_with_settings(width, &settings);
        let bottom_padding = style.vertical_padding[1].box_pixels_with_settings(width, &settings);
        let border = style
            .borders
            .as_ref()
            .map(|edges| edges.map(|edge| Stroke::read_with_settings(edge, &settings)))
            .unwrap_or_default();
        if !left_margin.is_finite()
            || !right_margin.is_finite()
            || !left_padding.is_finite()
            || !right_padding.is_finite()
            || !top_padding.is_finite()
            || !bottom_padding.is_finite()
            || left_margin.abs() > width as f32
            || right_margin.abs() > width as f32
            || left_padding < 0.0
            || right_padding < 0.0
            || top_padding < 0.0
            || bottom_padding < 0.0
        {
            continue;
        }
        ranges.sort_unstable_by_key(|bytes| (bytes.start, bytes.end));
        let mut merged: Vec<Range<usize>> = Vec::with_capacity(ranges.len());
        for bytes in ranges {
            if let Some(previous) = merged.last_mut()
                && bytes.start <= previous.end
            {
                previous.end = previous.end.max(bytes.end);
            } else {
                merged.push(bytes);
            }
        }
        for bytes in merged {
            decorations.push(super::InlineDecoration {
                source: 0..0,
                layout: Some(bytes),
                full_width: true,
                outer_box: false,
                rtl: style.direction == parley::BaseDirection::Rtl,
                border,
                padding: [top_padding, right_padding, bottom_padding, left_padding],
                margin: [0.0, right_margin, 0.0, left_margin],
                gray: style.background,
                image_offsets: Vec::new(),
                child_boxes: Vec::new(),
                start_spacer: u64::MAX,
                end_spacer: u64::MAX,
            });
        }
    }
    decorations
}

fn projected_cell_text_backgrounds(
    backgrounds: &[crate::flow_view::TextBackground],
    projected: &InlineText,
) -> Vec<crate::flow_view::TextBackground> {
    let mut result = Vec::new();
    for background in backgrounds {
        result.extend(projected.layout_spans(&background.bytes).map(|bytes| {
            crate::flow_view::TextBackground {
                bytes,
                gray: background.gray,
            }
        }));
    }
    result
}

fn cell_flow(
    table: &Table,
    cell: Cell,
    range: &Range<usize>,
    margins: Option<&[crate::block_margins::Space]>,
    margin_slots: Option<&[usize]>,
    normal_gap: f32,
    settings: Settings,
    source: &Source,
    styles: &[Style],
    host_style: &Style,
    width: u32,
) -> Option<CellFlow> {
    let mut flow = CellFlow {
        breaks: Vec::new(),
        slots: Vec::new(),
        items: Vec::new(),
        negative_offsets: Vec::new(),
        outer_vertical_edges: [0.0; 2],
    };
    let boundaries = table
        .flow_breaks
        .iter()
        .filter(|boundary| boundary.cell == cell)
        .collect::<Vec<_>>();
    let cell_blocks = source
        .blocks
        .iter()
        .enumerate()
        .filter(|(_, block)| {
            block.table_cell == Some(cell)
                && styles
                    .get(block.element)
                    .is_some_and(|style| !style.flow.suppressed)
        })
        .map(|(index, _)| index)
        .collect::<Vec<_>>();
    let first_block = cell_blocks
        .first()
        .copied()
        .or_else(|| boundaries.first().map(|boundary| boundary.previous_block));
    let last_block = cell_blocks
        .last()
        .copied()
        .or_else(|| boundaries.last().map(|boundary| boundary.next_block));

    if let (Some(first), Some(last)) = (first_block, last_block) {
        let Some((first_top, _)) =
            super::cell_block_vertical_edges(first, source, styles, host_style, width, settings)
        else {
            return None;
        };
        let Some((_, last_bottom)) =
            super::cell_block_vertical_edges(last, source, styles, host_style, width, settings)
        else {
            return None;
        };
        flow.outer_vertical_edges = [first_top, last_bottom];
    }
    for boundary in boundaries {
        if boundary.offset < range.start
            || boundary.offset >= range.end
            || flow.breaks.len() >= super::MAX_FLOAT_BLOCK_GAPS
        {
            return None;
        }
        let previous = margins
            .zip(margin_slots)
            .and_then(|(margins, slots)| margins.get(*slots.get(boundary.previous_block)?));
        let next = margins
            .zip(margin_slots)
            .and_then(|(margins, slots)| margins.get(*slots.get(boundary.next_block)?));
        let collapsed_gap = match (previous, next) {
            (Some(previous), Some(next)) if previous.suppress_gap_after || next.before != 0.0 => {
                next.before
            }
            _ => normal_gap,
        };
        let Some((_, previous_bottom)) = super::cell_block_vertical_edges(
            boundary.previous_block,
            source,
            styles,
            host_style,
            width,
            settings,
        ) else {
            return None;
        };
        let Some((next_top, _)) = super::cell_block_vertical_edges(
            boundary.next_block,
            source,
            styles,
            host_style,
            width,
            settings,
        ) else {
            return None;
        };
        let gap = collapsed_gap + previous_bottom + next_top;
        if !gap.is_finite() || gap.abs() > settings.text_height() as f32 {
            return None;
        }
        let Some(index) = boundary.offset.checked_sub(range.start) else {
            return None;
        };
        let Some(id) = super::float_block_gap_id(flow.breaks.len()) else {
            return None;
        };
        flow.breaks.push(index);
        flow.slots
            .push((boundary.previous_block, boundary.next_block));
        if gap < 0.0 {
            flow.negative_offsets.push((id, gap, index));
        }
        flow.items.push(InlineBox {
            id,
            index,
            kind: InlineBoxKind::InFlow,
            width: 0.0,
            height: gap.max(0.0),
            baseline: Some(0.0),
            vertical_align: VerticalAlign::BASELINE,
        });
    }
    flow.negative_offsets
        .sort_unstable_by_key(|&(_, _, offset)| offset);
    Some(flow)
}

struct GroupedInlineBlockRow {
    row: usize,
    /// Projected text retains canonical byte length so cell child positions
    /// remain aligned with source ranges.
    text: String,
}

fn grouped_inline_block_row(
    table: &Table,
    cell_owner: usize,
    cell: Cell,
    range: &Range<usize>,
    block: &LayoutBlock<'_>,
    source: &Source,
    styles: &[Style],
) -> Option<Option<GroupedInlineBlockRow>> {
    let mut members: Vec<_> = table
        .inline_blocks
        .iter()
        .filter(|member| {
            member.cell == cell
                && range.start <= member.range.start
                && member.range.end <= range.end
        })
        .collect();
    if members.len() < 2 {
        return Some(None);
    }
    members.sort_by_key(|member| member.range.start);
    let row = members.first()?.row;
    let mut projected_text = block.text.get(range.clone())?.to_owned();
    let mut supported_gap = |gap: Range<usize>| -> Option<bool> {
        let mut block_ranges = Vec::<(usize, Range<usize>)>::new();
        for run in slice_runs(block, &gap, 0) {
            let block_owner =
                grouped_flow_block_owner(run.element, row, cell_owner, source, styles);
            let run_style = styles.get(run.element)?;
            let local = gap.start + run.bytes.start..gap.start + run.bytes.end;
            let run_text = block.text.get(local.clone())?;
            let block_owner = match block_owner {
                Some(owner) => owner,
                None if matches!(
                    run_style.white_space,
                    crate::book_style::WhiteSpace::Normal | crate::book_style::WhiteSpace::NoWrap
                ) && run_text.chars().all(|character| {
                    matches!(character, ' ' | '\t' | '\n' | '\r' | '\u{000c}')
                }) =>
                {
                    // Collapsible spacing can be attributed to the following
                    // inline-block by the source mapper. It remains ordinary
                    // inline flow between grouped siblings.
                    continue;
                }
                None => return None,
            };
            if run_style.white_space == crate::book_style::WhiteSpace::PreLine {
                match block_owner {
                    Some(owner) => {
                        if styles.get(owner)?.white_space != crate::book_style::WhiteSpace::PreLine
                        {
                            return Some(false);
                        }
                    }
                    None => {
                        if !super::raw_whitespace::pre_line_identity(run_text) {
                            return Some(false);
                        }
                    }
                }
            }
            let Some(owner) = block_owner else {
                continue;
            };
            let bytes = gap.start + run.bytes.start..gap.start + run.bytes.end;
            if let Some((_, range)) = block_ranges
                .iter_mut()
                .find(|(element, _)| *element == owner)
            {
                range.start = range.start.min(bytes.start);
                range.end = range.end.max(bytes.end);
            } else {
                block_ranges.push((owner, bytes));
            }
        }
        for (owner, owner_range) in block_ranges {
            let starts_block = owner_range.start == gap.start
                || block
                    .text
                    .as_bytes()
                    .get(owner_range.start.saturating_sub(1))
                    == Some(&b'\n');
            let ends_block = owner_range.end == gap.end
                || block.text.as_bytes().get(owner_range.end) == Some(&b'\n');
            if !starts_block || !ends_block {
                return Some(false);
            }
            if styles.get(owner)?.white_space != crate::book_style::WhiteSpace::PreLine {
                continue;
            }
            if slice_runs(block, &owner_range, 0).iter().any(|run| {
                styles
                    .get(run.element)
                    .is_none_or(|style| style.white_space != crate::book_style::WhiteSpace::PreLine)
            }) {
                return Some(false);
            }
            let display = pre_line_cell_range(block, &owner_range)?;
            if display.len() != owner_range.len() {
                return Some(false);
            }
            let local = owner_range.start - range.start..owner_range.end - range.start;
            if projected_text.get(local.clone())?.len() != display.len() {
                return Some(false);
            }
            projected_text.replace_range(local, &display);
        }
        Some(true)
    };
    let mut cursor = range.start;
    for (index, member) in members.iter().enumerate() {
        if member.row != row
            || index > 0 && members[index - 1].element == member.element
            || member.range.start < cursor
            || member.range.is_empty()
        {
            return None;
        }
        let gap = cursor..member.range.start;
        if !supported_gap(gap.clone()).unwrap_or(false) {
            return None;
        }
        cursor = member.range.end;
    }
    let gap = cursor..range.end;
    if !supported_gap(gap.clone()).unwrap_or(false) {
        return None;
    }
    Some(Some(GroupedInlineBlockRow {
        row,
        text: projected_text,
    }))
}

fn pre_line_cell_range(block: &LayoutBlock<'_>, range: &Range<usize>) -> Option<String> {
    let canonical = block.text.get(range.clone())?;
    let Some(snapshot) = block.raw_whitespace.as_ref() else {
        return super::raw_whitespace::pre_line_identity(canonical).then(|| canonical.to_owned());
    };
    let bound = snapshot.bind(block.text)?;
    let raw_start = bound.canonical_to_raw(range.start, crate::flow_projection::Affinity::After)?;
    let raw_end = bound.canonical_to_raw(range.end, crate::flow_projection::Affinity::Before)?;
    if raw_start > raw_end {
        return None;
    }
    let raw = bound.raw().get(raw_start..raw_end)?;
    let hard_breaks = bound
        .hard_breaks()
        .iter()
        .filter_map(|&at| (raw_start <= at && at < raw_end).then(|| at - raw_start))
        .collect::<Vec<_>>();
    let projection =
        crate::source::pre_line_projection::PreLineProjection::build(raw, &hard_breaks)?;
    let display = projection.text();
    if !pre_line_projection_matches(canonical, display) {
        return None;
    }
    let raw_styles = bound
        .style_runs()
        .iter()
        .filter_map(|run| {
            let start = run.raw.start.max(raw_start);
            let end = run.raw.end.min(raw_end);
            (start < end).then_some(crate::source::raw_whitespace::RawStyleRun {
                raw: start - raw_start..end - raw_start,
                element: run.element,
            })
        })
        .collect::<Vec<_>>();
    let projected_styles = projection.style_spans(&raw_styles)?;
    let canonical_styles = canonical_cell_style_spans(block, range);
    if projected_styles != canonical_styles {
        return None;
    }
    Some(display.to_owned())
}

fn canonical_cell_style_spans(
    block: &LayoutBlock<'_>,
    range: &Range<usize>,
) -> Vec<(Range<usize>, usize)> {
    let mut result: Vec<(Range<usize>, usize)> = Vec::new();
    for run in slice_runs(block, range, 0) {
        if let Some((previous, element)) = result.last_mut()
            && *element == run.element
            && previous.end == run.bytes.start
        {
            previous.end = run.bytes.end;
        } else {
            result.push((run.bytes, run.element));
        }
    }
    result
}

fn pre_line_projection_matches(canonical: &str, display: &str) -> bool {
    if canonical.len() != display.len() {
        return false;
    }
    let mut source = canonical.char_indices();
    let mut projected = display.char_indices();
    loop {
        match (source.next(), projected.next()) {
            (None, None) => return true,
            (Some((source_at, source_char)), Some((display_at, display_char))) => {
                if source_at != display_at
                    || source_char.len_utf8() != display_char.len_utf8()
                    || (source_char != display_char
                        && !(source_char.is_whitespace() && display_char.is_whitespace()))
                {
                    return false;
                }
            }
            _ => return false,
        }
    }
}

fn grouped_flow_block_owner(
    element: usize,
    row: usize,
    cell_owner: usize,
    source: &Source,
    styles: &[Style],
) -> Option<Option<usize>> {
    let host = styles.get(row)?;
    styles.get(cell_owner)?;
    let mut owner = element;
    let mut block = None;
    while owner != row {
        let style = styles.get(owner)?;
        match style.display {
            Display::Inline => {}
            Display::Block | Display::RunIn
                if super::simple_mixed_table_cell_block_flow(style, host, true) =>
            {
                // Walk from the text leaf outward, so the last matching
                // owner gives the full paragraph span for boundary checks.
                block = Some(owner);
            }
            Display::LegacyListItem | Display::ListItem
                if super::simple_mixed_table_cell_list_item_flow(style, host, true) =>
            {
                block = Some(owner);
            }
            _ => return None,
        }
        owner = source.elements.get(owner)?.parent?;
    }
    Some(block)
}

fn generated_runs_for_cell<'a>(
    source_runs: &[crate::book_style::pseudo::Run<'a>],
    cell_range: &Range<usize>,
) -> Vec<crate::book_style::pseudo::Run<'a>> {
    source_runs
        .iter()
        .filter_map(|run| {
            let bytes = super::intersection(&run.bytes, cell_range)?;
            Some(crate::book_style::pseudo::Run {
                bytes: bytes.start - cell_range.start..bytes.end - cell_range.start,
                style: run.style,
                host: run.host,
            })
        })
        .collect()
}

fn generated_edges_for_cell(
    edges: &[crate::book_style::pseudo::Edge],
    text: &str,
    canonical_text: &str,
    source: &Source,
    owner: usize,
    range: &Range<usize>,
) -> Option<Vec<crate::book_style::pseudo::Edge>> {
    let owned_edges: Vec<_> = edges
        .iter()
        .filter(|edge| super::element_depth(source, owner, edge.host).is_some())
        .collect();
    if owned_edges.is_empty() {
        return Some(Vec::new());
    }

    // Pseudo edges are stored in canonical block coordinates. A table-cell
    // fragment can rebase them only when its source slice remains identity
    // mapped, even when the surrounding block also contains other cells.
    if range.start > range.end
        || range.end > canonical_text.len()
        || !canonical_text.is_char_boundary(range.start)
        || !canonical_text.is_char_boundary(range.end)
        || (text != canonical_text && canonical_text.get(range.clone()) != Some(text))
    {
        return None;
    }

    Some(
        owned_edges
            .into_iter()
            .filter(|edge| range.start <= edge.at && edge.at <= range.end)
            .map(|edge| crate::book_style::pseudo::Edge {
                at: edge.at - range.start,
                host: edge.host,
                side: edge.side,
            })
            .collect(),
    )
}

fn generated_decorations_for_cell<'a>(
    decorations: &[super::generated::DecorationRange<'a>],
    source: &Source,
    owner: usize,
    range: &Range<usize>,
) -> Option<Vec<super::generated::DecorationRange<'a>>> {
    let mut result = Vec::new();
    for decoration in decorations
        .iter()
        .filter(|decoration| super::element_depth(source, owner, decoration.host).is_some())
    {
        let inside = if decoration.range.is_empty() {
            range.start <= decoration.range.start && decoration.range.start <= range.end
        } else {
            range.start <= decoration.range.start && decoration.range.end <= range.end
        };
        if !inside {
            if decoration.range.is_empty()
                || decoration.range.end <= range.start
                || range.end <= decoration.range.start
            {
                continue;
            }
            // A detached generated box cannot be split across table cells.
            return None;
        }
        let source_at = decoration.source_at.checked_sub(range.start)?;
        if source_at > range.len() {
            return None;
        }
        let block_text = match &decoration.block_text {
            Some(text) if range.start <= text.start && text.end <= range.end => {
                Some(text.start - range.start..text.end - range.start)
            }
            Some(_) => return None,
            None => None,
        };
        result.push(super::generated::DecorationRange {
            range: decoration.range.start - range.start..decoration.range.end - range.start,
            style: decoration.style,
            full_width: decoration.full_width,
            inline_block: decoration.inline_block,
            block: decoration.block,
            source_at,
            host: decoration.host,
            side: decoration.side,
            block_text,
            margins: decoration.margins,
        });
    }
    Some(result)
}

fn project_nested_cell_decorations<'a>(
    source: &Source,
    owner: usize,
    host: &Range<usize>,
    children: &[&super::super::note_inline::NestedTable],
    projection: &InlineText,
    decorations: &[super::generated::DecorationRange<'a>],
) -> Option<Vec<super::generated::DecorationRange<'a>>> {
    let local = generated_decorations_for_cell(decorations, source, owner, host)?;
    let child_ranges = children
        .iter()
        .map(|child| {
            Some(
                child.range.start.checked_sub(host.start)?
                    ..child.range.end.checked_sub(host.start)?,
            )
        })
        .collect::<Option<Vec<_>>>()?;
    let avoids_children = |range: &Range<usize>| {
        child_ranges.iter().all(|child| {
            if range.is_empty() {
                !(child.start < range.start && range.start < child.end)
            } else {
                super::intersection(range, child).is_none()
            }
        })
    };
    let project_range = |range: &Range<usize>, side: crate::book_style::pseudo::Side| {
        if range.is_empty() {
            let affinity = match side {
                crate::book_style::pseudo::Side::Before => crate::flow_projection::Affinity::Before,
                crate::book_style::pseudo::Side::After => crate::flow_projection::Affinity::After,
            };
            let offset = projection.layout_offset(range.start, affinity)?;
            Some(offset..offset)
        } else {
            avoids_children(range)
                .then(|| projection.layout_covering_span(range))
                .flatten()
        }
    };
    let mut projected = Vec::new();
    for decoration in local {
        let child_owner = children.iter().find(|child| {
            super::element_depth(source, child.table.element, decoration.host).is_some()
        });
        if let Some(child) = child_owner {
            let child_range = child.range.start.checked_sub(host.start)?
                ..child.range.end.checked_sub(host.start)?;
            let contained = |range: &Range<usize>| {
                if range.is_empty() {
                    child_range.start <= range.start && range.start <= child_range.end
                } else {
                    child_range.start <= range.start && range.end <= child_range.end
                }
            };
            if !contained(&decoration.range)
                || decoration
                    .block_text
                    .as_ref()
                    .is_some_and(|text| !contained(text))
            {
                return None;
            }
            continue;
        }
        if !avoids_children(&decoration.range)
            || decoration
                .block_text
                .as_ref()
                .is_some_and(|text| !avoids_children(text))
        {
            return None;
        }
        let range = project_range(&decoration.range, decoration.side)?;
        let source_at = project_range(
            &(decoration.source_at..decoration.source_at),
            decoration.side,
        )?
        .start;
        let block_text = if let Some(text) = &decoration.block_text {
            Some(project_range(text, decoration.side)?)
        } else {
            None
        };
        projected.push(super::generated::DecorationRange {
            range,
            style: decoration.style,
            full_width: decoration.full_width,
            inline_block: decoration.inline_block,
            block: decoration.block,
            source_at,
            host: decoration.host,
            side: decoration.side,
            block_text,
            margins: decoration.margins,
        });
    }
    Some(projected)
}

fn generated_plan_for_cell<'a>(
    context: &mut LayoutContext<PaintBrush>,
    fonts: &mut FontContext,
    block: &mut LayoutBlock<'a>,
    source: &Source,
    owner: usize,
    range: &Range<usize>,
    width: u32,
    settings: Settings,
    styles: &'a [Style],
    user_rules: &crate::user_hyphenation::Rules,
    joined_decorations: &[super::generated::DecorationRange<'a>],
    pseudo_edges: Option<&[crate::book_style::pseudo::Edge]>,
) -> Option<Option<super::generated::Plan<'a>>> {
    let cell_decorations =
        match generated_decorations_for_cell(joined_decorations, source, owner, range) {
            Some(decorations) => decorations,
            None => {
                return None;
            }
        };
    let has_joined_decorations = !cell_decorations.is_empty();
    let cell_pseudo_edges = if has_joined_decorations {
        Vec::new()
    } else {
        match generated_edges_for_cell(
            pseudo_edges.unwrap_or(block.pseudo_edges),
            block.text,
            std::ops::Deref::deref(block).text.as_str(),
            source,
            owner,
            range,
        ) {
            Some(edges) => edges,
            None => {
                return None;
            }
        }
    };
    let mut plan = if has_joined_decorations {
        super::generated::Plan::from_joined_fragment(block, cell_decorations)
    } else {
        super::generated::Plan::new_with_local_edges(block, styles, &cell_pseudo_edges)
    };
    let has_uncomposed_pseudo = cell_pseudo_edges.iter().any(|edge| {
        styles
            .get(edge.host)
            .and_then(|style| style.generated.as_ref())
            .is_some_and(|parts| parts[edge.side as usize].is_some())
    });
    if plan.is_none() && (has_joined_decorations || has_uncomposed_pseudo) {
        return None;
    }
    if let Some(plan) = plan.as_mut() {
        let margin_limit = (settings.text_height() as f32 / 2.0).max(1.0);
        if !plan.attach_generated_pseudo_boxes(
            context,
            fonts,
            block,
            source,
            width,
            settings,
            margin_limit,
            styles,
            user_rules,
        ) || !plan.attach_inline_box_edges(source, styles, width, &settings)
        {
            return None;
        }
    }
    Some(plan)
}

fn inline_block_table_cell_layout<'a>(
    context: &mut LayoutContext<PaintBrush>,
    fonts: &mut FontContext,
    block: &LayoutBlock<'_>,
    source: &Source,
    row: usize,
    pseudo_owner: usize,
    require_flow: bool,
    range: &Range<usize>,
    projected_text: Option<&str>,
    width: u32,
    indent_basis_width: u32,
    settings: Settings,
    styles: &'a [Style],
    user_rules: &crate::user_hyphenation::Rules,
    cell_images: &[CellImage],
    cell_flow: &CellFlow,
    joined_decorations: &[super::generated::DecorationRange<'a>],
) -> Option<(
    Layout<PaintBrush>,
    InlineText,
    Vec<RubyOverlay>,
    f32,
    Vec<super::NestedRasterPlacement>,
)> {
    let indent = LineIndent::resolve_with_settings(
        styles.get(pseudo_owner)?,
        indent_basis_width,
        width,
        settings,
        0,
    );
    let Some(nested_floats) = cell_nested_raster_floats(cell_images, range) else {
        return None;
    };
    let Some(canonical_text) = block.text.get(range.clone()) else {
        return None;
    };
    let text = projected_text.unwrap_or(canonical_text);
    if text.len() != canonical_text.len() {
        return None;
    }
    let generated_runs = generated_runs_for_cell(block.generated, range);
    let cell_backgrounds = cell_text_backgrounds(block, range);
    let mut child = block
        .text_fragment(row, text, slice_runs(block, range, 0))
        .with_joined_ruby(match cell_ruby(block, range) {
            Some(ruby) => ruby,
            None => {
                return None;
            }
        })
        .with_text_backgrounds(cell_backgrounds.clone());
    child.first_letter = match cell_first_letter(block, range) {
        Some(letter) => letter,
        None => {
            return None;
        }
    };
    child.generated = &generated_runs;
    let projected_pseudo_edges = projected_text.map(|_| {
        block
            .pseudo_edges
            .iter()
            .filter(|edge| {
                styles
                    .get(edge.host)
                    .and_then(|style| style.generated.as_ref())
                    .is_some_and(|parts| parts[edge.side as usize].is_some())
            })
            .map(|edge| crate::book_style::pseudo::Edge {
                at: edge.at,
                host: edge.host,
                side: edge.side,
            })
            .collect::<Vec<_>>()
    });
    let Some(mut generated_plan) = generated_plan_for_cell(
        context,
        fonts,
        &mut child,
        source,
        pseudo_owner,
        range,
        width,
        settings,
        styles,
        user_rules,
        joined_decorations,
        projected_pseudo_edges.as_deref(),
    ) else {
        return None;
    };
    // A projected table-cell fragment inherits the canonical block's full
    // pseudo-edge list. If this cell has no generated-edge plan, those edges
    // describe text outside this bounded fragment and would wrongly reject
    // inline-block composition.
    if projected_text.is_some() && generated_plan.is_none() {
        child.pseudo_edges = &[];
    }
    let inline_images = cell_images
        .iter()
        .filter(|image| image.nested_float.is_none())
        .map(|image| {
            let source_offset = image.source_offset.checked_sub(range.start)?;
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
    let plan_result = super::plan(
        context,
        fonts,
        &child,
        source,
        styles,
        width,
        settings,
        user_rules,
        64,
        &cell_flow.items,
        &cell_flow.breaks,
        &cell_flow.slots,
        &inline_images,
        &nested_floats,
        generated_plan.as_ref(),
        &mut [],
        true,
    );
    let Some(mut plan) = plan_result else {
        let Some(mut generated_plan) = generated_plan.filter(|plan| !plan.text.boxes.is_empty())
        else {
            return None;
        };
        // A generated inline-block is already shaped into its own TextBox by
        // the generated plan. When it is the only atomic child, regular child
        // candidate discovery has nothing to compose; lay out the generated
        // plan directly and attach the cell's source-anchored inline events.
        if !nested_floats.is_empty() {
            return None;
        }
        generated_plan.text.attach_inline_images(&inline_images)?;
        let image_events = inline_images
            .iter()
            .map(|image| {
                let mut item = image.item.clone();
                item.index = generated_plan.artwork_offset(
                    source,
                    image.element,
                    image.source_offset,
                );
                (image.element, image.source_offset, item)
            })
            .collect();
        let mut items = generated_plan.order_image_items(source, image_events)?;
        for item in &cell_flow.items {
            let mut item = item.clone();
            item.index = generated_plan
                .layout_offset(item.index, crate::flow_projection::Affinity::After)?;
            if items.iter().any(|existing| existing.index == item.index) {
                return None;
            }
            items.push(item);
        }
        items.sort_by_key(|item| item.index);
        let projected_ruby = super::projected_ruby(&child, &generated_plan.text)?;
        let generated = std::mem::take(&mut generated_plan.typography);
        let mut host = child
            .text_fragment(
                row,
                &generated_plan.text.text,
                std::mem::take(&mut generated_plan.runs),
            )
            .with_joined_ruby(projected_ruby);
        host.generated = &generated;
        host.text_backgrounds = projected_cell_text_backgrounds(&cell_backgrounds, &generated_plan.text);
        let alignment_ranges = if matches!(
            settings.alignment,
            crate::TextAlignment::Publisher | crate::TextAlignment::FootnoteJustify
        ) {
            super::paragraph_alignment_ranges(&host, row, source, styles)
        } else {
            Vec::new()
        };
        let indent_style = styles.get(pseudo_owner)?;
        let indent_ranges = if host.generated.is_empty() {
            super::paragraph_indent_ranges(
                &host,
                row,
                source,
                styles,
                indent_basis_width,
                width,
                settings,
                indent_style,
                indent,
                false,
            )
        } else {
            super::paragraph_indent_ranges_with_mapped_generated_text(
                &host,
                row,
                source,
                styles,
                indent_basis_width,
                width,
                settings,
                indent_style,
                indent,
                false,
            )
        }?;
        let (layout, ruby) = layout_with_images_and_alignment_and_indent_ranges(
            context,
            fonts,
            &host,
            width,
            settings,
            styles,
            &items,
            indent,
            user_rules,
            None,
            &alignment_ranges,
            &indent_ranges,
        );
        return Some((layout, generated_plan.text, ruby, 0.0, Vec::new()));
    };
    if projected_text.is_some() {
        let image_ids = inline_images
            .iter()
            .map(|image| image.item.id)
            .collect::<Vec<_>>();
        let box_count = plan.text.boxes.len();
        let tie_order = |item: &InlineBox| {
            if image_ids.contains(&item.id) {
                0
            } else if item.kind == InlineBoxKind::InFlow
                && usize::try_from(item.id).is_ok_and(|index| index < box_count)
            {
                1
            } else {
                2
            }
        };
        plan.items.sort_by(|left, right| {
            left.index
                .cmp(&right.index)
                .then_with(|| tie_order(left).cmp(&tie_order(right)))
        });
    }
    if require_flow && plan.float_anchors.is_empty() && nested_floats.is_empty() {
        return None;
    }
    if plan.float_anchors.is_empty() && nested_floats.is_empty() && plan.text.boxes.is_empty() {
        return None;
    }
    // Compose bounded text and raster-float events in one source-ordered,
    // cell-local contour. Nested text-float descendants are already composed
    // in the explicitly sized atomic child that owns their local anchors.
    if plan.float_anchors.iter().any(|anchor| {
        !plan
            .text
            .boxes
            .get(anchor.box_id)
            .is_some_and(|child| child.floating)
    }) {
        return None;
    }
    let generated = std::mem::take(&mut plan.typography);
    let Some(projected_ruby) = super::projected_ruby(&child, &plan.text) else {
        return None;
    };
    let mut host = child
        .text_fragment(row, &plan.text.text, std::mem::take(&mut plan.runs))
        .with_joined_ruby(projected_ruby);
    host.generated = &generated;
    host.text_backgrounds = projected_cell_text_backgrounds(&cell_backgrounds, &plan.text);
    let alignment_ranges = if matches!(
        settings.alignment,
        crate::TextAlignment::Publisher | crate::TextAlignment::FootnoteJustify
    ) {
        super::paragraph_alignment_ranges(&host, row, source, styles)
    } else {
        Vec::new()
    };
    let indent_style = styles.get(pseudo_owner)?;
    let indent_ranges = if host.generated.is_empty() {
        super::paragraph_indent_ranges(
            &host,
            row,
            source,
            styles,
            indent_basis_width,
            width,
            settings,
            indent_style,
            indent,
            false,
        )
    } else {
        super::paragraph_indent_ranges_with_mapped_generated_text(
            &host,
            row,
            source,
            styles,
            indent_basis_width,
            width,
            settings,
            indent_style,
            indent,
            false,
        )
    };
    let Some(indent_ranges) = indent_ranges else {
        return None;
    };
    let mut items = plan.items.clone();
    let mut raster_anchor_ids = vec![None; nested_floats.len()];
    let mut events = Vec::with_capacity(plan.float_anchors.len() + nested_floats.len());
    for (index, anchor) in plan.float_anchors.iter().enumerate() {
        events.push((anchor.source_offset, anchor.element, true, index));
    }
    for (index, image) in nested_floats.iter().enumerate() {
        if plan.owns_nested_raster(image.illustration) {
            continue;
        }
        let id = super::float_image_anchor_id(index)?;
        raster_anchor_ids[index] = Some(id);
        items.push(InlineBox {
            id,
            index: plan.text.layout_offset(
                image.source_offset,
                crate::flow_projection::Affinity::Before,
            )?,
            kind: InlineBoxKind::InFlow,
            width: 0.0,
            height: 0.0,
            baseline: Some(0.0),
            vertical_align: VerticalAlign::BASELINE,
        });
        events.push((image.source_offset, image.element, false, index));
    }
    items.sort_by_key(|item| item.index);
    events.sort_by_key(|&(offset, element, is_text, index)| (offset, element, is_text, index));
    let mut float_flow = crate::float_layout::Flow::default();
    let mut raster_placements = Vec::new();
    for &(_, _, is_text, index) in &events {
        let preview = layout_with_images_and_alignment_and_indent_ranges(
            context,
            fonts,
            &host,
            width,
            settings,
            styles,
            &items,
            indent,
            user_rules,
            float_flow.contour(0.0, width, settings.font_size * 4.0),
            &alignment_ranges,
            &indent_ranges,
        )
        .0;
        let item_id = if is_text {
            plan.float_anchors.get(index)?.item_id
        } else {
            raster_anchor_ids.get(index).copied().flatten()?
        };
        let line_y = preview
            .lines()
            .find(|line| {
                line.items().any(|item| {
                    matches!(
                        item,
                        PositionedLayoutItem::InlineBox(item) if item.id == item_id
                    )
                })
            })
            .map(|line| line.metrics().content_block_min_coord)
            .or_else(|| (!is_text && host.text.is_empty()).then_some(0.0));
        let Some(line_y) = line_y else {
            return None;
        };
        let (spec, clear) = if is_text {
            let anchor = plan.float_anchors.get(index)?;
            (anchor.spec, anchor.clear)
        } else {
            let image = nested_floats.get(index)?;
            (image.spec, image.clear)
        };
        let (outer_left, outer_top) = float_flow.place(spec, clear, width, line_y);
        let content_left = spec.edges.content_left(outer_left);
        let content_top = outer_top + spec.edges.margin[0] as f32 + spec.edges.inset(0) as f32;
        let outer_bottom = if is_text {
            let anchor = plan.float_anchors.get(index)?;
            let boxed = plan.text.boxes.get_mut(anchor.box_id)?;
            let outer_bottom = content_top
                + boxed.content_height()
                + spec.edges.inset(2) as f32
                + spec.edges.margin[2] as f32;
            boxed.set_float_position(content_left as f32, content_top);
            outer_bottom
        } else {
            let image = nested_floats.get(index)?;
            let outer_bottom = content_top
                + image.display.1 as f32
                + spec.edges.inset(2) as f32
                + spec.edges.margin[2] as f32;
            let anchor_id = raster_anchor_ids.get(index).copied().flatten()?;
            raster_placements.push(super::NestedRasterPlacement {
                illustration: image.illustration,
                source_offset: image.source_offset,
                anchor_id,
                display: image.display,
                spec,
                outer_left: outer_left as i32,
                outer_top,
                content_left: content_left as i32,
                content_top,
                outer_bottom,
            });
            outer_bottom
        };
        float_flow
            .record(spec, outer_left, outer_top, outer_bottom)
            .ok()?;
    }
    let (mut layout, mut ruby) = layout_with_images_and_alignment_and_indent_ranges(
        context,
        fonts,
        &host,
        width,
        settings,
        styles,
        &items,
        indent,
        user_rules,
        float_flow.contour(0.0, width, settings.font_size * 4.0),
        &alignment_ranges,
        &indent_ranges,
    );
    let mut float_extent = float_flow.finish(0.0);
    if !cell_flow.negative_offsets.is_empty() {
        let gaps_are_outside_atomic_boxes =
            cell_flow.negative_offsets.iter().all(|&(_, _, gap)| {
                plan.text
                    .boxes
                    .iter()
                    .all(|child| gap < child.source.start || gap > child.source.end)
            });
        let floats_follow_all_gaps = cell_flow.negative_offsets.iter().all(|&(_, _, gap)| {
            events
                .iter()
                .all(|&(source_offset, _, _, _)| source_offset > gap)
        });
        if !gaps_are_outside_atomic_boxes || !floats_follow_all_gaps {
            return None;
        }
        for &(id, requested, source_offset) in &cell_flow.negative_offsets {
            let (anchor, offset) = layout.shift_lines_after_inline_box(id, requested)?;
            for overlay in &mut ruby {
                if overlay.line > anchor {
                    overlay.y += offset;
                    overlay.top += offset;
                    overlay.bottom += offset;
                }
            }
            for float in plan
                .float_anchors
                .iter()
                .filter(|float| float.source_offset > source_offset)
            {
                plan.text.boxes.get_mut(float.box_id)?.y += offset;
            }
            for placement in raster_placements
                .iter_mut()
                .filter(|placement| placement.source_offset > source_offset)
            {
                placement.outer_top += offset;
                placement.content_top += offset;
                placement.outer_bottom += offset;
            }
            float_extent = (float_extent + offset).max(0.0);
        }
    }
    Some((layout, plan.text, ruby, float_extent, raster_placements))
}

fn nested_ruby_count(text: &InlineText) -> usize {
    text.boxes
        .iter()
        .map(|child| {
            child.ruby.len()
                + child
                    .inner_inline_text
                    .as_deref()
                    .map_or(0, nested_ruby_count)
        })
        .sum()
}

fn place_inline_block_table_children(
    children: &mut InlineText,
    layout: &Layout<PaintBrush>,
    source_base: usize,
    depth: usize,
) -> Option<()> {
    if depth > 64 {
        return None;
    }
    if children.detached_initial {
        // Its cap is already positioned relative to this child by the initial
        // layout. It is not an InlineBox in the body layout and remains
        // source-relative for TextBox selection and caret mapping.
        return (children.boxes.len() == 1 && children.boxes[0].inner_inline_text.is_none())
            .then_some(());
    }
    for (index, child) in children.boxes.iter_mut().enumerate() {
        if !child.floating {
            let id = u64::try_from(index).ok()?;
            let position = layout.lines().find_map(|line| {
                line.items().find_map(|item| match item {
                    PositionedLayoutItem::InlineBox(position) if position.id == id => {
                        Some(position)
                    }
                    _ => None,
                })
            })?;
            child.x = position.x;
            child.y = position.y;
        }
        let source_start = source_base.checked_add(child.source.start)?;
        let source_end = source_base.checked_add(child.source.end)?;
        child.source = source_start..source_end;
        if let Some(inner) = child.inner_inline_text.as_deref_mut() {
            place_inline_block_table_children(inner, &child.layout, source_start, depth + 1)?;
        }
    }
    Some(())
}

pub(in crate::parley_layout) fn plan<'a>(
    context: &mut LayoutContext<PaintBrush>,
    fonts: &mut FontContext,
    block: &LayoutBlock<'_>,
    source: &Source,
    table: &Table,
    images: &[Image],
    width: u32,
    settings: Settings,
    styles: &'a [Style],
    user_rules: &crate::user_hyphenation::Rules,
    block_margins: Option<&[crate::block_margins::Space]>,
    block_margin_slots: Option<&[usize]>,
    normal_gap: f32,
    joined_decorations: &[super::generated::DecorationRange<'a>],
    allow_empty_table: bool,
) -> Option<Plan> {
    macro_rules! reject_plan {
        () => {{
            return None;
        }};
    }
    struct Measured {
        element: usize,
        cell: Cell,
        range: Range<usize>,
        inline_block_row: Option<usize>,
        projected_text: Option<String>,
        inner_inline_text: Option<InlineText>,
        row: usize,
        row_end: usize,
        column: usize,
        span: usize,
        natural_width: f32,
        padding: [f32; 4],
        base_padding: [f32; 4],
        gray: Option<u8>,
        alignment: CellAlignment,
        rules: [Stroke; 4],
        images: Vec<CellImage>,
        nested_images: Vec<ImagePlacement>,
        gutter: f32,
        marker_gutters: BTreeMap<usize, f32>,
        markers: Vec<OutsideMarker>,
        ruby: Vec<RubyOverlay>,
        layout: Option<parley::Layout<PaintBrush>>,
        base: f32,
        height: f32,
    }

    // Captions participate in the compact grid as full-width rows. Keep the
    // source table identities for image ownership while using the shifted
    // layout identities for row and border geometry.
    let caption_rows = table_with_caption_rows(table);
    let (captioned_table, shifted_cells) = caption_rows?;
    let table = &captioned_table;
    let mut captioned_images = images.to_vec();
    for image in &mut captioned_images {
        if let Some(cell) = image.cell
            && let Some(shifted) = shifted_cells.get(&cell)
        {
            image.cell = Some(*shifted);
        }
    }
    let images = captioned_images.as_slice();
    let root = styles.get(table.element)?;
    let first_cell = table.cells.first()?.2;
    let columns = usize::from(first_cell.columns);
    let rtl = first_cell.rtl;
    let rows = table
        .cells
        .iter()
        .map(|(_, _, cell)| cell.after_row)
        .max()?
        .max(table.row_sources.as_ref().map_or(0, Vec::len));
    let top_caption_rows = table
        .captions
        .iter()
        .filter(|caption| !caption.bottom)
        .count();
    let bottom_caption_rows = table.captions.len().checked_sub(top_caption_rows)?;
    let grid_rows = top_caption_rows..rows.checked_sub(bottom_caption_rows)?;
    let caption_cells: HashSet<_> = table
        .captions
        .iter()
        .filter_map(|caption| caption.cell)
        .collect();
    if !(1..=crate::table_layout::MAX_COLUMNS).contains(&columns)
        || !(1..=super::super::MAX_INLINE_TABLE_ROWS).contains(&rows)
        || grid_rows.is_empty()
        || table.cells.len() > MAX_INLINE_TABLE_CELLS
    {
        reject_plan!();
    }
    let read = |style: &Style| {
        style
            .borders
            .as_ref()
            .map_or([Stroke::default(); 4], |edges| {
                edges.map(|edge| Stroke::read_with_settings(edge, &settings))
            })
    };
    let separate = !root.border_collapse;
    let spacing = if separate {
        [
            root.border_spacing[0].box_pixels_with_settings(width, &settings),
            root.border_spacing[1].box_pixels_with_settings(width, &settings),
        ]
        .map(|value| value.max(0.0))
    } else {
        [0.0; 2]
    };
    let margin_edge = |edge: BoxMargin| match edge {
        BoxMargin::Auto => 0.0,
        BoxMargin::Length(length) => length.box_pixels_with_settings(width, &settings),
    };
    let margin = [
        root.vertical_margin[0].box_pixels_with_settings(width, &settings),
        margin_edge(root.horizontal_margin[1]),
        root.vertical_margin[1].box_pixels_with_settings(width, &settings),
        margin_edge(root.horizontal_margin[0]),
    ];
    let root_padding = if separate {
        [
            root.vertical_padding[0],
            root.padding[1],
            root.vertical_padding[1],
            root.padding[0],
        ]
        .map(|edge| edge.box_pixels_with_settings(width, &settings).max(0.0))
    } else {
        [0.0; 4]
    };
    let mut border = read(root);
    let mut measured = Vec::with_capacity(table.cells.len());
    let mut column_natural = vec![0.0_f32; columns];
    let mut column_minimum = vec![1.0_f32; columns];
    let mut row_baselines = vec![0.0_f32; rows];
    let mut row_baseline_singles = vec![0.0_f32; rows];
    let mut row_belows = vec![0.0_f32; rows];
    let mut row_heights = vec![0.0_f32; rows];
    let mut row_has_single_baseline = vec![false; rows];
    for &(element, ref range, cell) in &table.cells {
        let grouped_row_result =
            grouped_inline_block_row(table, element, cell, range, block, source, styles);
        let Some(grouped_row) = grouped_row_result else {
            return None;
        };
        let inline_block_row = grouped_row.as_ref().map(|grouped| grouped.row);
        let projected_cell_text = grouped_row.map(|grouped| grouped.text);
        let row = usize::from(cell.row);
        let span = usize::from(cell.span);
        let column = physical_column(usize::from(cell.column), span, columns, rtl);
        let style = &styles[element];
        let alignment = if cell.anonymous {
            CellAlignment::Baseline
        } else {
            CellAlignment::from_css(style.image_align)
        };
        if !cell.anonymous
            && ![
                VerticalAlign::BASELINE,
                VerticalAlign::TOP,
                VerticalAlign::MIDDLE,
                VerticalAlign::BOTTOM,
            ]
            .contains(&style.image_align)
        {
            reject_plan!();
        }
        let mut padding = if inline_block_row.is_some() || cell.anonymous && !cell.styled_anonymous
        {
            [0.0; 4]
        } else {
            [
                style.vertical_padding[0],
                style.padding[1],
                style.vertical_padding[1],
                style.padding[0],
            ]
            .map(|edge| edge.box_pixels_with_settings(width, &settings))
        };
        let rules = if inline_block_row.is_some() || cell.anonymous && !cell.styled_anonymous {
            [Stroke::default(); 4]
        } else {
            read(style)
        };
        if separate {
            for (side, edge) in rules.iter().enumerate() {
                padding[side] += edge.width as f32;
            }
        } else if caption_cells.contains(&cell) {
            // A caption is a box beside the table grid. Its own border belongs
            // to the caption box and must not collapse into the table frame.
            for (side, edge) in rules.iter().enumerate() {
                padding[side] += edge.width as f32;
            }
        }
        let fixed_width = margin[1]
            + margin[3]
            + root_padding[1]
            + root_padding[3]
            + border[1].width as f32
            + border[3].width as f32
            + if separate { 2.0 * spacing[0] } else { 0.0 };
        let cell_border_width =
            ((width as f32 - fixed_width).max(1.0) * span as f32 / columns as f32).max(1.0);
        let cell_border_width_px = cell_border_width.ceil().max(1.0) as u32;
        let base_padding = padding;
        compensate_negative_cell_indent(style, &mut padding, cell_border_width_px, rtl, settings);
        let natural_content_width = (cell_border_width - padding[1] - padding[3]).max(1.0);
        let mut markers = Vec::new();
        let mut marker_gutters = BTreeMap::new();
        for marker in table.markers.iter().filter(|marker| marker.cell == cell) {
            let marker_style = &styles[marker.element];
            if marker.depth == 0 {
                reject_plan!();
            }
            // CRE sizes an outside marker from its marker style, then lets
            // the list/table layout make room for that width. Keep the
            // computed marker size here; the track minimum below reserves
            // its natural gutter instead of shrinking it to a cell fraction.
            let size = marker_style.font_pixels(settings);
            let separation = size * 0.25;
            let is_shape = matches!(
                marker_style.marker,
                crate::list_marker::MarkerKind::Disc
                    | crate::list_marker::MarkerKind::Circle
                    | crate::list_marker::MarkerKind::Square
            );
            let (marker_width, layout) = if is_shape {
                ((size * 0.31).round().max(1.0), None)
            } else {
                let layout = super::super::marker_layout(
                    context,
                    fonts,
                    &marker.label,
                    marker_style,
                    settings,
                    size,
                );
                (layout.width(), Some(layout))
            };
            if !size.is_finite()
                || !separation.is_finite()
                || !marker_width.is_finite()
                || marker_width < 0.0
            {
                reject_plan!();
            }
            marker_gutters
                .entry(marker.depth)
                .and_modify(|gutter: &mut f32| *gutter = (*gutter).max(marker_width + separation))
                .or_insert(marker_width + separation);
            markers.push(OutsideMarker {
                offset: marker.offset.checked_sub(range.start)?,
                baseline: None,
                element: marker.element,
                depth: marker.depth,
                size,
                width: marker_width,
                separation,
                kind: marker_style.marker,
                layout,
            });
        }
        let gutter = marker_gutters.values().copied().sum::<f32>();
        if !gutter.is_finite() {
            reject_plan!();
        }
        let content_width = (natural_content_width - gutter).max(1.0);
        let mut cell_images = cell_images(table, images, cell, range, content_width, settings);
        let Some(cell_flow) = cell_flow(
            table,
            cell,
            range,
            block_margins,
            block_margin_slots,
            normal_gap,
            settings,
            source,
            styles,
            style,
            content_width.ceil().max(1.0) as u32,
        ) else {
            return None;
        };
        padding[0] += cell_flow.outer_vertical_edges[0];
        padding[2] += cell_flow.outer_vertical_edges[1];
        let Some(nested_floats) = cell_nested_raster_floats(&cell_images, range) else {
            return None;
        };
        let nested_children = nested_children_for_cell(table, cell);
        let has_nested_children = !nested_children.is_empty();
        if has_nested_children && style.display == Display::InlineBlock {
            reject_plan!();
        }
        let nested_projection = if has_nested_children {
            Some(nested_cell_projection(
                block,
                source,
                element,
                range,
                &nested_children,
                joined_decorations,
            )?)
        } else {
            None
        };
        if let Some(projection) = nested_projection.as_ref() {
            project_nested_cell_markers(&mut markers, range, &nested_children, projection)?;
        }
        let projected_host_images = if let Some(projection) = nested_projection.as_ref() {
            project_nested_cell_images(&cell_images, range, &nested_children, projection)?
        } else {
            Vec::new()
        };
        let projected_host_flow_items = if let Some(projection) = nested_projection.as_ref() {
            project_nested_cell_flow_items(
                &cell_flow,
                range,
                &nested_children,
                projection,
                &projected_host_images,
            )?
        } else {
            ProjectedCellFlow::default()
        };
        let mut inline_boxes: Vec<_> = cell_images
            .iter()
            .filter(|image| image.nested_float.is_none())
            .map(|image| image.item.clone())
            .collect();
        inline_boxes.extend(cell_flow.items.iter().cloned());
        inline_boxes.sort_by_key(|item| item.index);
        let generated: Vec<_> = block
            .generated
            .iter()
            .filter_map(|run| {
                let bytes = super::intersection(&run.bytes, range)?;
                Some(crate::book_style::pseudo::Run {
                    bytes: bytes.start - range.start..bytes.end - range.start,
                    style: run.style,
                    host: run.host,
                })
            })
            .collect();
        let canonical_cell_text = block.text.get(range.clone())?;
        let child_text = nested_projection
            .as_ref()
            .map(|projection| projection.text.as_str())
            .or(projected_cell_text.as_deref())
            .unwrap_or(canonical_cell_text);
        let child_runs = nested_projection.as_ref().map_or_else(
            || slice_runs(block, range, 0),
            |projection| projection.runs.clone(),
        );
        let mut child = block.text_fragment(element, child_text, child_runs);
        if let Some(projection) = nested_projection.as_ref() {
            child = child
                .with_joined_ruby(projection.ruby.clone())
                .with_text_backgrounds(projection.backgrounds.clone());
            child.generated = &projection.generated;
            child.first_letter = projection.first_letter.clone();
        } else {
            child.generated = &generated;
        }
        // A generated block box fills its containing block, and this route
        // shapes the cell at the full available width; keep such cells on the
        // ordinary path, which sizes the cell to its content.
        let has_generated_block = joined_decorations.iter().any(|decoration| {
            decoration.block && super::element_depth(source, element, decoration.host).is_some()
        });
        let has_generated_content = inline_block_row.is_none()
            && !has_nested_children
            && !has_generated_block
            && cell_has_generated_content(
                block,
                source,
                element,
                range,
                styles,
                joined_decorations,
            );
        let standalone_float_flow =
            if inline_block_row.is_none()
                && (style.display == Display::InlineBlock || has_generated_content)
            {
                inline_block_table_cell_layout(
                    context,
                    fonts,
                    block,
                    source,
                    element,
                    element,
                    true,
                    range,
                    None,
                    content_width.ceil().max(1.0) as u32,
                    cell_border_width_px,
                    settings,
                    styles,
                    user_rules,
                    &cell_images,
                    &cell_flow,
                    joined_decorations,
                )
            } else {
                None
            };
        let floated_child_demand = standalone_float_flow
            .as_ref()
            .map(|(_, inner, _, _, _)| {
                inner
                    .boxes
                    .iter()
                    .filter(|child| child.floating)
                    .map(super::TextBox::outer_width)
                    .fold(0.0_f32, f32::max)
            })
            .unwrap_or(0.0);
        let layout = if has_nested_children {
            let mut nested_items = Vec::with_capacity(nested_children.len());
            let mut nested_flow_boxes = Vec::with_capacity(nested_children.len());
            let mut leading_table_margins = Vec::new();
            let mut trailing_table_margins = Vec::new();
            for (index, nested_child) in nested_children.iter().enumerate() {
                let nested_child = *nested_child;
                let child_plan_result = nested_table_plan(
                    context,
                    fonts,
                    block,
                    source,
                    nested_child,
                    images,
                    natural_content_width.ceil().max(1.0) as u32,
                    settings,
                    styles,
                    user_rules,
                    block_margins,
                    block_margin_slots,
                    normal_gap,
                    joined_decorations,
                );
                let mut child_plan = child_plan_result?;
                if child_plan.margin[0] < 0.0 {
                    if child_plan.margin[0] < -(settings.text_height() as f32) {
                        return None;
                    }
                    let margin = move_table_top_margin_to_host_flow(&mut child_plan)?;
                    leading_table_margins.push((index, margin));
                }
                if child_plan.margin[2] < 0.0 {
                    if child_plan.margin[2] < -(settings.text_height() as f32) {
                        return None;
                    }
                    let margin = move_table_bottom_margin_to_host_flow(&mut child_plan)?;
                    trailing_table_margins.push((index, margin));
                }
                rebase_plan_sources(&mut child_plan, nested_child.range.start)?;
                let mut item = child_plan.item.clone();
                item.index = *nested_projection.as_ref()?.item_indexes.get(index)?;
                nested_items.push(item.clone());
                let child_text = std::mem::replace(&mut child_plan.text, empty_inline_text());
                let text_box = TextBox {
                    source: nested_child.range.clone(),
                    layout: Layout::new(),
                    ruby: Vec::new(),
                    x: 0.0,
                    y: 0.0,
                    size: [item.width, item.height],
                    padding: [0.0; 4],
                    outer_hit_expansion: [0.0; 4],
                    border: [Stroke::default(); 4],
                    margin: [0.0; 4],
                    gray: None,
                    floating: false,
                    inline_images: Vec::new(),
                    nested_raster_floats: Vec::new(),
                    cell_decorations: Vec::new(),
                    inner_inline_text: Some(Box::new(child_text)),
                };
                nested_flow_boxes.push(Some(super::NestedFlowBox {
                    child_index: index,
                    source_offset: item.index,
                    element: nested_child.table.element,
                    item,
                    text_box,
                }));
            }
            leading_table_margins.extend(
                projected_host_flow_items
                    .leading_child_offsets
                    .iter()
                    .copied(),
            );
            let nested_layout = nested_grid_cell_layout(
                context,
                fonts,
                &child,
                &nested_projection.as_ref()?.inline_text,
                source,
                element,
                natural_content_width.ceil().max(1.0) as u32,
                cell_border_width_px,
                style,
                &nested_items,
                &nested_projection.as_ref()?.item_indexes,
                &nested_children
                    .iter()
                    .map(|nested_child| nested_child.table.element)
                    .collect::<Vec<_>>(),
                &nested_projection.as_ref()?.item_indexes,
                &mut nested_flow_boxes,
                &projected_host_images,
                &projected_host_flow_items.items,
                &cell_flow.slots,
                &nested_floats,
                &projected_host_flow_items.negative_offsets,
                &leading_table_margins,
                &trailing_table_margins,
                &nested_projection.as_ref()?.decorations,
                None,
                settings,
                styles,
                user_rules,
            );
            let (layout, _, _, _, _, _, _) = nested_layout?;
            layout
        } else if let Some(_inline_block_row) = inline_block_row {
            // Outside list markers are painted by this table cell and their
            // gutter is included in its measured width. Keep the compact
            // inline-block flow so marker-bearing list items can share it.
            let grouped_layout = inline_block_table_cell_layout(
                context,
                fonts,
                block,
                source,
                element,
                element,
                false,
                range,
                projected_cell_text.as_deref(),
                content_width.ceil().max(1.0) as u32,
                cell_border_width_px,
                settings,
                styles,
                user_rules,
                &cell_images,
                &cell_flow,
                joined_decorations,
            );
            let Some((layout, _, _, _, _)) = grouped_layout else {
                return None;
            };
            layout
        } else if let Some((layout, _, _, _, _)) = standalone_float_flow {
            layout
        } else if !nested_floats.is_empty() {
            let cell_width = content_width.ceil().max(1.0) as u32;
            let indent = LineIndent::resolve_with_settings(
                style,
                cell_border_width_px,
                cell_width,
                settings,
                0,
            );
            let indent_ranges = super::paragraph_indent_ranges(
                &child,
                element,
                source,
                styles,
                cell_border_width_px,
                cell_width,
                settings,
                style,
                indent,
                false,
            )?;
            let (layout, _, _, _) = super::layout_with_nested_raster_floats(
                context,
                fonts,
                &child,
                source,
                styles,
                content_width.ceil().max(1.0) as u32,
                settings,
                indent,
                user_rules,
                &inline_boxes,
                &nested_floats,
                &indent_ranges,
                None,
            )?;
            layout
        } else {
            let automatic = crate::hyphenation::with_user_rules_text(
                child.text,
                &child.styled_text,
                styles,
                settings,
                user_rules,
            );
            let alignment_ranges = if matches!(
                settings.alignment,
                crate::TextAlignment::Publisher | crate::TextAlignment::FootnoteJustify
            ) {
                super::paragraph_alignment_ranges(&child, element, source, styles)
            } else {
                Vec::new()
            };
            let indent = LineIndent::resolve_with_settings(
                style,
                cell_border_width_px,
                content_width.ceil().max(1.0) as u32,
                settings,
                0,
            );
            let indent_ranges = super::paragraph_indent_ranges(
                &child,
                element,
                source,
                styles,
                cell_border_width_px,
                content_width.ceil().max(1.0) as u32,
                settings,
                style,
                indent,
                projected_cell_text.is_none()
                    && inline_boxes.is_empty()
                    && !has_generated_content,
            )?;
            make_paragraph_with_alignment_and_indent_ranges(
                context,
                fonts,
                &child,
                None,
                settings,
                styles,
                &[],
                &inline_boxes,
                &alignment_ranges,
                &indent_ranges,
                false,
                indent,
                &automatic,
                None,
            )
        };
        let image_demand = cell_images
            .iter()
            .map(|image| image.item.width)
            .sum::<f32>();
        let content_widths = layout.calculate_content_widths();
        let ruby_width = block.ruby.iter().try_fold(0.0_f32, |widest, annotation| {
            if super::intersection(&annotation.bytes, range).is_none() {
                return Some(widest);
            }
            if annotation.bytes.start < range.start || annotation.bytes.end > range.end {
                reject_plan!();
            }
            if styles[annotation.element].flow.suppressed {
                return Some(widest);
            }
            let annotation_layout = super::super::make_annotation(
                context,
                fonts,
                &annotation.annotation,
                annotation.language,
                &styles[annotation.element],
                settings,
            );
            let annotation_width = annotation_layout.width();
            annotation_width
                .is_finite()
                .then(|| widest.max(annotation_width))
        })?;
        let natural_width = content_widths
            .max
            .ceil()
            .max(image_demand)
            .max(floated_child_demand)
            .max(ruby_width.ceil())
            + gutter;
        let min_content_width = content_widths
            .min
            .ceil()
            .max(image_demand)
            .max(floated_child_demand)
            .max(ruby_width.ceil())
            + gutter;
        let (natural_width, minimum_width) = if inline_block_row.is_some() {
            (natural_width, min_content_width)
        } else {
            inline_block_cell_widths(
                style,
                natural_width,
                min_content_width,
                padding,
                width,
                settings,
                separate,
                rules,
            )?
        };
        if natural_width < 1.0 && (!range.is_empty() || !cell_images.is_empty()) {
            reject_plan!();
        }
        let natural_share = (natural_width + padding[1] + padding[3]) / span as f32;
        let minimum_share = (padding[1] + padding[3] + gutter + 1.0)
            .max(padding[1] + padding[3] + minimum_width)
            / span as f32;
        for track in column..column + span {
            column_natural[track] = column_natural[track].max(natural_share.max(minimum_share));
            column_minimum[track] = column_minimum[track].max(minimum_share);
        }
        measured.push(Measured {
            element,
            cell,
            range: range.clone(),
            inline_block_row,
            projected_text: projected_cell_text,
            inner_inline_text: None,
            row,
            row_end: cell.after_row,
            column,
            span,
            natural_width,
            padding,
            base_padding,
            gray: (inline_block_row.is_none() && (!cell.anonymous || cell.styled_anonymous))
                .then_some(style.background)
                .flatten()
                .filter(|_| style.flow.painted),
            alignment,
            rules,
            images: cell_images,
            nested_images: Vec::new(),
            gutter,
            marker_gutters,
            markers,
            ruby: Vec::new(),
            layout: None,
            base: 0.0,
            height: 0.0,
        });
    }
    let mut row_owners = vec![None; rows];
    let mut group_owners = vec![None; rows];
    for cell in &measured {
        let mut ancestor = Some(cell.element);
        let (mut row_owner, mut group_owner) = (None, None);
        while let Some(index) = ancestor {
            match styles[index].display {
                Display::TableRow if row_owner.is_none() => row_owner = Some(index),
                Display::TableRowGroup | Display::TableHeaderGroup | Display::TableFooterGroup
                    if group_owner.is_none() =>
                {
                    group_owner = Some(index)
                }
                _ => (),
            }
            if index == table.element {
                break;
            }
            ancestor = source.elements[index].parent;
        }
        row_owners[cell.row] = row_owner;
        group_owners[cell.row] = group_owner;
    }
    let prefer_wider = |current: Stroke, donor: Stroke| {
        if donor.width > current.width {
            donor
        } else {
            current
        }
    };
    for cell in &mut measured {
        let at_left = cell.column == 0;
        let at_right = cell.column + cell.span == columns;
        let in_grid = !caption_cells.contains(&cell.cell)
            && grid_rows.start <= cell.row
            && cell.row_end <= grid_rows.end;
        let at_top = cell.row == grid_rows.start;
        let at_bottom = cell.row_end == grid_rows.end;
        let last_row = cell.row_end - 1;
        if in_grid && let Some(row) = row_owners[cell.row] {
            let donor = read(&styles[row]);
            cell.rules[0] = prefer_wider(cell.rules[0], donor[0]);
            if at_left {
                cell.rules[3] = prefer_wider(cell.rules[3], donor[3]);
            }
            if at_right {
                cell.rules[1] = prefer_wider(cell.rules[1], donor[1]);
            }
        }
        if in_grid && let Some(row) = row_owners[last_row] {
            cell.rules[2] = prefer_wider(cell.rules[2], read(&styles[row])[2]);
        }
        if in_grid && let Some(group) = group_owners[cell.row] {
            let starts_group = at_top || group_owners[cell.row - 1] != Some(group);
            // CRE chooses a row-group donor from the cell's starting row,
            // even when that cell spans later rows.
            let ends_group = cell.row_end == grid_rows.end
                || group_owners.get(cell.row + 1).copied().flatten() != Some(group);
            let donor = read(&styles[group]);
            if starts_group {
                cell.rules[0] = prefer_wider(cell.rules[0], donor[0]);
            }
            if ends_group {
                cell.rules[2] = prefer_wider(cell.rules[2], donor[2]);
            }
            if at_left {
                cell.rules[3] = prefer_wider(cell.rules[3], donor[3]);
            }
            if at_right {
                cell.rules[1] = prefer_wider(cell.rules[1], donor[1]);
            }
        }
        if in_grid {
            if at_top {
                cell.rules[0] = prefer_wider(cell.rules[0], border[0]);
            }
            if at_right {
                cell.rules[1] = prefer_wider(cell.rules[1], border[1]);
            }
            if at_bottom {
                cell.rules[2] = prefer_wider(cell.rules[2], border[2]);
            }
            if at_left {
                cell.rules[3] = prefer_wider(cell.rules[3], border[3]);
            }
        }
    }
    for (natural, minimum) in column_natural.iter_mut().zip(&column_minimum) {
        *natural = (*natural).max(*minimum);
    }
    // CRE keeps the current cell's border when a same-side row, group, or
    // table donor has the same width. Keep that first-owner tie rule for the
    // compact table's supported outer frame too.
    let stronger = |a: Stroke, b: Stroke| if b.width > a.width { b } else { a };
    if !separate {
        for cell in &measured {
            let in_grid = !caption_cells.contains(&cell.cell)
                && grid_rows.start <= cell.row
                && cell.row_end <= grid_rows.end;
            if in_grid && cell.row == grid_rows.start {
                border[0] = stronger(cell.rules[0], border[0]);
            }
            if in_grid && cell.row_end == grid_rows.end {
                border[2] = stronger(cell.rules[2], border[2]);
            }
            if in_grid && cell.column == 0 {
                border[3] = stronger(cell.rules[3], border[3]);
            }
            if in_grid && cell.column + cell.span == columns {
                border[1] = stronger(cell.rules[1], border[1]);
            }
        }
    }
    let mut row_column_rules = vec![vec![Stroke::default(); columns.saturating_sub(1)]; rows];
    let mut column_gaps = vec![spacing[0]; columns.saturating_sub(1)];
    if !separate {
        column_gaps.fill(0.0);
        for row in 0..rows {
            for boundary in 1..columns {
                let left = measured.iter().find(|cell| {
                    cell.row <= row && row < cell.row_end && cell.column + cell.span == boundary
                });
                let right = measured
                    .iter()
                    .find(|cell| cell.row <= row && row < cell.row_end && cell.column == boundary);
                // CRE draws the left edge of the cell to the right and drops
                // the neighboring cell's right edge at an interior boundary.
                let edge = match (left, right) {
                    (Some(_), Some(right)) => right.rules[3],
                    (Some(_), None) => Stroke::default(),
                    (None, Some(right)) => right.rules[3],
                    (None, None) => Stroke::default(),
                };
                if edge.width > 0 {
                    row_column_rules[row][boundary - 1] = edge;
                    column_gaps[boundary - 1] = column_gaps[boundary - 1].max(edge.width as f32);
                }
            }
        }
    }
    let mut row_horizontal_rules = vec![vec![Stroke::default(); columns]; rows.saturating_sub(1)];
    let mut horizontal_gaps = vec![spacing[1]; rows.saturating_sub(1)];
    for row in 0..horizontal_gaps.len() {
        if row < grid_rows.start || row + 1 >= grid_rows.end {
            horizontal_gaps[row] = 0.0;
        }
    }
    if !separate {
        horizontal_gaps.fill(0.0);
        for row in 0..rows.saturating_sub(1) {
            if row < grid_rows.start || row + 1 >= grid_rows.end {
                continue;
            }
            for column in 0..columns {
                let below = measured.iter().find(|cell| {
                    cell.row <= row
                        && row < cell.row_end
                        && cell.column <= column
                        && column < cell.column + cell.span
                });
                let above = measured.iter().find(|cell| {
                    cell.row <= row + 1
                        && row + 1 < cell.row_end
                        && cell.column <= column
                        && column < cell.column + cell.span
                });
                // Rows are stored top-to-bottom. Keep the lower cell's top
                // edge, matching CRE's top/left ownership across row breaks.
                let edge = match (below, above) {
                    (Some(below), Some(above)) if below.element == above.element => {
                        Stroke::default()
                    }
                    (Some(_), Some(above)) => above.rules[0],
                    (Some(_), None) => Stroke::default(),
                    (None, Some(above)) => above.rules[0],
                    (None, None) => Stroke::default(),
                };
                row_horizontal_rules[row][column] = edge;
                horizontal_gaps[row] = horizontal_gaps[row].max(edge.width as f32);
            }
        }
    }
    let horizontal_insets = border[3].width as f32
        + border[1].width as f32
        + root_padding[3]
        + root_padding[1]
        + column_gaps.iter().sum::<f32>()
        + if separate { 2.0 * spacing[0] } else { 0.0 };
    // A colspan contributes its intrinsic demand across all covered tracks.
    // Overlapping spans add only the still-unmet deficit, preserving each
    // earlier minimum instead of assigning every span to its first column.
    for cell in &measured {
        let track_width = column_natural[cell.column..cell.column + cell.span]
            .iter()
            .sum::<f32>()
            + column_gaps[cell.column..cell.column + cell.span.saturating_sub(1)]
                .iter()
                .sum::<f32>();
        let demand = cell.natural_width + cell.padding[1] + cell.padding[3];
        let deficit = (demand - track_width).max(0.0);
        if deficit > 0.0 {
            let share = deficit / cell.span as f32;
            for track in &mut column_natural[cell.column..cell.column + cell.span] {
                *track += share;
            }
        }
    }
    let available_tracks = width as f32 - margin[1] - margin[3] - horizontal_insets;
    let minimum_tracks = column_minimum.iter().sum::<f32>();
    let requested_tracks = root
        .image_width
        .and_then(ImageLength::css_length)
        .map(|length| length.box_pixels_with_settings(width, &settings) - horizontal_insets);
    let explicit_table_width = requested_tracks.is_some();
    if !available_tracks.is_finite() || available_tracks < minimum_tracks && !explicit_table_width {
        reject_plan!();
    }
    if requested_tracks.is_some_and(|requested| !requested.is_finite()) {
        reject_plan!();
    }
    let track_limit = requested_tracks
        .map(|requested| {
            requested
                .max(minimum_tracks)
                .min(available_tracks.max(minimum_tracks))
        })
        .unwrap_or(available_tracks);
    let natural_tracks = column_natural.iter().sum::<f32>();
    let resolved_tracks = if let Some(tracks) = table.inline_tracks {
        if tracks.columns != columns {
            reject_plan!();
        }
        Some(
            tracks.widths[..columns]
                .iter()
                .map(|&width| width as f32)
                .collect::<Vec<_>>(),
        )
    } else {
        None
    };
    let mut track_widths = resolved_tracks
        .clone()
        .unwrap_or_else(|| column_natural.clone());
    if resolved_tracks.is_some() {
        if track_widths.iter().sum::<f32>() > available_tracks
            || track_widths
                .iter()
                .zip(&column_minimum)
                .any(|(width, min)| width < min)
        {
            reject_plan!();
        }
    } else if natural_tracks > track_limit {
        let minimum = minimum_tracks;
        let demand: Vec<_> = column_natural
            .iter()
            .zip(&column_minimum)
            .map(|(natural, min)| (natural - min).max(0.0))
            .collect();
        let extra = track_limit - minimum;
        let total_demand = demand.iter().sum::<f32>();
        for index in 0..columns {
            track_widths[index] = column_minimum[index]
                + if total_demand > 0.0 {
                    extra * demand[index] / total_demand
                } else {
                    extra / columns as f32
                };
        }
    } else if requested_tracks.is_some() && natural_tracks < track_limit {
        let extra = track_limit - natural_tracks;
        for index in 0..columns {
            track_widths[index] = column_natural[index]
                + if natural_tracks > 0.0 {
                    extra * column_natural[index] / natural_tracks
                } else {
                    extra / columns as f32
                };
        }
    }
    // Lay out each cell at its computed track width and derive independent row
    // baselines. This keeps wrapped cell text source-mapped to its original block.
    let mut nested_plans = Vec::new();
    for cell in &mut measured {
        let row = cell.row;
        let content_width = track_widths[cell.column..cell.column + cell.span]
            .iter()
            .sum::<f32>()
            + column_gaps[cell.column..cell.column + cell.span.saturating_sub(1)]
                .iter()
                .sum::<f32>();
        let cell_border_width_px = content_width.ceil().max(1.0) as u32;
        cell.padding = cell.base_padding;
        let style = &styles[cell.element];
        compensate_negative_cell_indent(
            style,
            &mut cell.padding,
            cell_border_width_px,
            rtl,
            settings,
        );
        let content_width = content_width - cell.padding[1] - cell.padding[3];
        let text_width = content_width - cell.gutter;
        if !text_width.is_finite() || text_width < 1.0 {
            reject_plan!();
        }
        let cell_images = cell_images(table, images, cell.cell, &cell.range, text_width, settings);
        let cell_flow = cell_flow(
            table,
            cell.cell,
            &cell.range,
            block_margins,
            block_margin_slots,
            normal_gap,
            settings,
            source,
            styles,
            style,
            text_width.ceil().max(1.0) as u32,
        )?;
        cell.padding[0] += cell_flow.outer_vertical_edges[0];
        cell.padding[2] += cell_flow.outer_vertical_edges[1];
        let nested_floats_result = cell_nested_raster_floats(&cell_images, &cell.range);
        let nested_floats = nested_floats_result?;
        let nested_children = nested_children_for_cell(table, cell.cell);
        let nested_grid_only = !nested_children.is_empty();
        if nested_grid_only && cell.inline_block_row.is_some() {
            reject_plan!();
        }
        let mut nested_projection = if nested_grid_only {
            Some(nested_cell_projection(
                block,
                source,
                cell.element,
                &cell.range,
                &nested_children,
                joined_decorations,
            )?)
        } else {
            None
        };
        let mut inline_boxes: Vec<_> = cell_images
            .iter()
            .filter(|image| image.nested_float.is_none())
            .map(|image| image.item.clone())
            .collect();
        inline_boxes.extend(cell_flow.items.iter().cloned());
        inline_boxes.sort_by_key(|item| item.index);
        let generated: Vec<_> = block
            .generated
            .iter()
            .filter_map(|run| {
                let bytes = super::intersection(&run.bytes, &cell.range)?;
                Some(crate::book_style::pseudo::Run {
                    bytes: bytes.start - cell.range.start..bytes.end - cell.range.start,
                    style: run.style,
                    host: run.host,
                })
            })
            .collect();
        let child_ruby = cell_ruby(block, &cell.range)?;
        let cell_width = text_width.ceil().max(1.0) as u32;
        let indent =
            LineIndent::resolve_with_settings(style, cell_border_width_px, cell_width, settings, 0);
        let has_text_float = if cell.inline_block_row.is_none() && !nested_grid_only {
            let text = block.text.get(cell.range.clone())?;
            let child = block.text_fragment(cell.element, text, slice_runs(block, &cell.range, 0));
            super::text_float_candidates(&child, source, styles, &cell_flow.breaks)
                .is_some_and(|candidates| !candidates.is_empty())
        } else {
            false
        };
        let has_generated_content = cell.inline_block_row.is_none()
            && !nested_grid_only
            && cell_has_generated_content(
                block,
                source,
                cell.element,
                &cell.range,
                styles,
                joined_decorations,
            );
        let constrained_inline_box = cell.inline_block_row.is_none()
            && style.display == Display::InlineBlock
            && (style
                .image_width
                .is_some_and(|value| !matches!(value, ImageLength::Auto))
                || style.min_width.is_some()
                || style.image_min_width.is_some()
                || style
                    .image_max_width
                    .is_some_and(|value| !matches!(value, ImageLength::Auto))
                || style
                    .image_height
                    .is_some_and(|value| !matches!(value, ImageLength::Auto))
                || style
                    .min_height
                    .is_some_and(|value| !matches!(value, ImageLength::Auto))
                || style
                    .image_max_height
                    .is_some_and(|value| !matches!(value, ImageLength::Auto)));
        let expected_ruby_count = child_ruby
            .iter()
            .filter(|annotation| !styles[annotation.element].flow.suppressed)
            .count();
        let mut nested_float_extent = 0.0_f32;
        let mut nested_float_placements = Vec::new();
        let standalone_float_flow = if cell.inline_block_row.is_none()
            && !nested_grid_only
            && (style.display == Display::InlineBlock || has_text_float || has_generated_content)
        {
            let require_flow = style.display == Display::InlineBlock || has_text_float;
            inline_block_table_cell_layout(
                context,
                fonts,
                block,
                source,
                cell.element,
                cell.element,
                require_flow,
                &cell.range,
                cell.projected_text.as_deref(),
                text_width.ceil().max(1.0) as u32,
                cell_border_width_px,
                settings,
                styles,
                user_rules,
                &cell_images,
                &cell_flow,
                joined_decorations,
            )
        } else {
            None
        };
        let (mut layout, ruby, mut inner_inline_text) = if nested_grid_only {
            let projection = nested_projection.take()?;
            let projected_host_images = project_nested_cell_images(
                &cell_images,
                &cell.range,
                &nested_children,
                &projection,
            )?;
            let projected_host_flow_items = project_nested_cell_flow_items(
                &cell_flow,
                &cell.range,
                &nested_children,
                &projection,
                &projected_host_images,
            )?;
            let mut child = block
                .text_fragment(cell.element, &projection.text, projection.runs.clone())
                .with_joined_ruby(projection.ruby.clone())
                .with_text_backgrounds(projection.backgrounds.clone());
            child.generated = &projection.generated;
            child.first_letter = projection.first_letter.clone();
            let mut nested_items = Vec::with_capacity(nested_children.len());
            let mut nested_flow_boxes = Vec::with_capacity(nested_children.len());
            let mut cell_nested_plans = Vec::with_capacity(nested_children.len());
            let mut leading_table_margins = Vec::new();
            let mut trailing_table_margins = Vec::new();
            for (index, nested_child) in nested_children.iter().enumerate() {
                let nested_child = *nested_child;
                let mut child_plan = nested_table_plan(
                    context,
                    fonts,
                    block,
                    source,
                    nested_child,
                    images,
                    text_width.ceil().max(1.0) as u32,
                    settings,
                    styles,
                    user_rules,
                    block_margins,
                    block_margin_slots,
                    normal_gap,
                    joined_decorations,
                )?;
                if child_plan.margin[0] < 0.0 {
                    if child_plan.margin[0] < -(settings.text_height() as f32) {
                        return None;
                    }
                    let margin = move_table_top_margin_to_host_flow(&mut child_plan)?;
                    leading_table_margins.push((index, margin));
                }
                if child_plan.margin[2] < 0.0 {
                    if child_plan.margin[2] < -(settings.text_height() as f32) {
                        return None;
                    }
                    let margin = move_table_bottom_margin_to_host_flow(&mut child_plan)?;
                    trailing_table_margins.push((index, margin));
                }
                rebase_plan_sources(&mut child_plan, nested_child.range.start)?;
                let mut item = child_plan.item.clone();
                item.index = *projection.item_indexes.get(index)?;
                nested_items.push(item.clone());
                let child_text = std::mem::replace(&mut child_plan.text, empty_inline_text());
                let text_box = TextBox {
                    source: nested_child.range.clone(),
                    layout: Layout::new(),
                    ruby: Vec::new(),
                    x: 0.0,
                    y: 0.0,
                    size: [item.width, item.height],
                    padding: [0.0; 4],
                    outer_hit_expansion: [0.0; 4],
                    border: [Stroke::default(); 4],
                    margin: [0.0; 4],
                    gray: None,
                    floating: false,
                    inline_images: Vec::new(),
                    nested_raster_floats: Vec::new(),
                    cell_decorations: Vec::new(),
                    inner_inline_text: Some(Box::new(child_text)),
                };
                nested_flow_boxes.push(Some(super::NestedFlowBox {
                    child_index: index,
                    source_offset: item.index,
                    element: nested_child.table.element,
                    item,
                    text_box,
                }));
                cell_nested_plans.push(NestedGridPlan {
                    host_range: cell.range.clone(),
                    child_range: nested_child.range.clone(),
                    item_id: 0,
                    plan: Box::new(child_plan),
                });
            }

            leading_table_margins.extend(
                projected_host_flow_items
                    .leading_child_offsets
                    .iter()
                    .copied(),
            );

            let nested_layout = nested_grid_cell_layout(
                context,
                fonts,
                &child,
                &projection.inline_text,
                source,
                cell.element,
                text_width.ceil().max(1.0) as u32,
                cell_border_width_px,
                style,
                &nested_items,
                &projection.item_indexes,
                &nested_children
                    .iter()
                    .map(|nested_child| nested_child.table.element)
                    .collect::<Vec<_>>(),
                &projection.item_indexes,
                &mut nested_flow_boxes,
                &projected_host_images,
                &projected_host_flow_items.items,
                &cell_flow.slots,
                &nested_floats,
                &projected_host_flow_items.negative_offsets,
                &leading_table_margins,
                &trailing_table_margins,
                &projection.decorations,
                Some(&mut cell.markers),
                settings,
                styles,
                user_rules,
            );
            let (layout, ruby, mut inner, _, raster_placements, flow_placements, extent) =
                nested_layout?;
            nested_float_extent = extent;
            nested_float_placements = raster_placements;
            for (index, nested_plan) in cell_nested_plans.iter_mut().enumerate() {
                if let Some(flow_box) = nested_flow_boxes.get_mut(index)?.take() {
                    let box_id = inner.boxes.len();
                    inner.boxes.push(flow_box.text_box);
                    nested_plan.host_range = cell.range.clone();
                    nested_plan.item_id = u64::try_from(box_id).ok()?;
                }
            }
            for placement in flow_placements {
                let nested_plan = cell_nested_plans.get_mut(placement.child_index)?;
                if let Some(host_range) = placement.host_range {
                    nested_plan.host_range = host_range;
                }
                nested_plan.item_id = placement.item_id;
            }
            nested_plans.extend(cell_nested_plans);
            (layout, ruby, Some(inner))
        } else if let Some(inline_block_row) = cell.inline_block_row {
            let Some((layout, inner, ruby, text_float_extent, raster_placements)) =
                inline_block_table_cell_layout(
                    context,
                    fonts,
                    block,
                    source,
                    cell.element,
                    cell.element,
                    false,
                    &cell.range,
                    cell.projected_text.as_deref(),
                    text_width.ceil().max(1.0) as u32,
                    cell_border_width_px,
                    settings,
                    styles,
                    user_rules,
                    &cell_images,
                    &cell_flow,
                    joined_decorations,
                )
            else {
                return None;
            };
            nested_float_extent = nested_float_extent.max(text_float_extent);
            nested_float_placements = raster_placements;
            if ruby.len() + nested_ruby_count(&inner) != expected_ruby_count {
                reject_plan!();
            }
            (layout, ruby, Some(inner))
        } else if let Some((layout, inner, ruby, text_float_extent, raster_placements)) =
            standalone_float_flow
        {
            nested_float_extent = text_float_extent;
            nested_float_placements = raster_placements;
            if ruby.len() + nested_ruby_count(&inner) != expected_ruby_count {
                reject_plan!();
            }
            (layout, ruby, Some(inner))
        } else if !nested_floats.is_empty() {
            let mut child = block
                .text_fragment(
                    cell.element,
                    &block.text[cell.range.clone()],
                    slice_runs(block, &cell.range, 0),
                )
                .with_joined_ruby(child_ruby)
                .with_text_backgrounds(cell_text_backgrounds(block, &cell.range));
            child.first_letter = cell_first_letter(block, &cell.range)?;
            child.generated = &generated;
            let indent_ranges = super::paragraph_indent_ranges(
                &child,
                cell.element,
                source,
                styles,
                cell_border_width_px,
                cell_width,
                settings,
                style,
                indent,
                false,
            )?;
            let (layout, ruby, placements, extent) = super::layout_with_nested_raster_floats(
                context,
                fonts,
                &child,
                source,
                styles,
                text_width.ceil().max(1.0) as u32,
                settings,
                indent,
                user_rules,
                &inline_boxes,
                &nested_floats,
                &indent_ranges,
                None,
            )?;
            nested_float_extent = extent;
            nested_float_placements = placements;
            (layout, ruby, None)
        } else {
            let mut child = block
                .text_fragment(
                    cell.element,
                    &block.text[cell.range.clone()],
                    slice_runs(block, &cell.range, 0),
                )
                .with_joined_ruby(child_ruby)
                .with_text_backgrounds(cell_text_backgrounds(block, &cell.range));
            let first_letter = cell_first_letter(block, &cell.range);
            child.first_letter = first_letter?;
            child.generated = &generated;
            let generated_result = generated_plan_for_cell(
                context,
                fonts,
                &mut child,
                source,
                cell.element,
                &cell.range,
                text_width.ceil().max(1.0) as u32,
                settings,
                styles,
                user_rules,
                joined_decorations,
                None,
            );
            if let Some(mut generated_plan) = generated_result? {
                let inline_image_boxes = cell_images
                    .iter()
                    .filter(|image| image.nested_float.is_none())
                    .map(|image| {
                        let source_offset = image.source_offset.checked_sub(cell.range.start)?;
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
                generated_plan
                    .text
                    .attach_inline_images(&inline_image_boxes)?;
                let image_events = inline_image_boxes
                    .iter()
                    .map(|image| {
                        let mut item = image.item.clone();
                        item.index = generated_plan.artwork_offset(
                            source,
                            image.element,
                            image.source_offset,
                        );
                        (image.element, image.source_offset, item)
                    })
                    .collect();
                let mut generated_items = generated_plan.order_image_items(source, image_events)?;
                for item in &cell_flow.items {
                    let mut item = item.clone();
                    item.index = generated_plan
                        .layout_offset(item.index, crate::flow_projection::Affinity::After)?;
                    if generated_items
                        .iter()
                        .any(|existing| existing.index == item.index)
                    {
                        reject_plan!();
                    }
                    generated_items.push(item);
                }
                generated_items.sort_by_key(|item| item.index);
                let projected_ruby = super::projected_ruby(&child, &generated_plan.text)?;
                let mut host = child
                    .text_fragment(
                        cell.element,
                        &generated_plan.text.text,
                        std::mem::take(&mut generated_plan.runs),
                    )
                    .with_joined_ruby(projected_ruby);
                host.generated = &generated_plan.typography;
                if let Some(letter) = &child.first_letter {
                    let letter_start = generated_plan.layout_offset(
                        letter.bytes.start,
                        crate::flow_projection::Affinity::After,
                    )?;
                    let letter_end = generated_plan.layout_offset(
                        letter.bytes.end,
                        crate::flow_projection::Affinity::Before,
                    )?;
                    if letter_start >= letter_end {
                        reject_plan!();
                    }
                    host.first_letter = Some(crate::book_style::pseudo::LetterRun {
                        bytes: letter_start..letter_end,
                        ..letter.clone()
                    });
                }
                host.text_backgrounds = projected_cell_text_backgrounds(
                    &cell_text_backgrounds(block, &cell.range),
                    &generated_plan.text,
                );
                let alignment_ranges = if matches!(
                    settings.alignment,
                    crate::TextAlignment::Publisher | crate::TextAlignment::FootnoteJustify
                ) {
                    super::paragraph_alignment_ranges(&host, cell.element, source, styles)
                } else {
                    Vec::new()
                };
                let indent_ranges = super::paragraph_indent_ranges(
                    &host,
                    cell.element,
                    source,
                    styles,
                    cell_border_width_px,
                    cell_width,
                    settings,
                    style,
                    indent,
                    false,
                )?;
                let (layout, ruby) = layout_with_images_and_alignment_and_indent_ranges(
                    context,
                    fonts,
                    &host,
                    text_width.ceil().max(1.0) as u32,
                    settings,
                    styles,
                    &generated_items,
                    indent,
                    user_rules,
                    None,
                    &alignment_ranges,
                    &indent_ranges,
                );
                (layout, ruby, Some(generated_plan.text))
            } else {
                let alignment_ranges = if matches!(
                    settings.alignment,
                    crate::TextAlignment::Publisher | crate::TextAlignment::FootnoteJustify
                ) {
                    super::paragraph_alignment_ranges(&child, cell.element, source, styles)
                } else {
                    Vec::new()
                };
                let indent_ranges = super::paragraph_indent_ranges(
                    &child,
                    cell.element,
                    source,
                    styles,
                    cell_border_width_px,
                    cell_width,
                    settings,
                    style,
                    indent,
                    cell.projected_text.is_none()
                        && inline_boxes.is_empty()
                        && !cell_has_generated_content(
                            block,
                            source,
                            cell.element,
                            &cell.range,
                            styles,
                            joined_decorations,
                        ),
                );
                let indent_ranges = indent_ranges?;
                let (layout, ruby) = layout_with_images_and_alignment_and_indent_ranges(
                    context,
                    fonts,
                    &child,
                    text_width.ceil().max(1.0) as u32,
                    settings,
                    styles,
                    &inline_boxes,
                    indent,
                    user_rules,
                    None,
                    &alignment_ranges,
                    &indent_ranges,
                );
                (layout, ruby, None)
            }
        };
        let mut ruby = ruby;
        let can_shift_negative_offsets = cell.inline_block_row.is_none()
            && inner_inline_text.is_none()
            && style.display != Display::InlineBlock
            && raster_floats_follow_negative_gaps(
                &cell_flow,
                &nested_float_placements,
                nested_floats.len(),
            );
        if !cell_flow.negative_offsets.is_empty()
            && !can_shift_negative_offsets
            && inner_inline_text.is_none()
        {
            reject_plan!();
        }
        if can_shift_negative_offsets {
            for &(id, requested, source_offset) in &cell_flow.negative_offsets {
                let (anchor, offset) = layout.shift_lines_after_inline_box(id, requested)?;
                for overlay in &mut ruby {
                    if overlay.line > anchor {
                        overlay.y += offset;
                        overlay.top += offset;
                        overlay.bottom += offset;
                    }
                }
                for placement in nested_float_placements
                    .iter_mut()
                    .filter(|placement| placement.source_offset > source_offset)
                {
                    placement.outer_top += offset;
                    placement.content_top += offset;
                    placement.outer_bottom += offset;
                }
            }
            if !nested_float_placements.is_empty() {
                nested_float_extent = nested_float_placements
                    .iter()
                    .map(|placement| placement.outer_bottom)
                    .fold(0.0_f32, f32::max);
            }
        }
        let placed_ruby_count =
            ruby.len() + inner_inline_text.as_ref().map_or(0, nested_ruby_count);
        if cell.inline_block_row.is_none()
            && (nested_grid_only
                || !nested_floats.is_empty()
                || constrained_inline_box
                || has_text_float)
            && placed_ruby_count != expected_ruby_count
        {
            reject_plan!();
        }
        if let Some(inner) = &mut inner_inline_text {
            if !nested_grid_only {
                place_inline_block_table_children(inner, &layout, cell.range.start, 0)?;
                for line in layout.lines() {
                    for position in inner.nested_image_positions(&line) {
                        let image = cell_images
                            .iter()
                            .find(|image| image.illustration == position.illustration)?;
                        let after_gap = if position.rtl {
                            position.width - image.display.0 as f32
                        } else {
                            0.0
                        };
                        cell.nested_images.push(ImagePlacement {
                            id: position.illustration,
                            x: position.x + after_gap.max(0.0),
                            y: position.y,
                            display: image.display,
                            float_decoration: image.nested_float.map(|nested| {
                                FloatDecorationPlacement::around_content(
                                    nested.spec,
                                    position.x + after_gap.max(0.0),
                                    position.y,
                                    image.display.1 as f32,
                                )
                            }),
                        });
                    }
                }
            }
        }
        for placement in nested_float_placements {
            let image = cell_images
                .iter()
                .find(|image| image.illustration == placement.illustration)?;
            cell.nested_images.push(ImagePlacement {
                id: placement.illustration,
                x: placement.content_left as f32,
                y: placement.content_top,
                display: image.display,
                float_decoration: Some(FloatDecorationPlacement {
                    spec: placement.spec,
                    outer_left: placement.outer_left as f32,
                    outer_top: placement.outer_top,
                    outer_bottom: placement.outer_bottom,
                }),
            });
        }
        if layout.len() == 0 {
            if !cell.range.is_empty()
                && cell.inline_block_row.is_none()
                && inner_inline_text.is_none()
            {
                reject_plan!();
            }
            let natural_height = cell_images
                .iter()
                .map(|image| image.display.1 as f32)
                .fold(0.0, f32::max)
                .max(nested_float_extent)
                .max(inner_inline_text.as_ref().map_or(0.0, |inner| {
                    inner
                        .boxes
                        .iter()
                        .map(|child| child.content_height())
                        .fold(0.0, f32::max)
                }))
                .max(
                    cell.markers
                        .iter()
                        .map(|marker| marker.size * settings.line_height.max(1.0))
                        .fold(0.0, f32::max),
                );
            cell.height = if cell.inline_block_row.is_some() {
                natural_height
            } else {
                inline_block_cell_height(
                    style,
                    natural_height,
                    cell.base_padding,
                    cell_flow.outer_vertical_edges,
                    settings.text_height(),
                    settings,
                    separate,
                    cell.rules,
                    crate::float_layout::definite_image_percentage_height(
                        source,
                        styles,
                        cell.element,
                        width,
                        settings,
                    ),
                )?
            };
            cell.base = cell.height;
            if cell.row_end == row + 1 || cell.alignment == CellAlignment::Baseline {
                row_baselines[row] = row_baselines[row].max(cell.base + cell.padding[0]);
            }
            if cell.row_end == row + 1 {
                row_baseline_singles[row] =
                    row_baseline_singles[row].max(cell.base + cell.padding[0]);
                row_belows[row] = row_belows[row].max(cell.padding[2]);
                if cell.alignment == CellAlignment::Baseline {
                    row_has_single_baseline[row] = true;
                }
                row_heights[row] =
                    row_heights[row].max(cell.padding[0] + cell.height + cell.padding[2]);
            }
            cell.images = cell_images;
            cell.ruby = ruby;
            cell.inner_inline_text = inner_inline_text;
            cell.layout = Some(layout);
            continue;
        }
        if layout.height() >= settings.text_height() as f32 && cell.inline_block_row.is_none() {
            reject_plan!();
        }
        let marker_height = cell
            .markers
            .iter()
            .map(|marker| marker.size * settings.line_height.max(1.0))
            .fold(0.0, f32::max);
        cell.height = if cell.inline_block_row.is_some() {
            layout.height().max(marker_height).max(nested_float_extent)
        } else {
            inline_block_cell_height(
                style,
                layout.height().max(marker_height).max(nested_float_extent),
                cell.base_padding,
                cell_flow.outer_vertical_edges,
                settings.text_height(),
                settings,
                separate,
                cell.rules,
                crate::float_layout::definite_image_percentage_height(
                    source,
                    styles,
                    cell.element,
                    width,
                    settings,
                ),
            )?
        };
        // An inline table's baseline follows its last row. For a multiline
        // cell in that row, align to the final text line rather than the
        // first line so adjacent paragraph text shares the table's baseline.
        cell.base = layout.last_baseline().unwrap_or(cell.height);
        // Retain a stable text baseline for inline co-flow even when every
        // cell requests top, middle or bottom alignment. The alignment offset
        // below is then distributed inside that row's measured track.
        if cell.row_end == row + 1 || cell.alignment == CellAlignment::Baseline {
            row_baselines[row] = row_baselines[row].max(cell.base + cell.padding[0]);
        }
        if cell.row_end == row + 1 {
            row_baseline_singles[row] = row_baseline_singles[row].max(cell.base + cell.padding[0]);
            row_belows[row] = row_belows[row].max(cell.height - cell.base + cell.padding[2]);
            if cell.alignment == CellAlignment::Baseline {
                row_has_single_baseline[row] = true;
            }
            row_heights[row] =
                row_heights[row].max(cell.padding[0] + cell.height + cell.padding[2]);
        }
        cell.images = cell_images;
        cell.ruby = ruby;
        cell.inner_inline_text = inner_inline_text;
        cell.layout = Some(layout);
    }
    for row in 0..rows {
        let baseline = if row_has_single_baseline[row] {
            row_baselines[row]
        } else {
            row_baseline_singles[row]
        };
        row_heights[row] = row_heights[row].max(baseline + row_belows[row]);
    }
    let mut spanning_cells: Vec<_> = measured
        .iter()
        .filter(|cell| cell.row_end > cell.row + 1)
        .collect();
    spanning_cells.sort_unstable_by_key(|cell| cell.row_end - cell.row);
    // CRE keeps row-spanning cells out of single-row height measurement, then
    // distributes any remaining height across their covered rows, giving early
    // rows the first whole-pixel remainder (`lvrend.cpp:1853–1934`).
    for cell in spanning_cells {
        let end = cell.row_end - 1;
        let available = row_heights[cell.row..cell.row_end].iter().sum::<f32>()
            + horizontal_gaps[cell.row..end].iter().sum::<f32>();
        let required = cell.padding[0] + cell.height + cell.padding[2];
        let deficit = (required - available).max(0.0);
        if deficit > 0.0 {
            let tracks = &mut row_heights[cell.row..cell.row_end];
            let share = (deficit / tracks.len() as f32).floor();
            let mut remainder = deficit - share * tracks.len() as f32;
            for track in tracks {
                let first = remainder.min(1.0);
                *track += share + first;
                remainder -= first;
            }
        }
    }
    let grid_top_inset =
        border[0].width as f32 + root_padding[0] + if separate { spacing[1] } else { 0.0 };
    let grid_bottom_inset =
        border[2].width as f32 + root_padding[2] + if separate { spacing[1] } else { 0.0 };
    let row_height = |range: Range<usize>| row_heights[range].iter().sum::<f32>();
    let row_gap = |range: Range<usize>| {
        horizontal_gaps
            .get(range)
            .map_or(0.0, |gaps| gaps.iter().sum::<f32>())
    };
    let grid_height =
        row_height(grid_rows.clone()) + row_gap(grid_rows.start..grid_rows.end.saturating_sub(1));
    let top_caption_height =
        row_height(0..grid_rows.start) + row_gap(0..grid_rows.start.saturating_sub(1));
    let bottom_caption_height =
        row_height(grid_rows.end..rows) + row_gap(grid_rows.end..rows.saturating_sub(1));
    let total_height = top_caption_height
        + grid_top_inset
        + grid_height
        + grid_bottom_inset
        + bottom_caption_height;
    let outer_width = horizontal_insets + track_widths.iter().sum::<f32>() + margin[1] + margin[3];
    let total_width = outer_width - margin[1] - margin[3];
    let outer_height = total_height + margin[0] + margin[2];
    if !total_height.is_finite()
        || !outer_width.is_finite()
        || outer_width <= 0.0
        || !outer_height.is_finite()
        || outer_height <= 0.0
        || total_height >= settings.text_height() as f32
        || outer_width > width as f32
        || outer_height >= settings.text_height() as f32
    {
        reject_plan!();
    }
    let mut row_tops = Vec::with_capacity(rows);
    let mut y = 0.0;
    for row in 0..rows {
        if row == grid_rows.start {
            y += grid_top_inset;
        }
        if row == grid_rows.end {
            y += grid_bottom_inset;
        }
        row_tops.push(y);
        y += row_heights[row];
        if let Some(gap) = horizontal_gaps.get(row) {
            y += gap;
        }
    }
    let grid_frame = row_tops[grid_rows.start] - grid_top_inset
        ..row_tops[grid_rows.end - 1] + row_heights[grid_rows.end - 1] + grid_bottom_inset;
    let total_width = horizontal_insets + track_widths.iter().sum::<f32>();
    if total_width > width as f32 && !explicit_table_width {
        reject_plan!();
    }
    let mut vertical_positions = Vec::with_capacity(rows * columns.saturating_sub(1));
    for row in 0..rows {
        for boundary in 1..columns {
            let edge = row_column_rules[row][boundary - 1];
            if edge.width == 0 {
                continue;
            }
            let mut x = border[3].width as f32 + root_padding[3] + spacing[0];
            for prior in 0..boundary {
                x += track_widths[prior];
                if prior + 1 < boundary {
                    x += column_gaps[prior];
                }
            }
            x += column_gaps[boundary - 1] - edge.width as f32;
            vertical_positions.push((x, row_tops[row]..row_tops[row] + row_heights[row], edge));
        }
    }
    let mut horizontal_positions = Vec::with_capacity((rows - 1) * columns);
    for row in 0..rows.saturating_sub(1) {
        let mut x = border[3].width as f32 + root_padding[3] + spacing[0];
        for column in 0..columns {
            let edge = row_horizontal_rules[row][column];
            if edge.width > 0 {
                let segment_width =
                    track_widths[column] + column_gaps.get(column).copied().unwrap_or_default();
                horizontal_positions.push((
                    x,
                    segment_width,
                    row_tops[row] + row_heights[row],
                    edge,
                ));
            }
            x += track_widths[column];
            if column + 1 < columns {
                x += column_gaps[column];
            }
        }
    }

    let mut outer_border_segments = Vec::new();
    if !separate {
        for cell in &measured {
            let x = border[3].width as f32
                + root_padding[3]
                + spacing[0]
                + track_widths[..cell.column].iter().sum::<f32>()
                + column_gaps[..cell.column].iter().sum::<f32>();
            let cell_width = track_widths[cell.column..cell.column + cell.span]
                .iter()
                .sum::<f32>()
                + column_gaps[cell.column..cell.column + cell.span.saturating_sub(1)]
                    .iter()
                    .sum::<f32>();
            let cell_bottom =
                row_tops[cell.row..cell.row_end].last()? + row_heights[cell.row_end - 1];
            let is_caption = caption_cells.contains(&cell.cell);
            if (cell.row == grid_rows.start || is_caption) && cell.rules[0].width > 0 {
                outer_border_segments.push(OuterBorderSegment {
                    side: 0,
                    start: x,
                    end: x + cell_width,
                    edge: if is_caption {
                        row_tops[cell.row]
                    } else {
                        grid_frame.start
                    },
                    stroke: cell.rules[0],
                });
            }
            if cell.column + cell.span == columns && cell.rules[1].width > 0 {
                outer_border_segments.push(OuterBorderSegment {
                    side: 1,
                    start: row_tops[cell.row],
                    end: cell_bottom,
                    edge: 0.0,
                    stroke: cell.rules[1],
                });
            }
            if (cell.row_end == grid_rows.end || is_caption) && cell.rules[2].width > 0 {
                outer_border_segments.push(OuterBorderSegment {
                    side: 2,
                    start: x,
                    end: x + cell_width,
                    edge: if is_caption {
                        cell_bottom
                    } else {
                        grid_frame.end
                    },
                    stroke: cell.rules[2],
                });
            }
            if cell.column == 0 && cell.rules[3].width > 0 {
                outer_border_segments.push(OuterBorderSegment {
                    side: 3,
                    start: row_tops[cell.row],
                    end: cell_bottom,
                    edge: 0.0,
                    stroke: cell.rules[3],
                });
            }
        }
    }

    let mut boxes = Vec::with_capacity(measured.len());
    let mut image_positions = Vec::new();
    let mut marker_positions = Vec::new();
    let mut ruby_positions = Vec::new();
    for mut cell in measured {
        let layout = cell.layout.take()?;
        let cell_left = border[3].width as f32
            + root_padding[3]
            + spacing[0]
            + track_widths[..cell.column].iter().sum::<f32>()
            + column_gaps[..cell.column].iter().sum::<f32>();
        let span_width = track_widths[cell.column..cell.column + cell.span]
            .iter()
            .sum::<f32>()
            + column_gaps[cell.column..cell.column + cell.span.saturating_sub(1)]
                .iter()
                .sum::<f32>();
        let span_height = row_heights[cell.row..cell.row_end].iter().sum::<f32>()
            + horizontal_gaps[cell.row..cell.row_end.saturating_sub(1)]
                .iter()
                .sum::<f32>();
        let free_height = (span_height - cell.padding[0] - cell.padding[2] - cell.height).max(0.0);
        let text_y = row_tops[cell.row]
            + match cell.alignment {
                CellAlignment::Baseline => row_baselines[cell.row] - cell.base,
                CellAlignment::Top => cell.padding[0],
                CellAlignment::Middle => cell.padding[0] + (free_height / 2.0).floor(),
                CellAlignment::Bottom => cell.padding[0] + free_height,
            };
        let mut box_padding = cell.padding;
        let cell_border = if separate {
            cell.rules
        } else {
            [Stroke::default(); 4]
        };
        if separate {
            for (side, edge) in cell_border.iter().enumerate() {
                box_padding[side] = (box_padding[side] - edge.width as f32).max(0.0);
            }
        }
        // Outside markers reserve a logical leading gutter. Extend the text
        // box padding on that side so backgrounds and hit bounds cover the
        // complete cell while glyphs still use the narrower measured layout.
        if rtl {
            box_padding[1] += cell.gutter;
        } else {
            box_padding[3] += cell.gutter;
        }
        let text_x = cell_left + cell.padding[3] + if rtl { 0.0 } else { cell.gutter };

        for image in cell
            .images
            .iter()
            .filter(|image| image.nested_float.is_none())
        {
            let position = layout.lines().find_map(|line| {
                line.items().find_map(|item| match item {
                    PositionedLayoutItem::InlineBox(position) if position.id == image.item.id => {
                        Some(position)
                    }
                    _ => None,
                })
            })?;
            let after_gap = if rtl {
                (position.width - image.display.0 as f32).max(0.0)
            } else {
                0.0
            };
            image_positions.push(ImagePlacement {
                id: image.illustration,
                x: text_x + position.x + after_gap,
                y: text_y + position.y,
                display: image.display,
                float_decoration: None,
            });
        }
        for image in cell.nested_images.drain(..) {
            image_positions.push(ImagePlacement {
                x: text_x + image.x,
                y: text_y + image.y,
                float_decoration: image.float_decoration.map(|mut decoration| {
                    decoration.outer_left += text_x;
                    decoration.outer_top += text_y;
                    decoration.outer_bottom += text_y;
                    decoration
                }),
                ..image
            });
        }

        for mut overlay in cell.ruby.drain(..) {
            overlay.x += text_x;
            overlay.y += text_y;
            overlay.top += text_y;
            overlay.bottom += text_y;
            ruby_positions.push(overlay);
        }

        for mut marker in cell.markers.drain(..) {
            let baseline = if let Some(baseline) = marker.baseline {
                baseline
            } else {
                let offset = marker.offset;
                let line = layout
                    .lines()
                    .find(|line| {
                        let range = line.text_range();
                        range.start <= offset && offset < range.end
                    })
                    .or_else(|| {
                        layout
                            .lines()
                            .find(|line| line.text_range().start >= offset)
                    })
                    .or_else(|| layout.lines().last())?;
                line.metrics().baseline
            };
            let depth_before = cell
                .marker_gutters
                .range(..marker.depth)
                .map(|(_, width)| *width)
                .sum::<f32>();
            let own_gutter = cell
                .marker_gutters
                .get(&marker.depth)
                .copied()
                .unwrap_or(0.0);
            let gutter_left = if rtl {
                cell_left + span_width - cell.padding[1] - cell.gutter
            } else {
                cell_left + cell.padding[3]
            };
            let marker_x = if rtl {
                gutter_left + cell.gutter - depth_before - own_gutter + marker.separation
            } else {
                gutter_left + depth_before
            };
            let paint = if matches!(
                marker.kind,
                crate::list_marker::MarkerKind::Disc
                    | crate::list_marker::MarkerKind::Circle
                    | crate::list_marker::MarkerKind::Square
            ) {
                let diameter = marker.width.round().max(1.0);
                let top = (text_y + baseline - marker.size * 0.35 - diameter / 2.0).round();
                super::super::PaintedMarker {
                    x: marker_x,
                    top,
                    bottom: top + diameter,
                    paint: super::super::MarkerPaint::Shape(marker.kind),
                    painted: styles[marker.element].flow.painted,
                }
            } else {
                let layout = marker.layout.take()?;
                let ink = *layout.get(0)?.metrics();
                let y = text_y + baseline - ink.baseline;
                super::super::PaintedMarker {
                    x: marker_x,
                    top: y + ink.content_block_min_coord,
                    bottom: y + ink.content_block_max_coord,
                    paint: super::super::MarkerPaint::Text { y, layout },
                    painted: styles[marker.element].flow.painted,
                }
            };
            marker_positions.push(paint);
        }

        let inline_images = cell
            .images
            .iter()
            .filter(|image| image.nested_float.is_none())
            .map(|image| {
                Some(super::InlineImageRef {
                    id: image.item.id,
                    source_offset: image.source_offset.checked_sub(cell.range.start)?,
                    illustration: image.illustration,
                })
            })
            .collect::<Option<Vec<_>>>()?;
        let cell_decorations = cell_block_background_decorations(
            block,
            source,
            cell.element,
            &cell.range,
            width,
            settings,
            styles,
        );
        boxes.push(TextBox {
            source: cell.range,
            layout,
            ruby: Vec::new(),
            x: text_x,
            y: text_y,
            size: [
                span_width - cell.padding[1] - cell.padding[3] - cell.gutter,
                cell.height,
            ],
            padding: box_padding,
            outer_hit_expansion: [0.0; 4],
            border: cell_border,
            margin: [0.0; 4],
            gray: cell.gray,
            floating: false,
            inline_images,
            nested_raster_floats: Vec::new(),
            cell_decorations,
            inner_inline_text: cell.inner_inline_text.map(Box::new),
        });
    }

    let first = table
        .cells
        .iter()
        .map(|(_, range, _)| range.start)
        .chain(table.captions.iter().map(|caption| caption.range.start))
        .min()?;
    let last = table
        .cells
        .iter()
        .map(|(_, range, _)| range.end)
        .chain(table.captions.iter().map(|caption| caption.range.end))
        .max()?;
    let mut text = InlineText {
        text: String::new(),
        segments: Vec::new(),
        boxes,
        decorations: Vec::new(),
        inline_images: Vec::new(),
        generated: false,
        detached_initial: false,
    };
    let mut runs = Vec::new();
    for source in [0..first, last..block.text.len()] {
        if !source.is_empty() {
            let offset = text.text.len();
            runs.extend(slice_runs(block, &source, offset));
            text.text.push_str(&block.text[source.clone()]);
            text.segments.push(Segment {
                source,
                offset,
                display_end: None,
            });
        }
    }
    // Inline-table alignment follows the final row's shared baseline, measured
    // from the table's content origin and including the top border/padding.
    let baseline_row = grid_rows.end - 1;
    let baseline = row_tops[baseline_row] + row_baselines[baseline_row];
    if text.text.trim().is_empty()
        && images.is_empty()
        && marker_positions.is_empty()
        && !allow_empty_table
    {
        reject_plan!();
    }
    let direct_image_count = images
        .iter()
        .filter(|image| table_directly_owns_image(table, image))
        .count();
    if image_positions.len() != direct_image_count {
        reject_plan!();
    }
    Some(Plan {
        text,
        runs,
        item: InlineBox {
            id: 0,
            index: first,
            kind: InlineBoxKind::InFlow,
            width: outer_width,
            height: outer_height,
            baseline: Some(margin[0] + baseline),
            vertical_align: VerticalAlign::BASELINE,
        },
        element: table.element,
        content_size: [total_width, total_height],
        margin,
        vertical_rules: vertical_positions,
        horizontal_rules: horizontal_positions,
        images: image_positions,
        markers: marker_positions,
        ruby: ruby_positions,
        border,
        outer_border_segments,
        grid_frame,
        background: root.background.filter(|_| root.flow.painted),
        nested: nested_plans,
    })
}

fn cell_images(
    table: &Table,
    images: &[Image],
    cell: Cell,
    range: &Range<usize>,
    max_width: f32,
    settings: Settings,
) -> Vec<CellImage> {
    images
        .iter()
        .filter_map(|image| {
            let source_caption_cell = table.captions.iter().any(|caption| {
                caption.cell == Some(cell)
                    && caption.source_cell == image.cell
                    && caption.range.start <= image.offset
                    && image.offset <= caption.range.end
            });
            ((image.cell == Some(cell)
                || image.cell.is_none()
                    && range.start <= image.offset
                    && image.offset <= range.end
                    && !table.children.iter().any(|child| {
                        child.range.start <= image.offset && image.offset <= child.range.end
                    })
                || source_caption_cell)
                && range.start <= image.offset
                && image.offset <= range.end)
                .then_some(())?;
            let (original_width, original_height) = image.display;
            if original_width == 0 || original_height == 0 {
                return None;
            }
            let gap = if image.nested_float.is_none()
                && image.space_after
                && image.kind != InlineBoxKind::Block
            {
                settings.font_size * 0.25
            } else {
                0.0
            };
            let fit_width = (max_width - gap).max(1.0);
            let scale = (fit_width / original_width as f32).min(1.0);
            let display = (
                (original_width as f32 * scale).round().max(1.0) as u32,
                (original_height as f32 * scale).round().max(1.0) as u32,
            );
            let illustration = usize::try_from(image.id).ok()?;
            Some(CellImage {
                item: InlineBox {
                    id: super::inline_image_item_id(illustration)?,
                    index: image.offset - range.start,
                    kind: image.kind.clone(),
                    width: display.0 as f32 + gap,
                    height: display.1 as f32,
                    baseline: None,
                    vertical_align: image.vertical_align.clone(),
                },
                display,
                element: image.element,
                illustration,
                source_offset: image.offset,
                nested_float: image.nested_float,
            })
        })
        .collect()
}

/// Recompose raster floats at the cell's actual content width. The cell painter
/// carries each resulting box decoration alongside its image so fills and
/// borders remain visible in the compact table path.
fn cell_nested_raster_floats(
    images: &[CellImage],
    range: &Range<usize>,
) -> Option<Vec<super::NestedRasterFloat>> {
    let mut floats = Vec::new();
    for image in images {
        let Some(mut nested) = image.nested_float else {
            continue;
        };
        nested.source_offset = image.source_offset.checked_sub(range.start)?;
        nested.display = image.display;
        floats.push(nested);
    }
    Some(floats)
}

#[cfg(test)]
mod generated_cell_tests {
    use super::{
        generated_decorations_for_cell, generated_edges_for_cell, generated_runs_for_cell,
    };
    use crate::book_style::{
        Style,
        pseudo::{Edge, Generated, Run, Side},
    };
    use crate::source::Source;
    use std::sync::Arc;

    #[test]
    fn generated_typography_is_clipped_and_rebased_per_table_cell() {
        let style = Style::default();
        let input = [
            Run {
                bytes: 1..5,
                style: &style,
                host: Some(2),
            },
            Run {
                bytes: 8..12,
                style: &style,
                host: Some(3),
            },
        ];
        let output = generated_runs_for_cell(&input, &(4..10));

        assert_eq!(output.len(), 2);
        assert_eq!(output[0].bytes, 0..1);
        assert_eq!(output[0].host, Some(2));
        assert_eq!(output[1].bytes, 4..6);
        assert_eq!(output[1].host, Some(3));
    }

    #[test]
    fn generated_pseudo_edges_are_rebased_to_their_identity_mapped_cell() {
        let mut source = Source::parse(
            "<html><body><p id='cell'><span id='host'>left</span> right</p><p id='other'>next</p></body></html>",
        )
        .unwrap();
        let element = |id: &str| {
            source
                .elements
                .iter()
                .position(|element| element.id.as_deref() == Some(id))
                .unwrap()
        };
        let cell = element("cell");
        let host = element("host");
        let other = element("other");
        let text = source.blocks[0].text.clone();
        source.blocks[0].pseudo_edges = vec![
            Edge {
                at: 0,
                host,
                side: Side::Before,
            },
            Edge {
                at: 4,
                host,
                side: Side::After,
            },
            Edge {
                at: text.len(),
                host: other,
                side: Side::Before,
            },
        ]
        .into_boxed_slice();

        let output = generated_edges_for_cell(
            &source.blocks[0].pseudo_edges,
            &text,
            &text,
            &source,
            cell,
            &(0..4),
        )
        .unwrap();

        assert_eq!(output.len(), 2);
        assert_eq!(output[0].at, 0);
        assert_eq!(output[0].host, host);
        assert!(matches!(output[0].side, Side::Before));
        assert_eq!(output[1].at, 4);
        assert!(matches!(output[1].side, Side::After));
    }

    #[test]
    fn local_generated_pseudo_edges_compose_at_their_cell_offset() {
        let mut source = Source::parse(
            "<html><body><p>outside <span id='cell'>lead <span id='host'>word</span> tail</span> trailing</p></body></html>",
        )
        .unwrap();
        let cell = source
            .elements
            .iter()
            .position(|element| element.id.as_deref() == Some("cell"))
            .unwrap();
        let host = source
            .elements
            .iter()
            .position(|element| element.id.as_deref() == Some("host"))
            .unwrap();
        let block_index = source
            .blocks
            .iter()
            .position(|block| block.text.contains("outside lead word tail trailing"))
            .unwrap();
        let (range, source_edge) = {
            let block = &source.blocks[block_index];
            let cell_start = block.text.find("lead ").unwrap();
            let cell_end = block.text.find(" trailing").unwrap();
            (cell_start..cell_end, block.text.find("word").unwrap())
        };
        source.blocks[block_index].pseudo_edges = vec![Edge {
            at: source_edge,
            host,
            side: Side::Before,
        }]
        .into_boxed_slice();

        let block = &source.blocks[block_index];
        let edges = generated_edges_for_cell(
            block.pseudo_edges.as_ref(),
            &block.text,
            &block.text,
            &source,
            cell,
            &range,
        )
        .unwrap();
        assert_eq!(edges[0].at, 5);

        let mut styles = vec![Style::default(); source.elements.len()];
        styles[host].generated = Some(Arc::new([
            Some(Generated {
                text: "TAG ".into(),
                style: Style::default(),
                block: false,
                inline_block: false,
                margins: [None; 2],
            }),
            None,
        ]));
        let layout_block = crate::flow_view::LayoutBlock::identity(block);
        let fragment = layout_block.text_range(range).unwrap();
        let plan = super::super::generated::Plan::new_with_local_edges(&fragment, &styles, &edges)
            .expect("generated content should compose in the cell fragment");

        let text = plan.text.text.as_str();
        let lead = text.find("lead").unwrap();
        let tag = text.find("TAG").unwrap();
        let word = text.find("word").unwrap();
        let tail = text.find("tail").unwrap();
        assert!(lead < tag && tag < word && word < tail, "{text:?}");
        assert!(
            plan.text
                .segments
                .iter()
                .any(|segment| segment.source == (0..5))
        );
    }

    #[test]
    fn generated_pseudo_edges_accept_identity_cell_slices_and_reject_projected_text() {
        let source = Source::parse(
            "<html><body><p id='cell'><span id='host'>left</span> right</p></body></html>",
        )
        .unwrap();
        let cell = source
            .elements
            .iter()
            .position(|element| element.id.as_deref() == Some("cell"))
            .unwrap();
        let host = source
            .elements
            .iter()
            .position(|element| element.id.as_deref() == Some("host"))
            .unwrap();
        let text = source.blocks[0].text.clone();
        let edges = [Edge {
            at: 0,
            host,
            side: Side::Before,
        }];

        let rebased = generated_edges_for_cell(&edges, "left", &text, &source, cell, &(0..4))
            .expect("an identity-mapped cell slice can use canonical pseudo-edge offsets");
        assert_eq!(rebased.len(), 1);
        assert_eq!(rebased[0].at, 0);

        assert!(generated_edges_for_cell(&edges, "LEFT", &text, &source, cell, &(0..4),).is_none());
    }

    #[test]
    fn joined_generated_box_ranges_are_clipped_and_rebased_to_the_owning_cell() {
        let source = Source::parse(
            "<html><body><p id='cell'><span id='host'>left</span> right</p></body></html>",
        )
        .unwrap();
        let cell = source
            .elements
            .iter()
            .position(|element| element.id.as_deref() == Some("cell"))
            .unwrap();
        let host = source
            .elements
            .iter()
            .position(|element| element.id.as_deref() == Some("host"))
            .unwrap();
        let style = Style::default();
        let decorations = [super::super::generated::DecorationRange {
            range: 2..6,
            style: &style,
            full_width: false,
            inline_block: true,
            block: false,
            source_at: 2,
            host,
            side: Side::Before,
            block_text: Some(2..6),
            margins: [None; 2],
        }];

        let output = generated_decorations_for_cell(&decorations, &source, cell, &(1..8))
            .expect("decoration remains inside its owning cell");

        assert_eq!(output.len(), 1);
        assert_eq!(output[0].range, 1..5);
        assert_eq!(output[0].source_at, 1);
        assert_eq!(output[0].block_text, Some(1..5));
        assert!(matches!(output[0].side, Side::Before));
    }

    #[test]
    fn joined_generated_boxes_spanning_cells_keep_the_cell_fallback() {
        let source = Source::parse(
            "<html><body><p id='cell'><span id='host'>left</span> right</p></body></html>",
        )
        .unwrap();
        let cell = source
            .elements
            .iter()
            .position(|element| element.id.as_deref() == Some("cell"))
            .unwrap();
        let host = source
            .elements
            .iter()
            .position(|element| element.id.as_deref() == Some("host"))
            .unwrap();
        let style = Style::default();
        let decorations = [super::super::generated::DecorationRange {
            range: 2..9,
            style: &style,
            full_width: false,
            inline_block: false,
            block: true,
            source_at: 2,
            host,
            side: Side::Before,
            block_text: Some(2..9),
            margins: [None; 2],
        }];

        assert!(generated_decorations_for_cell(&decorations, &source, cell, &(1..8)).is_none());
    }
}

fn cell_ruby<'a>(block: &LayoutBlock<'a>, range: &Range<usize>) -> Option<Vec<LayoutRuby<'a>>> {
    let mut annotations = Vec::new();
    for mut annotation in block.ruby.iter() {
        if annotation.bytes.end <= range.start || annotation.bytes.start >= range.end {
            continue;
        }
        if annotation.bytes.start < range.start || annotation.bytes.end > range.end {
            return None;
        }
        annotation.bytes = annotation.bytes.start - range.start..annotation.bytes.end - range.start;
        annotations.push(annotation);
    }
    Some(annotations)
}

fn cell_first_letter<'a>(
    block: &LayoutBlock<'a>,
    range: &Range<usize>,
) -> Option<Option<crate::book_style::pseudo::LetterRun<'a>>> {
    let Some(letter) = block.first_letter.as_ref() else {
        return Some(None);
    };
    let Some(clipped) = super::intersection(&letter.bytes, range) else {
        return Some(None);
    };
    if clipped != letter.bytes || letter.rule.placement.is_some() {
        return None;
    }
    Some(Some(crate::book_style::pseudo::LetterRun {
        bytes: clipped.start.checked_sub(range.start)?..clipped.end.checked_sub(range.start)?,
        ..letter.clone()
    }))
}

fn physical_column(logical: usize, span: usize, columns: usize, rtl: bool) -> usize {
    if rtl {
        columns - logical - span
    } else {
        logical
    }
}

impl Plan {
    pub(in crate::parley_layout) fn inline_table_top_margin(
        &self,
        styles: &[Style],
    ) -> Option<f32> {
        let style = styles.get(self.element)?;
        (style.display == crate::book_style::flow::Display::InlineTable && self.margin[0] < 0.0)
            .then_some(self.margin[0])
    }

    pub(in crate::parley_layout) fn missing_glyphs(&self) -> usize {
        fn in_text(text: &InlineText, depth: usize) -> usize {
            if depth > 64 {
                return 0;
            }
            let own = text
                .boxes
                .iter()
                .flat_map(|cell| cell.layout.lines())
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
            own + text
                .boxes
                .iter()
                .filter_map(|cell| cell.inner_inline_text.as_deref())
                .map(|inner| in_text(inner, depth + 1))
                .sum::<usize>()
        }

        in_text(&self.text, 0)
    }

    pub(in crate::parley_layout) fn ranges(
        &self,
        host: Range<usize>,
        contains_table: bool,
    ) -> Vec<Range<usize>> {
        let mut ranges: Vec<_> = self
            .text
            .segments
            .iter()
            .filter_map(|part| {
                let hit = super::intersection(&part.layout(), &host)?;
                let start =
                    part.source_at_layout(hit.start, crate::flow_projection::Affinity::After)?;
                let end =
                    part.source_at_layout(hit.end, crate::flow_projection::Affinity::Before)?;
                Some(start..end)
            })
            .collect();
        if contains_table {
            ranges.extend(self.text.boxes.iter().map(|cell| cell.source.clone()));
            ranges.sort_unstable_by_key(|range| range.start);
        }
        ranges
    }

    pub(in crate::parley_layout) fn place(
        &mut self,
        position: &PositionedInlineBox,
        x: f32,
        y: f32,
        line_shift: f32,
        line_index: usize,
        render_line: (usize, f32),
        illustrations: &mut [Illustration],
        markers: &mut Vec<super::super::PaintedMarker>,
        paragraph_ruby: &mut Vec<RubyOverlay>,
        frames: &mut Vec<Frame>,
        fills: &mut Vec<Fill>,
    ) {
        let mut text = std::mem::replace(&mut self.text, empty_inline_text());
        self.place_with_text(
            &mut text,
            position,
            x,
            y,
            line_shift,
            line_index,
            render_line,
            illustrations,
            markers,
            paragraph_ruby,
            frames,
            fills,
        );
        self.text = text;
    }

    fn place_with_text(
        &mut self,
        text: &mut InlineText,
        position: &PositionedInlineBox,
        x: f32,
        y: f32,
        line_shift: f32,
        line_index: usize,
        render_line: (usize, f32),
        illustrations: &mut [Illustration],
        markers: &mut Vec<super::super::PaintedMarker>,
        paragraph_ruby: &mut Vec<RubyOverlay>,
        frames: &mut Vec<Frame>,
        fills: &mut Vec<Fill>,
    ) {
        let left = x + position.x + self.margin[3];
        let top = y + position.y + self.margin[0] + line_shift;
        let right = (left + self.content_size[0]).round() as u32;
        let left_pixel = left.round() as u32;
        for mut marker in self.markers.drain(..) {
            marker.x += left;
            marker.top += top;
            marker.bottom += top;
            if let super::super::MarkerPaint::Text { y, .. } = &mut marker.paint {
                *y += top;
            }
            markers.push(marker);
        }
        if let Some(gray) = self.background {
            fills.push(Fill::rectangle(
                self.element,
                left_pixel..right,
                top + self.grid_frame.start,
                top + self.grid_frame.end,
                gray,
            ));
        }
        if self.outer_border_segments.is_empty() {
            Frame::push(
                frames,
                left_pixel,
                right - left_pixel,
                top + self.grid_frame.start,
                top + self.grid_frame.end,
                self.border,
            );
        } else {
            for segment in &self.outer_border_segments {
                let mut edges = [Stroke::default(); 4];
                edges[segment.side] = segment.stroke;
                let (x, width, y0, y1) = match segment.side {
                    0 => (
                        (left + segment.start).round().max(0.0) as u32,
                        (segment.end - segment.start).round().max(0.0) as u32,
                        top + segment.edge,
                        top + segment.edge + segment.stroke.width as f32,
                    ),
                    2 => (
                        (left + segment.start).round().max(0.0) as u32,
                        (segment.end - segment.start).round().max(0.0) as u32,
                        top + segment.edge - segment.stroke.width as f32,
                        top + segment.edge,
                    ),
                    1 | 3 => (
                        left_pixel,
                        right - left_pixel,
                        top + segment.start,
                        top + segment.end,
                    ),
                    _ => continue,
                };
                Frame::push(frames, x, width, y0, y1, edges);
            }
        }
        for (offset, vertical, edge) in &self.vertical_rules {
            let start = (left + *offset).round() as u32;
            let end = start + edge.width;
            Frame::push(
                frames,
                start,
                end - start,
                top + vertical.start,
                top + vertical.end,
                [
                    Stroke::default(),
                    *edge,
                    Stroke::default(),
                    Stroke::default(),
                ],
            );
        }
        for &(x, width, y, edge) in &self.horizontal_rules {
            let rule_top = top + y;
            Frame::push(
                frames,
                (left + x).round() as u32,
                width.round() as u32,
                rule_top,
                rule_top + edge.width as f32,
                [
                    edge,
                    Stroke::default(),
                    Stroke::default(),
                    Stroke::default(),
                ],
            );
        }
        for image in &self.images {
            if let Some(decoration) = image.float_decoration {
                let outer_left = (left + decoration.outer_left)
                    .round()
                    .clamp(0.0, u32::MAX as f32) as u32;
                fills.extend(crate::float_layout::fills(
                    decoration.spec,
                    outer_left,
                    top + decoration.outer_top,
                    top + decoration.outer_bottom,
                ));
            }
            let Some(illustration) = illustrations.get_mut(image.id) else {
                continue;
            };
            illustration.display = image.display;
            illustration.x = Some((left + image.x).round() as i32);
            illustration.y = (top + image.y).round();
            illustration.render_line = Some(render_line);
        }
        for mut overlay in self.ruby.drain(..) {
            overlay.line = line_index;
            overlay.x += position.x + self.margin[3];
            overlay.y += position.y + self.margin[0] + line_shift;
            overlay.top += position.y + self.margin[0] + line_shift;
            overlay.bottom += position.y + self.margin[0] + line_shift;
            paragraph_ruby.push(overlay);
        }
        for cell in &mut text.boxes {
            cell.x += position.x + self.margin[3];
            cell.y += position.y + self.margin[0];
        }
        for nested in &mut self.nested {
            let Some((host, host_origin)) = find_text_box_mut(text, &nested.host_range, (0.0, 0.0))
            else {
                continue;
            };
            let Some(host_text) = host.inner_inline_text.as_deref_mut() else {
                continue;
            };
            let Some(child_box) = host_text
                .boxes
                .iter_mut()
                .find(|child| child.source == nested.child_range)
            else {
                continue;
            };
            let Some(child_text) = child_box.inner_inline_text.as_deref_mut() else {
                continue;
            };
            let child_position = host.layout.lines().find_map(|line| {
                line.items().find_map(|item| match item {
                    PositionedLayoutItem::InlineBox(item) if item.id == nested.item_id => {
                        Some(item.clone())
                    }
                    _ => None,
                })
            });
            let Some(child_position) = child_position else {
                continue;
            };
            child_box.x = host_origin.0 + child_position.x;
            child_box.y = host_origin.1 + child_position.y;
            let mut local_position = child_position.clone();
            local_position.x = 0.0;
            local_position.y = 0.0;
            nested.plan.place_with_text(
                child_text,
                &local_position,
                x + host_origin.0 + child_position.x,
                y + host_origin.1 + child_position.y,
                line_shift,
                line_index,
                render_line,
                illustrations,
                markers,
                paragraph_ruby,
                frames,
                fills,
            );
        }
    }
}

#[cfg(test)]
mod margin_tests {
    use super::*;
    use parley::{GenericFamily, StyleProperty};

    const INLINE_TABLE_ID: u64 = 73;
    const SAMPLE: &str = "Before After\nFollowing text must remain on later lines.";

    fn sample_layout() -> Layout<PaintBrush> {
        let fonts = [crate::test_fixture("fonts/NotoSans-Regular.ttf")];
        let mut fonts = crate::font_context(&fonts).unwrap();
        let mut context = LayoutContext::<PaintBrush>::new();
        let mut builder = context.ranged_builder(&mut fonts, SAMPLE, 1.0, true);
        builder.push_default(StyleProperty::FontFamily(GenericFamily::SansSerif.into()));
        builder.push_default(StyleProperty::FontSize(36.0));
        builder.push_inline_box(InlineBox {
            id: INLINE_TABLE_ID,
            kind: InlineBoxKind::InFlow,
            index: "Before ".len(),
            width: 64.0,
            height: 42.0,
            baseline: Some(32.0),
            vertical_align: VerticalAlign::BASELINE,
        });
        let mut layout = builder.build(SAMPLE);
        layout.break_all_lines(Some(420.0));
        layout
    }

    fn line_text(layout: &Layout<PaintBrush>, line_index: usize) -> String {
        layout
            .lines()
            .nth(line_index)
            .unwrap()
            .items()
            .filter_map(|item| match item {
                PositionedLayoutItem::GlyphRun(run) => {
                    SAMPLE.get(run.run().text_range()).map(str::to_owned)
                }
                PositionedLayoutItem::InlineBox(_) => None,
            })
            .collect()
    }

    fn text_baselines(layout: &Layout<PaintBrush>, line_index: usize) -> Vec<(Range<usize>, f32)> {
        layout
            .lines()
            .nth(line_index)
            .unwrap()
            .items()
            .filter_map(|item| match item {
                PositionedLayoutItem::GlyphRun(run) => {
                    Some((run.run().text_range(), run.baseline()))
                }
                PositionedLayoutItem::InlineBox(_) => None,
            })
            .collect()
    }

    #[test]
    fn negative_top_margin_moves_only_inline_table_on_a_shared_text_line() {
        let mut layout = sample_layout();
        let (line_index, before_box) = line_inline_box(&layout, INLINE_TABLE_ID).unwrap();
        let before_baselines = text_baselines(&layout, line_index);
        let line = layout.lines().nth(line_index).unwrap();
        assert!(line_text(&layout, line_index).contains("Before After"));
        assert!(line
            .items()
            .any(|item| matches!(item, PositionedLayoutItem::InlineBox(boxed) if boxed.id == INLINE_TABLE_ID)));
        let before_line_baseline = line.metrics().baseline;
        let before_following_baseline = layout
            .lines()
            .nth(line_index + 1)
            .unwrap()
            .metrics()
            .baseline;

        let (anchor, offset) = shift_nested_table_top_margin(&mut layout, INLINE_TABLE_ID, -8.0)
            .expect("the shared line has a following line to shift");
        let (after_line_index, after_box) = line_inline_box(&layout, INLINE_TABLE_ID).unwrap();
        assert_eq!(anchor, line_index);
        assert_eq!(after_line_index, line_index);
        assert!((offset + 8.0).abs() < 0.001);
        assert!((after_box.y - (before_box.y - 8.0)).abs() < 0.001);
        assert_eq!(text_baselines(&layout, line_index), before_baselines);
        assert!(
            (layout.lines().nth(line_index).unwrap().metrics().baseline - before_line_baseline)
                .abs()
                < 0.001
        );
        assert!(
            (layout
                .lines()
                .nth(line_index + 1)
                .unwrap()
                .metrics()
                .baseline
                - (before_following_baseline - 8.0))
                .abs()
                < 0.001
        );
    }

    #[test]
    fn negative_bottom_margin_keeps_inline_table_and_moves_following_lines() {
        let mut layout = sample_layout();
        let (line_index, before_box) = line_inline_box(&layout, INLINE_TABLE_ID).unwrap();
        let before_baselines = text_baselines(&layout, line_index);
        let before_line_baseline = layout.lines().nth(line_index).unwrap().metrics().baseline;
        let before_following_baseline = layout
            .lines()
            .nth(line_index + 1)
            .unwrap()
            .metrics()
            .baseline;

        let (anchor, offset) = shift_nested_table_bottom_margin(&mut layout, INLINE_TABLE_ID, -8.0)
            .expect("the shared line has a following line to shift");
        let (after_line_index, after_box) = line_inline_box(&layout, INLINE_TABLE_ID).unwrap();
        assert_eq!(anchor, line_index);
        assert_eq!(after_line_index, line_index);
        assert!((offset + 8.0).abs() < 0.001);
        assert!((after_box.y - before_box.y).abs() < 0.001);
        assert_eq!(text_baselines(&layout, line_index), before_baselines);
        assert!(
            (layout.lines().nth(line_index).unwrap().metrics().baseline - before_line_baseline)
                .abs()
                < 0.001
        );
        assert!(
            (layout
                .lines()
                .nth(line_index + 1)
                .unwrap()
                .metrics()
                .baseline
                - (before_following_baseline - 8.0))
                .abs()
                < 0.001
        );
    }
}
