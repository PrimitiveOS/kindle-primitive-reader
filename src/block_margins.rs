//! Vertical CSS margins for retained and layout-only horizontal blocks.
use std::collections::HashMap;

use crate::{
    BlockMarginMode, FloatMode, Settings,
    book_style::{ImageLength, Style, WritingMode, borders::Pattern, flow::Display},
    publisher_breaks::Edge,
    publisher_padding::{BoxArea, TextBoxCandidate, text_box_candidates},
    source::Source,
};

#[derive(Clone, Copy)]
struct Span {
    first: usize,
    last: usize,
    has_grid: bool,
}

impl Span {
    fn include(place: &mut Option<Self>, other: Self) {
        *place = Some(place.map_or(other, |current| Self {
            first: current.first.min(other.first),
            last: current.last.max(other.last),
            has_grid: current.has_grid || other.has_grid,
        }));
    }
}

#[derive(Clone, Copy, Default)]
struct Margin {
    positive: f32,
    negative: f32,
}

fn has_active_base_vertical_margin(style: &Style, width: u32, settings: &Settings) -> bool {
    style
        .vertical_margin
        .iter()
        .enumerate()
        .any(|(side, edge)| {
            style.base_vertical_margin[side]
                && edge.box_pixels_with_settings(width, settings) != 0.0
        })
}

impl Margin {
    fn new(length: f32) -> Self {
        Self {
            positive: length.max(0.0),
            negative: length.min(0.0),
        }
    }

    fn joined(self, other: Self) -> Self {
        Self {
            positive: self.positive.max(other.positive),
            negative: self.negative.min(other.negative),
        }
    }

    fn used(self, signed: bool) -> f32 {
        let length = self.positive + self.negative;
        if signed { length } else { length.max(0.0) }
    }
}

pub(crate) fn collapsible_wrapper(tag: &str) -> bool {
    matches!(
        tag,
        "div"
            | "section"
            | "article"
            | "aside"
            | "nav"
            | "main"
            | "header"
            | "footer"
            | "figure"
            | "figcaption"
            | "blockquote"
            | "address"
            | "center"
            | "dialog"
            | "form"
            | "hgroup"
            | "search"
    )
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Space {
    pub before: f32,
    pub forced_top: Option<f32>,
    pub suppress_gap_after: bool,
}

pub(crate) fn before_blocks(
    source: &Source,
    styles: &[Style],
    boxes: Option<&[BoxArea]>,
    settings: Settings,
    order: Option<&[usize]>,
    empty_hosts: Option<&HashMap<usize, Vec<usize>>>,
) -> Option<Vec<Space>> {
    before_blocks_inner(source, styles, boxes, settings, order, empty_hosts, None)
}

pub(crate) fn before_blocks_with_float_owners(
    source: &Source,
    styles: &[Style],
    boxes: Option<&[BoxArea]>,
    settings: Settings,
    order: Option<&[usize]>,
    empty_hosts: Option<&HashMap<usize, Vec<usize>>>,
    float_owners: Option<&[bool]>,
) -> Option<Vec<Space>> {
    before_blocks_inner(
        source,
        styles,
        boxes,
        settings,
        order,
        empty_hosts,
        float_owners,
    )
}

fn before_blocks_inner(
    source: &Source,
    styles: &[Style],
    boxes: Option<&[BoxArea]>,
    settings: Settings,
    order: Option<&[usize]>,
    empty_hosts: Option<&HashMap<usize, Vec<usize>>>,
    float_owners: Option<&[bool]>,
) -> Option<Vec<Space>> {
    let mode = settings.block_margins;
    let ignore_publisher = mode == BlockMarginMode::Ignore;
    let width = settings.text_width();
    if !styles.iter().any(|style| {
        style.paragraph_edges.contains(&true)
            || (!ignore_publisher || has_active_base_vertical_margin(style, width, &settings))
                && style
                    .vertical_margin
                    .iter()
                    .any(|edge| edge.box_pixels_with_settings(width, &settings) != 0.0)
    }) {
        return None;
    }

    // A visible host can span canonical blocks whose text was suppressed; its
    // leading/trailing edges still belong to outer flow only once. The
    // synthetic host span participates in collapse without restoring the
    // hidden source block itself.
    let mut spans = vec![None; source.elements.len()];
    let mut following = vec![None; source.blocks.len()];
    let mut next = None;
    for index in (0..source.blocks.len()).rev() {
        let block = &source.blocks[crate::table_layout::captions::source_index(order, index)];
        following[index] = next;
        let hosts = empty_hosts.and_then(|hosts| hosts.get(&block.key));
        if !styles[block.element].flow.suppressed {
            Span::include(
                &mut spans[block.element],
                Span {
                    first: index,
                    last: index,
                    has_grid: block.table_cell.is_some(),
                },
            );
            // Source blocks belong to native block elements, while a CSS
            // promoted inline box can sit inside that source block. Retain a
            // candidate span for those reclassified ancestors so their outer
            // margin can be attached when they own the complete block text.
            for run in &block.styled_text {
                if styles[run.element].flow.suppressed {
                    continue;
                }
                let mut descendant = run.element;
                while descendant != block.element {
                    if styles[descendant].flow.reclassified_block {
                        Span::include(
                            &mut spans[descendant],
                            Span {
                                first: index,
                                last: index,
                                has_grid: block.table_cell.is_some(),
                            },
                        );
                    }
                    let Some(parent) = source.elements[descendant].parent else {
                        break;
                    };
                    descendant = parent;
                }
            }
        }
        if let Some(hosts) = hosts {
            for &host in hosts {
                Span::include(
                    &mut spans[host],
                    Span {
                        first: index,
                        last: index,
                        has_grid: false,
                    },
                );
            }
        }
        if !styles[block.element].flow.suppressed || hosts.is_some_and(|hosts| !hosts.is_empty()) {
            next = Some(index);
        }
    }
    for (index, element) in source.elements.iter().enumerate().rev() {
        if let (Some(span), Some(parent)) = (spans[index], element.parent) {
            Span::include(&mut spans[parent], span);
        }
    }

    // Selected base-sheet margins still participate in CSS collapse when
    // publisher-authored margins are ignored. Mark wrapper ancestry so those
    // descendant edges can reach the visible block boundary without admitting
    // publisher margins.
    let mut has_base_margin_in_flow = vec![false; source.elements.len()];
    if ignore_publisher {
        for (index, style) in styles.iter().enumerate() {
            if !has_active_base_vertical_margin(style, width, &settings) {
                continue;
            }
            let mut ancestor = Some(index);
            while let Some(current) = ancestor {
                has_base_margin_in_flow[current] = true;
                ancestor = source.elements[current].parent;
            }
        }
    }

    let limit = (settings.text_height() as f32 / 2.0).max(1.0);
    let signed = mode == BlockMarginMode::CollapseNegative;
    let collapse = mode != BlockMarginMode::Separate;
    let mut edges = vec![None; spans.len()];
    let mut child_edges = collapse.then(|| vec![None; spans.len()]);
    let mut previous_visible = vec![None; spans.len()];
    for (index, element) in source.elements.iter().enumerate() {
        let previous = element.previous_sibling.and_then(|sibling| {
            if styles[sibling].flow.suppressed {
                previous_visible[sibling]
            } else {
                Some(sibling)
            }
        });
        previous_visible[index] = previous;
        let style = &styles[index];
        let float_owner =
            float_owners.is_some_and(|owners| owners.get(index).copied().unwrap_or(false));
        if (!ignore_publisher || has_base_margin_in_flow[index])
            && let (Some(children), Some(parent)) = (&mut child_edges, element.parent)
            && !element.selector_only
            && !style.flow.suppressed
            && !float_owner
        {
            let ends = children[parent].get_or_insert([index, index]);
            ends[1] = index;
        }
        let Some(span) = spans[index] else {
            continue;
        };
        let table = span.has_grid && element.tag == "table" && style.display == Display::Table;
        let native_block = matches!(
            Display::native(&element.tag),
            Display::Block | Display::ListItem
        );
        let complete_promoted_block = style.flow.reclassified_block
            && promoted_element_owns_block_text(source, styles, order, index, span);
        // Paragraph margins still apply between block children inside a
        // table cell. The cell itself is not an ordinary block, so those
        // edges cannot collapse out through the grid container.
        let ordinary_block = (native_block || complete_promoted_block)
            && matches!(
                style.display,
                Display::Block | Display::ListItem | Display::LegacyListItem
            );
        let containing_width = boxes
            .zip(element.parent)
            .map_or(width, |(areas, parent)| areas[parent].width);
        if float_owner
            || style.flow.suppressed
            || element.selector_only
            || element.anonymous
            || ignore_publisher
                && !style.paragraph_edges.contains(&true)
                && !has_base_margin_in_flow[index]
            || matches!(element.tag.as_str(), "html" | "body")
            || !(table || ordinary_block)
        {
            continue;
        }
        let [top, bottom] = [0, 1].map(|side| {
            if ignore_publisher && !style.paragraph_edges[side] && !style.base_vertical_margin[side]
            {
                0.0
            } else {
                style.vertical_margin[side]
                    .box_pixels_with_settings(containing_width, &settings)
                    .clamp(-limit, limit)
            }
        });
        edges[index] = Some([Margin::new(top), Margin::new(bottom)]);
    }
    if let Some(children) = child_edges {
        join_child_margins(
            source, styles, boxes, settings, &spans, &children, &mut edges,
        );
    }

    let forced_candidates = if settings.preserve_forced_page_margins
        && collapse
        && (settings.float_mode == FloatMode::Ignore
            || !styles.iter().any(|style| style.float_side.is_some()))
        && styles.iter().any(|style| {
            style.page_breaks.before == Edge::Force || style.page_breaks.after == Edge::Force
        }) {
        text_box_candidates(source, styles, |style| {
            style.clear == Default::default()
                && !style.page_breaks.keep_together
                && style.borders.is_none()
                && style
                    .vertical_padding
                    .iter()
                    .all(|edge| edge.box_pixels_with_settings(width, &settings) == 0.0)
        })
    } else {
        Vec::new()
    };
    let mut gaps = vec![Space::default(); source.blocks.len()];
    let mut paragraph_starts = vec![false; source.blocks.len()];
    let mut explicit_margin_boundaries = vec![false; source.blocks.len()];
    let mut preceding = vec![None; source.blocks.len()];
    for (slot, next) in following.iter().enumerate() {
        if let Some(next) = next {
            preceding[*next] = Some(slot);
        }
    }
    for (index, pair) in edges.iter().enumerate() {
        let Some([top, bottom]) = *pair else { continue };
        let span = spans[index].unwrap();
        explicit_margin_boundaries[span.first] |= top.positive != 0.0 || top.negative != 0.0;
        if styles[index].writing_mode == WritingMode::Horizontal {
            let [top, bottom] = styles[index].paragraph_edges;
            paragraph_starts[span.first] |= top;
            gaps[span.last].suppress_gap_after |= bottom;
        }
        gaps[span.first].before += top.used(signed);
        if let Some(after) = following[span.last] {
            gaps[after].before += bottom.used(signed);
            explicit_margin_boundaries[after] |= bottom.positive != 0.0 || bottom.negative != 0.0;
        }

        // Each edge may already carry adjoining descendant margins. Combine
        // both extrema before flooring the net value in the unsigned policy.
        if collapse
            && let Some(sibling) = previous_visible[index]
            && let Some([_, other]) = edges[sibling]
            && let Some(left) = spans[sibling]
            && source.elements[sibling].parent == source.elements[index].parent
            && following[left.last] == Some(span.first)
        {
            gaps[span.first].before +=
                top.joined(other).used(signed) - other.used(signed) - top.used(signed);
            if forced_candidates.get(index) == Some(&TextBoxCandidate::Simple)
                && forced_candidates.get(sibling) == Some(&TextBoxCandidate::Simple)
                && top.negative == 0.0
                && plain_forced_edge(source, styles, sibling, index)
            {
                gaps[span.first].forced_top = Some(top.positive);
            }
        }
    }
    resolve_empty_sibling_margins(
        source,
        styles,
        boxes,
        order,
        &spans,
        &edges,
        &mut gaps,
        collapse,
        signed,
        limit,
        width,
        settings,
        ignore_publisher,
    );
    for (gap, next) in gaps.iter_mut().zip(following) {
        gap.suppress_gap_after |= next.is_some_and(|next| paragraph_starts[next]);
        gap.before = gap
            .forced_top
            .unwrap_or_else(|| gap.before.clamp(-limit, limit));
    }
    // CSS margins define the inter-block spacing themselves. Do not add the
    // Reader's generic paragraph gap at the same boundary; doing so makes
    // authored stylesheets such as KOReader's compact Dictionary sheet grow
    // vertically beyond their specified margins.
    for slot in 0..gaps.len() {
        if explicit_margin_boundaries[slot]
            && let Some(previous) = preceding[slot]
        {
            gaps[previous].suppress_gap_after = true;
        }
    }
    Some(gaps)
}

/// Empty in-flow block wrappers do not create a margin boundary. CRE keeps
/// accumulating adjoining top and bottom margins until it reaches real
/// content, so an empty sibling run has one collapsed margin across the whole
/// run rather than one collapse on each side of every empty box. Source-less
/// empty wrappers are included even though they have no canonical block slot.
fn resolve_empty_sibling_margins(
    source: &Source,
    styles: &[Style],
    boxes: Option<&[BoxArea]>,
    order: Option<&[usize]>,
    spans: &[Option<Span>],
    edges: &[Option<[Margin; 2]>],
    gaps: &mut [Space],
    collapse: bool,
    signed: bool,
    limit: f32,
    width: u32,
    settings: Settings,
    ignore_publisher: bool,
) {
    let mut previous_nonempty = None;
    'pair: for next in 0..source.blocks.len() {
        let next_block = &source.blocks[crate::table_layout::captions::source_index(order, next)];
        if styles[next_block.element].flow.suppressed
            || empty_margin_block(source, styles, order, spans, next, width, settings)
        {
            continue;
        }
        let Some(previous) = previous_nonempty.replace(next) else {
            continue;
        };
        if gaps[next].forced_top.is_some() {
            continue;
        }
        let previous_block =
            &source.blocks[crate::table_layout::captions::source_index(order, previous)];
        let Some(parent) = shared_parent(source, previous_block.element, next_block.element) else {
            continue;
        };
        let (Some(previous_branch), Some(next_branch)) = (
            child_under(source, parent, previous_block.element),
            child_under(source, parent, next_block.element),
        ) else {
            continue;
        };
        if previous_branch == next_branch
            || spans[previous_branch].is_none_or(|span| span.has_grid || span.last != previous)
            || spans[next_branch].is_none_or(|span| span.has_grid || span.first != next)
            || !ordinary_margin_sibling(&styles[previous_branch])
            || !ordinary_margin_sibling(&styles[next_branch])
        {
            continue;
        }
        let Some(empty_branches) = empty_margin_sibling_branches(
            source,
            styles,
            order,
            spans,
            parent,
            previous_branch,
            next_branch,
            previous,
            next,
            width,
            settings,
        ) else {
            continue;
        };
        if collapse {
            let (Some(previous_edges), Some(next_edges)) =
                (edges[previous_branch], edges[next_branch])
            else {
                continue;
            };
            let mut collapsed = Some(previous_edges[1].joined(next_edges[0]));
            let mut has_explicit_margin =
                has_margin(previous_edges[1]) || has_margin(next_edges[0]);
            for branch in empty_branches {
                let Some(pair) = empty_margin_subtree_edges(
                    source,
                    styles,
                    boxes,
                    spans,
                    branch,
                    width,
                    settings,
                    limit,
                    false,
                    ignore_publisher,
                ) else {
                    collapsed = None;
                    break;
                };
                has_explicit_margin |= pair.into_iter().any(has_margin);
                collapsed = collapsed.map(|collapsed| collapsed.joined(pair[0]).joined(pair[1]));
            }
            let Some(collapsed) = collapsed else {
                continue 'pair;
            };

            // Before this pass, each adjacent pair has already had its local
            // collapse applied. Replace the sum of those spaces with the single
            // collapse shared by the previous block, empty run, and next block.
            let existing: f32 = gaps[previous + 1..=next].iter().map(|gap| gap.before).sum();
            gaps[next].before += collapsed.used(signed) - existing;
            if has_explicit_margin {
                gaps[previous].suppress_gap_after = true;
            }
        } else {
            let mut has_explicit_margin = false;
            for branch in empty_branches {
                let Some(pair) = empty_margin_subtree_edges(
                    source,
                    styles,
                    boxes,
                    spans,
                    branch,
                    width,
                    settings,
                    limit,
                    true,
                    ignore_publisher,
                ) else {
                    continue 'pair;
                };
                has_explicit_margin |= pair.into_iter().any(has_margin);
                gaps[next].before += pair[0].used(signed) + pair[1].used(signed);
            }
            if has_explicit_margin {
                gaps[previous].suppress_gap_after = true;
            }
        }
    }
}

fn has_margin(margin: Margin) -> bool {
    margin.positive != 0.0 || margin.negative != 0.0
}

fn empty_margin_block(
    source: &Source,
    styles: &[Style],
    order: Option<&[usize]>,
    spans: &[Option<Span>],
    slot: usize,
    width: u32,
    settings: Settings,
) -> bool {
    let Some(block) = source
        .blocks
        .get(crate::table_layout::captions::source_index(order, slot))
    else {
        return false;
    };
    let element = block.element;
    let Some(node) = source.elements.get(element) else {
        return false;
    };
    let Some(style) = styles.get(element) else {
        return false;
    };
    let Some(span) = spans.get(element).copied().flatten() else {
        return false;
    };
    (!node.is_reader_fb2_empty_line()
        && !node.selector_only
        && !node.anonymous
        && !style.flow.suppressed
        && style.display == Display::Block
        && empty_margin_box_style(style, width, settings)
        && block.text.is_empty()
        && block.images.is_empty()
        && block.ruby.is_empty()
        && block.flow_origins.complete()
        && !block.flow_origins.has_hard_break()
        && block.table_cell.is_none()
        && block.list_item.is_none()
        && !span.has_grid
        && span.first == slot
        && span.last == slot)
}

fn empty_margin_sibling_branches(
    source: &Source,
    styles: &[Style],
    order: Option<&[usize]>,
    spans: &[Option<Span>],
    parent: usize,
    previous: usize,
    next: usize,
    previous_slot: usize,
    next_slot: usize,
    width: u32,
    settings: Settings,
) -> Option<Vec<usize>> {
    let mut cursor = source.elements.get(next)?.previous_sibling;
    let mut branches = Vec::new();
    let mut covered = vec![false; next_slot.checked_sub(previous_slot)?.checked_sub(1)?];
    while cursor != Some(previous) {
        let child = cursor?;
        let node = source.elements.get(child)?;
        cursor = node.previous_sibling;
        let style = styles.get(child)?;
        if node.selector_only || style.flow.suppressed {
            continue;
        }
        if node.parent != Some(parent)
            || !matches!(style.display, Display::Block | Display::ListItem)
            || !empty_margin_subtree(source, styles, order, spans, child, width, settings)
        {
            return None;
        }
        if let Some(span) = spans.get(child).copied().flatten() {
            if span.has_grid || span.first <= previous_slot || span.last >= next_slot {
                return None;
            }
            for slot in span.first..=span.last {
                if !empty_margin_block(source, styles, order, spans, slot, width, settings) {
                    return None;
                }
                covered[slot - previous_slot - 1] = true;
            }
        }
        branches.push(child);
    }
    if branches.is_empty() {
        return None;
    }
    for (offset, covered) in covered.iter().enumerate() {
        let slot = previous_slot + offset + 1;
        let block = &source.blocks[crate::table_layout::captions::source_index(order, slot)];
        if !styles[block.element].flow.suppressed && !covered {
            return None;
        }
    }
    Some(branches)
}

fn empty_margin_subtree(
    source: &Source,
    styles: &[Style],
    order: Option<&[usize]>,
    spans: &[Option<Span>],
    root: usize,
    width: u32,
    settings: Settings,
) -> bool {
    if let Some(span) = spans.get(root).copied().flatten() {
        if span.has_grid {
            return false;
        }
        for slot in span.first..=span.last {
            if !empty_margin_block(source, styles, order, spans, slot, width, settings) {
                return false;
            }
        }
    }
    for (element, node) in source.elements.iter().enumerate() {
        let mut ancestor = Some(element);
        let mut inside = false;
        while let Some(current) = ancestor {
            if current == root {
                inside = true;
                break;
            }
            ancestor = source.elements[current].parent;
        }
        if !inside || node.selector_only {
            continue;
        }
        let Some(style) = styles.get(element) else {
            return false;
        };
        if style.flow.suppressed {
            continue;
        }
        if node.is_reader_fb2_empty_line()
            || node.tag == "br"
            || !matches!(style.display, Display::Inline | Display::Block)
            || !empty_margin_box_style(style, width, settings)
        {
            return false;
        }
    }
    true
}

fn empty_margin_subtree_edges(
    source: &Source,
    styles: &[Style],
    boxes: Option<&[BoxArea]>,
    spans: &[Option<Span>],
    root: usize,
    width: u32,
    settings: Settings,
    limit: f32,
    only_unspanned: bool,
    ignore_publisher: bool,
) -> Option<[Margin; 2]> {
    let mut result = [Margin::default(); 2];
    for (element, node) in source.elements.iter().enumerate() {
        let style = styles.get(element)?;
        let mut ancestor = Some(element);
        while let Some(current) = ancestor {
            if current == root {
                if !node.selector_only
                    && !style.flow.suppressed
                    && style.display == Display::Block
                    && (!only_unspanned || spans.get(element).is_none_or(|span| span.is_none()))
                {
                    let containing_width = boxes
                        .zip(node.parent)
                        .map_or(width, |(areas, parent)| areas[parent].width);
                    for (side, margin) in result.iter_mut().enumerate() {
                        if ignore_publisher
                            && !style.base_vertical_margin[side]
                            && !style.paragraph_edges[side]
                        {
                            continue;
                        }
                        let value = style.vertical_margin[side]
                            .box_pixels_with_settings(containing_width, &settings)
                            .clamp(-limit, limit);
                        let edge = Margin::new(value);
                        *margin = if only_unspanned {
                            Margin {
                                positive: margin.positive + edge.positive,
                                negative: 0.0,
                            }
                        } else {
                            margin.joined(edge)
                        };
                    }
                }
                break;
            }
            ancestor = source.elements.get(current)?.parent;
        }
    }
    Some(result)
}

fn shared_parent(source: &Source, left: usize, right: usize) -> Option<usize> {
    let mut ancestor = source.elements.get(left)?.parent;
    while let Some(candidate) = ancestor {
        let mut current = Some(right);
        while let Some(element) = current {
            if element == candidate {
                return Some(candidate);
            }
            current = source.elements.get(element)?.parent;
        }
        ancestor = source.elements.get(candidate)?.parent;
    }
    None
}

fn child_under(source: &Source, ancestor: usize, descendant: usize) -> Option<usize> {
    let mut child = descendant;
    loop {
        let parent = source.elements.get(child)?.parent?;
        if parent == ancestor {
            return Some(child);
        }
        child = parent;
    }
}

fn empty_margin_box_style(style: &Style, width: u32, settings: Settings) -> bool {
    let font = settings.styled_font(style.size_scale);
    style.writing_mode == WritingMode::Horizontal
        && style.float_side.is_none()
        && style.clear == Default::default()
        && style.page_breaks == Default::default()
        && style.generated.is_none()
        && empty_block_height(style.image_height, width, font)
        && empty_block_height(style.min_height, width, font)
        && style
            .vertical_padding
            .iter()
            .all(|edge| edge.box_pixels_with_settings(width, &settings) == 0.0)
        && !style.borders.as_ref().is_some_and(|sides| {
            [sides[0], sides[2]].into_iter().any(|edge| {
                !matches!(edge.pattern, Pattern::None | Pattern::Hidden)
                    && edge.width.box_pixels_with_settings(width, &settings) > 0.0
            })
        })
}

fn empty_block_height(length: Option<ImageLength>, width: u32, font: f32) -> bool {
    length.is_none_or(|length| {
        matches!(length, ImageLength::Auto)
            || length
                .pixels(width, font)
                .is_some_and(|pixels| pixels == 0.0)
    })
}

fn ordinary_margin_sibling(style: &Style) -> bool {
    !style.flow.suppressed
        && matches!(
            style.display,
            Display::Block | Display::ListItem | Display::LegacyListItem
        )
        && style.writing_mode == WritingMode::Horizontal
        && style.float_side.is_none()
        && style.clear == Default::default()
        && style.page_breaks == Default::default()
}

/// A promoted inline element can own outer block margins when all visible text
/// in its source span belongs to that element. This keeps mixed source blocks
/// on the fallback while allowing one promoted box to span multiple canonical
/// child blocks.
fn promoted_element_owns_block_text(
    source: &Source,
    styles: &[Style],
    order: Option<&[usize]>,
    owner: usize,
    span: Span,
) -> bool {
    let mut has_visible_text = false;
    for slot in span.first..=span.last {
        let block_index = crate::table_layout::captions::source_index(order, slot);
        let Some(block) = source.blocks.get(block_index) else {
            return false;
        };
        if styles[block.element].flow.suppressed {
            continue;
        }
        if !block.images.is_empty() || !block.ruby.is_empty() {
            return false;
        }
        for run in &block.styled_text {
            if styles[run.element].flow.suppressed {
                continue;
            }
            has_visible_text = true;
            let mut element = Some(run.element);
            let mut owned = false;
            while let Some(index) = element {
                if index == owner {
                    owned = true;
                    break;
                }
                element = source.elements[index].parent;
            }
            if !owned {
                return false;
            }
        }
    }
    has_visible_text
}

fn plain_forced_edge(source: &Source, styles: &[Style], previous: usize, next: usize) -> bool {
    let before = styles[next].page_breaks.before;
    let after = styles[previous].page_breaks.after;
    if (before != Edge::Force && after != Edge::Force)
        || before == Edge::Avoid
        || after == Edge::Avoid
    {
        return false;
    }
    // A local margin change must not outrun an enclosing keep or a separate
    // source rule that can prevent the physical page break.
    let body = source.elements[next].parent.unwrap();
    styles[body].page_breaks == Default::default()
        && source.elements[body]
            .parent
            .is_none_or(|html| styles[html].page_breaks == Default::default())
}

fn join_child_margins(
    source: &Source,
    styles: &[Style],
    boxes: Option<&[BoxArea]>,
    settings: Settings,
    spans: &[Option<Span>],
    children: &[Option<[usize; 2]>],
    edges: &mut [Option<[Margin; 2]>],
) {
    let ordinary = |style: &Style| {
        style.display == Display::Block
            && style.writing_mode == WritingMode::Horizontal
            && style.float_side.is_none()
            && style.clear == Default::default()
            && style.page_breaks == Default::default()
    };
    // Descendant extrema move to the enclosing edge before adjacent siblings
    // are combined. Only boxes with an adjoining source boundary can join.
    for index in (0..children.len()).rev() {
        let style = &styles[index];
        let (Some(children), Some(span), Some(mut pair)) =
            (children[index], spans[index], edges[index])
        else {
            continue;
        };
        if !(collapsible_wrapper(&source.elements[index].tag) || style.flow.reclassified_block)
            || !ordinary(style)
            || !matches!(style.image_height, None | Some(ImageLength::Auto))
            || !matches!(style.image_max_height, None | Some(ImageLength::Auto))
        {
            continue;
        }
        let width = boxes.map_or(settings.text_width(), |areas| areas[index].outer_width);
        for (side, child) in children.into_iter().enumerate() {
            let child_style = &styles[child];
            let (Some(child_span), Some(child_pair)) = (spans[child], &mut edges[child]) else {
                continue;
            };
            let border = style.borders.as_ref().map(|sides| sides[side * 2]);
            if ordinary(child_style)
                && [span.first, span.last][side] == [child_span.first, child_span.last][side]
                && style.vertical_padding[side].box_pixels_with_settings(width, &settings) == 0.0
                && !border.is_some_and(|edge| {
                    !matches!(edge.pattern, Pattern::None | Pattern::Hidden)
                        && edge.width.box_pixels_with_settings(width, &settings) > 0.0
                })
            {
                pair[side] = pair[side].joined(std::mem::take(&mut child_pair[side]));
            }
        }
        edges[index] = Some(pair);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Anchor, Engine, Probe};

    pub(super) fn spacing(body: &str, mode: BlockMarginMode) -> Vec<(String, f32)> {
        let source = Source::parse(&format!("<html><body>{body}</body></html>")).unwrap();
        let mut book = crate::Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
        let href = book.chapters[0].href.clone();
        let settings = Settings {
            font_size: 40.0,
            block_margins: mode,
            ..Settings::default()
        };
        let styles = crate::book_style::BookStyle::load_for_flow(
            &mut book,
            &href,
            &source,
            true,
            &Default::default(),
        )
        .unwrap()
        .compute(&source.elements);
        let gaps = before_blocks(&source, &styles, None, settings, None, None)
            .unwrap_or_else(|| vec![Space::default(); source.blocks.len()]);
        source
            .blocks
            .into_iter()
            .map(|block| block.text)
            .zip(gaps.into_iter().map(|gap| gap.before))
            .collect()
    }

    pub(super) fn gap(layout: &[(String, f32)], block: &str) -> f32 {
        layout.iter().find(|(name, _)| name == block).unwrap().1
    }

    fn suppresses_gap_after(body: &str, mode: BlockMarginMode, block_text: &str) -> bool {
        let source = Source::parse(&format!("<html><body>{body}</body></html>")).unwrap();
        let mut book = crate::Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
        let href = book.chapters[0].href.clone();
        let styles = crate::book_style::BookStyle::load_for_flow(
            &mut book,
            &href,
            &source,
            true,
            &Default::default(),
        )
        .unwrap()
        .compute(&source.elements);
        let settings = Settings {
            font_size: 40.0,
            block_margins: mode,
            ..Settings::default()
        };
        let gaps = before_blocks(&source, &styles, None, settings, None, None).unwrap();
        let block = source
            .blocks
            .iter()
            .position(|block| block.text.contains(block_text))
            .unwrap();
        gaps[block].suppress_gap_after
    }

    #[test]
    fn accepted_float_margins_are_not_added_to_normal_block_flow() {
        let source = Source::parse(
            "<html><body><div id='float' style='float:left;width:30%;margin:20px 5px'>Floating text</div><p>After float</p></body></html>",
        )
        .unwrap();
        let mut book = crate::Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
        let href = book.chapters[0].href.clone();
        let styles = crate::book_style::BookStyle::load_for_flow(
            &mut book,
            &href,
            &source,
            true,
            &Default::default(),
        )
        .unwrap()
        .compute(&source.elements);
        let owner = source
            .elements
            .iter()
            .position(|element| element.id.as_deref() == Some("float"))
            .unwrap();
        let block = source
            .blocks
            .iter()
            .position(|block| block.text.contains("Floating text"))
            .unwrap();
        let next = source
            .blocks
            .iter()
            .position(|block| block.text.contains("After float"))
            .unwrap();
        let settings = Settings {
            font_size: 40.0,
            block_margins: BlockMarginMode::Separate,
            ..Settings::default()
        };
        let normal = before_blocks(&source, &styles, None, settings, None, None).unwrap();
        assert_eq!((normal[block].before, normal[next].before), (20.0, 20.0));

        let mut owners = vec![false; styles.len()];
        owners[owner] = true;
        let floated = before_blocks_with_float_owners(
            &source,
            &styles,
            None,
            settings,
            None,
            None,
            Some(&owners),
        )
        .unwrap();
        assert_eq!((floated[block].before, floated[next].before), (0.0, 0.0));
    }

    #[test]
    fn touching_siblings_and_signed_em_edges_follow_their_selected_policy() {
        let body = concat!(
            "<p style='margin: 0 auto 2em'>positive left</p>",
            "<p style='display:none;margin-top:100px;margin-bottom:120px'>removed</p>",
            "<p style='margin-top:1em'>positive right</p>",
            "<p style='margin-bottom:1.8em'>mixed left</p>",
            "<p style='margin-top:-.8em'>mixed right</p>",
            "<p style='margin-bottom:.2em'>negative left</p>",
            "<p style='margin-top:-.6em'>negative right</p>",
            "<p style='margin-bottom:-7px'>both left</p>",
            "<p style='margin-top:-10px'>both right</p>",
        );
        for (mode, expected) in [
            (BlockMarginMode::Ignore, [0., 0., 0., 0.]),
            (BlockMarginMode::Separate, [120., 72., 7., 0.]),
            (BlockMarginMode::Collapse, [80., 39., 0., 0.]),
            (BlockMarginMode::CollapseNegative, [80., 39., -18., -10.]),
        ] {
            let layout = spacing(body, mode);
            let actual = [
                "positive right",
                "mixed right",
                "negative right",
                "both right",
            ]
            .map(|block| gap(&layout, block));
            assert_eq!(actual, expected, "{mode:?}");
            assert_eq!(gap(&layout, "removed"), 0.0);
        }
    }

    #[test]
    fn applied_css_margins_replace_the_generic_paragraph_gap() {
        let source = Source::parse(
            "<html><body><p style='margin:.5em'>first</p><p style='margin:.5em'>second</p></body></html>",
        )
        .unwrap();
        let mut book = crate::Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
        let href = book.chapters[0].href.clone();

        for (mode, expected) in [
            (BlockMarginMode::Separate, 40.0),
            (BlockMarginMode::Collapse, 20.0),
            (BlockMarginMode::CollapseNegative, 20.0),
        ] {
            let settings = Settings {
                font_size: 40.0,
                block_margins: mode,
                ..Settings::default()
            };
            let styles = crate::book_style::BookStyle::load_for_flow(
                &mut book,
                &href,
                &source,
                true,
                &Default::default(),
            )
            .unwrap()
            .compute(&source.elements);
            let gaps = before_blocks(&source, &styles, None, settings, None, None).unwrap();
            assert_eq!(gaps[1].before, expected, "{mode:?} margin");
            assert!(gaps[0].suppress_gap_after, "{mode:?} fallback gap");
        }

        let ignored = before_blocks(
            &source,
            &crate::book_style::BookStyle::load_for_flow(
                &mut book,
                &href,
                &source,
                true,
                &Default::default(),
            )
            .unwrap()
            .compute(&source.elements),
            None,
            Settings {
                font_size: 40.0,
                block_margins: BlockMarginMode::Ignore,
                ..Settings::default()
            },
            None,
            None,
        );
        assert!(ignored.is_none(), "ignored CSS margins keep the native gap");

        let cancelling = Source::parse(
            "<html><body><p style='margin-bottom:.5em'>first</p><p style='margin-top:-.5em'>second</p></body></html>",
        )
        .unwrap();
        let styles = crate::book_style::BookStyle::load_for_flow(
            &mut book,
            &href,
            &cancelling,
            true,
            &Default::default(),
        )
        .unwrap()
        .compute(&cancelling.elements);
        let gaps = before_blocks(
            &cancelling,
            &styles,
            None,
            Settings {
                font_size: 40.0,
                block_margins: BlockMarginMode::CollapseNegative,
                ..Settings::default()
            },
            None,
            None,
        )
        .unwrap();
        assert_eq!(gaps[1].before, 0.0);
        assert!(gaps[0].suppress_gap_after);
    }

    #[test]
    fn selected_base_sheet_vertical_margins_survive_ignored_publisher_margins() {
        let source = Source::parse(
            "<html><body><blockquote><p>Quoted text.</p></blockquote><p>After the quote.</p></body></html>",
        )
        .unwrap();
        let mut book = crate::Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
        let href = book.chapters[0].href.clone();
        let styles = crate::book_style::BookStyle::load_for_flow_with_base(
            &mut book,
            &href,
            &source,
            true,
            &Default::default(),
            crate::BaseStylesheet::Traditional,
        )
        .unwrap()
        .compute(&source.elements);
        let gaps = before_blocks(
            &source,
            &styles,
            None,
            Settings {
                font_size: 40.0,
                block_margins: BlockMarginMode::Ignore,
                ..Settings::default()
            },
            None,
            None,
        )
        .unwrap();

        assert_eq!(gaps.len(), 2);
        assert_eq!(gaps[0].before, 20.0, "blockquote top margin");
        assert_eq!(gaps[1].before, 20.0, "blockquote bottom margin");
        assert!(gaps[0].suppress_gap_after);
    }

    #[test]
    #[ignore = "CREngine pixel parity was retired on 2026-12-14 (docs/plan.md, Direction reset). This pins CREngine's margin choices (stock pitches, a cell paragraph margin CREngine drops, which block an empty box's collapsed margin is credited to); Reader follows CSS and the total gap is unchanged."]
    fn wrapper_edges_apply_once_and_padding_table_and_empty_blocks_collapse() {
        let body = concat!(
            "<p style='margin-bottom:13px;padding-bottom:2px'>above wrapper</p>",
            "<section style='padding:3px 0;margin: 11px auto 17px'>",
            "<p style='margin: 5px auto 8px; margin-bottom: 7px'>wrapper start</p>",
            "<p style='margin: 3px 0 7px'>wrapper end</p>",
            "</section>",
            "<p style='margin-top:11px'>below wrapper</p>",
            "<p style='margin-bottom:13px'>above grid</p>",
            "<table><tr><td><p style='margin:55px 0'>in grid</p></td><td>right cell</td></tr></table>",
            "<p style='margin-top:17px'>below grid</p>",
            "<p style='margin-bottom:10px'>above empty element</p>",
            "<section></section><p style='margin-top:5px'>below empty element</p>",
        );
        let collapsed = spacing(body, BlockMarginMode::Collapse);
        let expected = [
            ("wrapper start", 13.0 + 5.0),
            ("wrapper end", 7.0),
            ("below wrapper", 17.0 + 7.0),
            ("in grid", 13.0),
            ("right cell", 0.0),
            ("below grid", 17.0),
            ("below empty element", 10.0),
        ];
        for (block, expected) in expected {
            assert_eq!(gap(&collapsed, block), expected, "{block}");
        }
    }

    #[test]
    fn semantic_html5_block_containers_collapse_child_margins() {
        let layout = spacing(
            "<p style='margin-bottom:10px'>before</p><main style='margin:20px 0 30px'><p style='margin:40px 0 50px'>inside</p></main><p style='margin-top:60px'>after</p>",
            BlockMarginMode::Collapse,
        );
        assert_eq!(gap(&layout, "inside"), 40.0);
        assert_eq!(gap(&layout, "after"), 60.0);
    }

    #[test]
    fn background_paint_does_not_stop_wrapper_margin_collapse() {
        let layout = spacing(
            "<p style='margin-bottom:10px'>before</p><section style='background:#ddd;margin:20px 0 30px'><p style='margin:40px 0 50px'>inside</p></section><p style='margin-top:60px'>after</p>",
            BlockMarginMode::Collapse,
        );
        assert_eq!(gap(&layout, "inside"), 40.0);
        assert_eq!(gap(&layout, "after"), 60.0);
    }

    #[test]
    #[ignore = "CREngine pixel parity was retired on 2026-12-14 (docs/plan.md, Direction reset). This pins CREngine's margin choices (stock pitches, a cell paragraph margin CREngine drops, which block an empty box's collapsed margin is credited to); Reader follows CSS and the total gap is unchanged."]
    fn empty_block_margins_collapse_as_one_set_until_real_content() {
        let body = concat!(
            "<p style='margin:0 0 10px'>before</p>",
            "<section style='background:#ddd;height:0;min-height:0;margin:3px 0 7px'></section>",
            "<p style='margin:5px 0 0'>after</p>",
        );
        let collapsed = spacing(body, BlockMarginMode::Collapse);
        assert_eq!(collapsed.iter().map(|(_, gap)| gap).sum::<f32>(), 10.0);
        assert_eq!(gap(&collapsed, "after"), 0.0);

        let separate = spacing(body, BlockMarginMode::Separate);
        assert_eq!(separate.iter().map(|(_, gap)| gap).sum::<f32>(), 25.0);

        let nested = spacing(
            concat!(
                "<p style='margin-bottom:10px'>before</p>",
                "<section style='background:#ddd;margin:3px 0 7px'>",
                "<div style='height:0;min-height:0;margin:1px 0 2px'></div>",
                "</section>",
                "<p style='margin-top:5px'>after</p>",
            ),
            BlockMarginMode::Collapse,
        );
        assert_eq!(nested.iter().map(|(_, gap)| gap).sum::<f32>(), 10.0);

        let source_less = concat!(
            "<p style='margin-bottom:10px'>before</p>",
            "<section style='height:0;min-height:0;margin:3px 0 7px'>",
            "<div style='height:0;min-height:0;margin:1px 0 2px'></div>",
            "</section>",
            "<p style='margin-top:5px'>after</p>",
        );
        let collapsed = spacing(source_less, BlockMarginMode::Collapse);
        assert_eq!(gap(&collapsed, "after"), 10.0);

        let separate = spacing(source_less, BlockMarginMode::Separate);
        assert_eq!(separate.iter().map(|(_, gap)| gap).sum::<f32>(), 28.0);
        let unbacked_margins = concat!(
            "<p style='margin:0'>before</p>",
            "<section style='height:0;min-height:0;margin:3px 0 7px'>",
            "<div style='height:0;min-height:0;margin:1px 0 2px'></div>",
            "</section>",
            "<p style='margin:0'>after</p>",
        );
        let collapsed = spacing(unbacked_margins, BlockMarginMode::Collapse);
        assert_eq!(gap(&collapsed, "after"), 7.0);
        assert!(suppresses_gap_after(
            unbacked_margins,
            BlockMarginMode::Collapse,
            "before",
        ));

        let explicit_break = spacing(
            concat!(
                "<p style='margin-bottom:10px'>before</p>",
                "<p style='margin:3px 0 7px'><br/></p>",
                "<p style='margin-top:5px'>after</p>",
            ),
            BlockMarginMode::Collapse,
        );
        assert_eq!(gap(&explicit_break, "after"), 7.0);
    }

    #[test]
    fn promoted_inline_block_margins_apply_when_it_owns_the_source_block() {
        let layout = spacing(
            "<p style='margin:0'>before</p><p style='margin:0'><span style='display:block;margin:12px 0'>owned block</span></p><p style='margin:0'>after</p>",
            BlockMarginMode::Separate,
        );
        assert_eq!(gap(&layout, "owned block"), 12.0);
        assert_eq!(gap(&layout, "after"), 12.0);
    }

    #[test]
    fn promoted_inline_block_margins_span_multiple_owned_source_blocks() {
        let separate = spacing(
            "<p style='margin:0'>before</p><span style='display:block;margin:12px 0'><p style='margin:0'>First nested block</p><p style='margin:0'>Second nested block</p></span><p style='margin:0'>after</p>",
            BlockMarginMode::Separate,
        );
        assert_eq!(gap(&separate, "First nested block"), 12.0);
        assert_eq!(gap(&separate, "Second nested block"), 0.0);
        assert_eq!(gap(&separate, "after"), 12.0);

        let collapsed = spacing(
            "<p style='margin:0 0 5px'>before</p><span style='display:block;margin:12px 0'><p style='margin:7px 0'>First nested block</p><p style='margin:9px 0'>Second nested block</p></span><p style='margin:0'>after</p>",
            BlockMarginMode::Collapse,
        );
        assert_eq!(gap(&collapsed, "First nested block"), 12.0);
        assert_eq!(gap(&collapsed, "Second nested block"), 9.0);
        assert_eq!(gap(&collapsed, "after"), 12.0);
    }

    #[test]
    fn promoted_inline_block_margins_do_not_move_mixed_source_text() {
        let layout = spacing(
            "<p style='margin:0'>before <span style='display:block;margin:12px 0'>promoted</span> after</p>",
            BlockMarginMode::Separate,
        );
        let (_, gap) = layout
            .iter()
            .find(|(text, _)| text.contains("before") && text.contains("promoted"))
            .unwrap();
        assert_eq!(*gap, 0.0);
    }

    #[test]
    #[ignore = "CREngine pixel parity was retired on 2026-12-14 (docs/plan.md, Direction reset). This pins CREngine's margin choices (stock pitches, a cell paragraph margin CREngine drops, which block an empty box's collapsed margin is credited to); Reader follows CSS and the total gap is unchanged."]
    fn native_margin_pitches_and_canonical_resume_survive_provider_reflow() {
        let book = crate::test_fixture("render-modes.epub");
        let fonts = [crate::test_fixture("fonts/NotoSans-Regular.ttf")];
        let settings = Settings {
            width: 1264,
            height: 1606,
            font_size: 40.0,
            line_height: 1.10,
            ..Settings::default()
        };
        let pairs = [
            ("Before joined margins", "After joined margins"),
            ("Before negative margins", "After negative margins"),
            ("Before net negative gap", "After net negative gap"),
        ];
        let pitches = |probe: &Probe| {
            pairs.map(|(left, right)| {
                let top = |phrase| probe.anchor_top(&probe.matches(phrase)[0]).unwrap();
                top(right) - top(left)
            })
        };
        let mut control = Probe::open(&book, Engine::Parley, &fonts, settings, 0).unwrap();
        let baseline = pitches(&control);
        let original = control.capture(0).unwrap();
        let start = control.matches("After joined margins")[0].clone();
        let end = Anchor {
            raw_caret: None,
            offset: start.offset + "After".len(),
            ..start.clone()
        };
        let saved = serde_json::to_vec(&control.select_range(&start, &end).unwrap()).unwrap();
        let restored: crate::selection::TextSelection = serde_json::from_slice(&saved).unwrap();

        for (mode, expected_margins, native) in [
            (BlockMarginMode::Ignore, [0., 0., 0.], [64., 64., 64.]),
            (
                BlockMarginMode::Separate,
                [120., 72., 7.],
                [184., 136., 71.],
            ),
            (BlockMarginMode::Collapse, [80., 39., 0.], [144., 103., 64.]),
            (
                BlockMarginMode::CollapseNegative,
                [80., 39., -18.],
                [144., 103., 46.],
            ),
        ] {
            let cfg = Settings {
                block_margins: mode,
                ..settings
            };
            let mut probe = Probe::open(&book, Engine::Parley, &fonts, cfg, 0).unwrap();
            let measured = pitches(&probe);
            println!(
                "{mode:?} Reader pitches={measured:?}; control={baseline:?}; stock={native:?}"
            );
            for i in 0..pairs.len() {
                assert!(((measured[i] - baseline[i]) - expected_margins[i]).abs() < 0.01);
                assert_eq!(64.0 + expected_margins[i], native[i]);
            }
            let selection = probe.select_range(&restored.start, &restored.end).unwrap();
            assert_eq!(selection, restored);
            assert_eq!(probe.matches("After joined margins")[0], restored.start);
            let page = probe.page_for(&restored.start).unwrap();
            let rect = probe.selection_rects(page, &selection)[0];
            let x = rect.x as f32 + rect.width as f32 * 0.5;
            let y = rect.y as f32 + rect.height as f32 * 0.5;
            assert_eq!(probe.word_at(page, x, y), Some(restored.clone()));

            let frame = probe.capture(0).unwrap();
            if mode == BlockMarginMode::Ignore {
                assert_eq!(frame, original);
            } else {
                assert_ne!(frame, original);
            }
            if let Some(dir) = std::env::var_os("READER_BLOCK_MARGINS_CAPTURE_DIR") {
                let path = std::path::PathBuf::from(dir).join(format!("{mode:?}.png"));
                image::GrayImage::from_raw(settings.width, settings.height, frame)
                    .unwrap()
                    .save(path)
                    .unwrap();
            }
        }
    }

    #[test]
    fn a_saved_source_range_resumes_on_its_new_page_after_margin_reflow() {
        let book = crate::test_fixture("render-modes.epub");
        let fonts = [crate::test_fixture("fonts/NotoSans-Regular.ttf")];
        let settings = Settings {
            height: 600,
            font_size: 40.0,
            line_height: 1.10,
            ..Settings::default()
        };
        let phrase = "After net negative gap";
        let baseline = Probe::open(&book, Engine::Parley, &fonts, settings, 0).unwrap();
        let start = baseline.matches(phrase)[0].clone();
        let end = Anchor {
            raw_caret: None,
            offset: start.offset + phrase.len(),
            ..start.clone()
        };
        let original = baseline.select_range(&start, &end).unwrap();
        let original_page = baseline.page_for(&start).unwrap();

        let changed = Settings {
            block_margins: BlockMarginMode::CollapseNegative,
            ..settings
        };
        let reopened = Probe::open(&book, Engine::Parley, &fonts, changed, 0).unwrap();
        let new_page = reopened.page_for(&start).unwrap();
        assert!(new_page > original_page);
        let restored = reopened
            .select_range(&original.start, &original.end)
            .unwrap();
        assert_eq!(restored, original);
        assert_eq!(restored.text, phrase);
        assert!(!reopened.selection_rects(new_page, &restored).is_empty());
        assert!(
            reopened
                .selection_rects(original_page, &restored)
                .is_empty()
        );
    }
}

#[cfg(test)]
mod parent_tests;
