//! Table repair follows computed display while leaving publisher source boxes intact.
use super::{Cell, MAX_COLUMNS, TableKey, TableRowSource};
use crate::{
    book_style::{Style, WritingMode, flow::Display},
    source::{Source, is_block_tag},
};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    ops::Range,
};

const MAX_REPAIRED_CELLS: usize = 2048;
const MAX_COLUMN_GROUP_DEPTH: usize = 16;

#[derive(Clone, Copy)]
pub(crate) struct Grid {
    pub explicit_root: Option<usize>,
}

pub(crate) struct ColumnHint {
    pub element: Option<usize>,
    /// Column-group ancestors ordered from nearest to outermost.
    pub group_elements: Vec<usize>,
}

pub(super) struct CssTables {
    cells: Vec<(usize, Cell)>,
    grids: BTreeMap<usize, Grid>,
    row_sources: BTreeMap<usize, Vec<TableRowSource>>,
    column_styles: BTreeMap<usize, Vec<ColumnHint>>,
    anonymous_cell_aliases: BTreeMap<usize, usize>,
    owners: Vec<Option<usize>>,
    text_cells: HashMap<(usize, usize, usize, usize), Cell>,
    text_owners: HashSet<usize>,
}

struct CssCell {
    element: usize,
    members: Vec<usize>,
    anonymous: bool,
    row_text: Option<(usize, usize)>,
}

struct CssRow {
    cells: Vec<CssCell>,
    group: usize,
    row_element: Option<usize>,
    group_element: Option<usize>,
}

#[derive(Clone)]
struct SourceTextSpan {
    block: usize,
    owner: usize,
    bytes: Range<usize>,
}

enum RowPart {
    Anonymous {
        members: Vec<usize>,
        spans: Vec<SourceTextSpan>,
    },
    Cell(usize),
}

impl CssTables {
    pub(super) fn plan(source: &Source, styles: &[Style]) -> Option<Self> {
        let supported = SourceCells::new(source, styles);
        if !source
            .elements
            .iter()
            .zip(styles)
            .any(|(el, style)| available(el, style) && style.display == Display::TableCell)
            && supported.anonymous_cells.is_empty()
            && supported.direct_text_roles.is_empty()
        {
            return None;
        }
        let mut children = vec![Vec::new(); source.elements.len()];
        let mut inside_table = Vec::with_capacity(children.len());
        for (index, el) in source.elements.iter().enumerate() {
            if let Some(parent) = el.parent {
                children[parent].push(index);
            }
            inside_table.push(el.parent.is_some_and(|parent| {
                inside_table[parent]
                    || is_table_role(styles[parent].display)
                    || source.elements[parent].tag == "table"
            }));
        }
        let mut plan = Self {
            cells: Vec::new(),
            grids: BTreeMap::new(),
            row_sources: BTreeMap::new(),
            column_styles: BTreeMap::new(),
            anonymous_cell_aliases: BTreeMap::new(),
            owners: vec![None; source.elements.len()],
            text_cells: HashMap::new(),
            text_owners: supported.text_owners.clone(),
        };
        for (index, el) in source.elements.iter().enumerate() {
            let css_root = el.tag != "table"
                && matches!(styles[index].display, Display::Table | Display::InlineTable);
            if !available(el, &styles[index])
                || inside_table[index] && !css_root
                || (!is_block_tag(&el.tag)
                    && !matches!(styles[index].display, Display::Table | Display::InlineTable))
                || el.anonymous
            {
                continue;
            }
            match styles[index].display {
                Display::Table | Display::InlineTable if el.tag != "table" => {
                    if supported.unmapped_role_content(index) {
                        continue;
                    }
                    let direct_text_root = supported.direct_text_role(index);
                    let items: Vec<_> = if direct_text_root {
                        std::iter::once(index)
                            .chain(children[index].iter().copied().filter(|&part| {
                                table_decoration(styles[part].display)
                                    || styles[part].flow.suppressed
                            }))
                            .collect()
                    } else {
                        children[index].clone()
                    };
                    if items.iter().all(|&part| {
                        styles[part].flow.suppressed
                            || table_child(styles[part].display)
                            || table_decoration(styles[part].display)
                            || supported.anonymous_cell(part)
                            || supported.direct_text_role(part)
                    }) {
                        plan.append(Some(index), &items, &supported, &children, source, styles);
                        if plan.grids.contains_key(&index) {
                            let track_count = plan
                                .cells
                                .iter()
                                .find(|(_, cell)| cell.table == TableKey::Css(index))
                                .map_or(0, |(_, cell)| usize::from(cell.columns));
                            let mut columns = Vec::new();
                            let mut complete = true;
                            for part in items {
                                if styles[part].flow.suppressed {
                                    continue;
                                }
                                match styles[part].display {
                                    Display::TableColumn => {
                                        complete &= push_column_tracks(
                                            &mut columns,
                                            source,
                                            part,
                                            Some(part),
                                            &[],
                                            track_count,
                                        );
                                    }
                                    Display::TableColumnGroup => {
                                        complete &= append_column_group(
                                            &mut columns,
                                            source,
                                            styles,
                                            &children,
                                            part,
                                            track_count,
                                            &mut Vec::new(),
                                        );
                                    }
                                    _ => (),
                                }
                            }
                            if complete && !columns.is_empty() {
                                plan.column_styles.insert(index, columns);
                            }
                        }
                    }
                }
                Display::Block => {
                    for run in children[index].split(|&part| {
                        !styles[part].flow.suppressed && !table_child(styles[part].display)
                    }) {
                        plan.append(None, run, &supported, &children, source, styles);
                    }
                }
                _ => (),
            }
        }
        if plan.grids.is_empty() {
            return None;
        }
        let set: HashSet<_> = plan.cells.iter().map(|&(index, _)| index).collect();
        for (index, el) in source.elements.iter().enumerate() {
            plan.owners[index] = if supported.text_owners.contains(&index) {
                None
            } else if set.contains(&index) {
                Some(index)
            } else if let Some(&owner) = plan.anonymous_cell_aliases.get(&index) {
                Some(owner)
            } else {
                el.parent.and_then(|parent| plan.owners[parent])
            };
        }
        Some(plan)
    }

    fn append(
        &mut self,
        explicit_root: Option<usize>,
        items: &[usize],
        supported: &SourceCells,
        children: &[Vec<usize>],
        source: &Source,
        styles: &[Style],
    ) {
        let Some(rows) = build_rows(items, children, styles, supported) else {
            return;
        };
        let Some(first) = rows
            .iter()
            .flat_map(|row| &row.cells)
            .map(|cell| cell.element)
            .next()
        else {
            return;
        };
        let total = rows.iter().map(|row| row.cells.len()).sum::<usize>();
        if total > MAX_REPAIRED_CELLS.saturating_sub(self.cells.len()) {
            return;
        }
        let mut group_ends = vec![rows.len(); rows.len()];
        let mut group_end = rows.len();
        for row in (0..rows.len()).rev() {
            if row + 1 == rows.len() || rows[row].group != rows[row + 1].group {
                group_end = row + 1;
            }
            group_ends[row] = group_end;
        }
        let mut occupied_until = [0usize; MAX_COLUMNS];
        let mut positioned = Vec::with_capacity(total);
        let mut columns = 0usize;
        for (row_index, row) in rows.iter().enumerate() {
            let mut column = 0usize;
            for css_cell in &row.cells {
                let element = css_cell.element;
                let mixed_direct_text = css_cell.row_text.is_some_and(|(row, run)| {
                    supported
                        .row_text_run(row, run)
                        .is_some_and(|spans| !spans.is_empty())
                });
                if !css_cell
                    .members
                    .iter()
                    .all(|&member| supported.eligible(member))
                    || css_cell.anonymous
                        && css_cell.members.iter().any(|&member| {
                            supported.anonymous_cell_requires_atomic_layout(member)
                                && styles[member].display != Display::InlineBlock
                        })
                        && css_cell.members.len() > 1
                    || css_cell.anonymous
                        && css_cell.members.iter().any(|&member| {
                            supported.styled_anonymous(member)
                                && supported.collapsed_table_child_border(member)
                        })
                    || css_cell.anonymous
                        && mixed_direct_text
                        && css_cell.members.iter().any(|&member| {
                            let style = &styles[member];
                            matches!(style.display, Display::Block | Display::RunIn)
                                && (style.background.is_some()
                                    || style.borders.is_some()
                                    || anonymous_cell_geometry(style))
                        })
                {
                    return;
                }
                let span = if css_cell.anonymous {
                    1
                } else {
                    source.elements[element].table_column_span.max(1)
                };
                if span > MAX_COLUMNS {
                    return;
                }
                while column + span <= MAX_COLUMNS
                    && occupied_until[column..column + span]
                        .iter()
                        .any(|&end| end > row_index)
                {
                    column += 1;
                }
                if column + span > MAX_COLUMNS {
                    return;
                }
                let rows_high = if css_cell.anonymous {
                    1
                } else {
                    source.elements[element].table_row_span
                };
                let after_row = if rows_high == 0 {
                    group_ends[row_index]
                } else {
                    row_index + rows_high.min(group_ends[row_index] - row_index)
                };
                occupied_until[column..column + span].fill(after_row);
                positioned.push((
                    element,
                    row_index,
                    after_row,
                    column,
                    span,
                    css_cell.anonymous,
                    css_cell.members.len() == 1,
                    css_cell.row_text,
                ));
                column += span;
            }
            columns = columns.max(column);
        }
        if let Some(root) = explicit_root {
            let Some(declared_columns) = declared_column_count(source, styles, children, root)
            else {
                return;
            };
            columns = columns.max(declared_columns);
        }
        if columns == 0 {
            return;
        }
        let key = explicit_root.unwrap_or(first);
        let rtl = supported.rtl.contains(&first);
        let mut added_cells = Vec::with_capacity(positioned.len());
        let mut text_cells = HashMap::new();
        for (element, row, after_row, column, span, anonymous, single_member, text_run) in
            positioned
        {
            let mixed_direct_text = text_run.is_some_and(|(row, run)| {
                supported
                    .row_text_run(row, run)
                    .is_some_and(|spans| !spans.is_empty())
            });
            let cell = Cell {
                table: TableKey::Css(key),
                row,
                after_row,
                fractions: None,
                css_fractions: None,
                column: column as u8,
                span: span as u8,
                columns: columns as u8,
                rtl,
                anonymous,
                styled_anonymous: anonymous
                    && !mixed_direct_text
                    && single_member
                    && supported.styled_anonymous(element),
            };
            added_cells.push((element, cell));
            if let Some((row_owner, run_index)) = text_run {
                let Some(spans) = supported.row_text_run(row_owner, run_index) else {
                    return;
                };
                for source_span in spans {
                    let span_key = (
                        source_span.block,
                        source_span.owner,
                        source_span.bytes.start,
                        source_span.bytes.end,
                    );
                    if text_cells.insert(span_key, cell).is_some() {
                        return;
                    }
                }
            }
        }
        self.grids.insert(key, Grid { explicit_root });
        self.row_sources.insert(
            key,
            rows.iter()
                .map(|row| TableRowSource {
                    row: row.row_element,
                    group: row.group_element,
                })
                .collect(),
        );
        for css_cell in rows.iter().flat_map(|row| &row.cells) {
            for &member in css_cell.members.iter().skip(1) {
                self.anonymous_cell_aliases.insert(member, css_cell.element);
            }
        }
        self.cells.extend(added_cells);
        self.text_cells.extend(text_cells);
    }

    pub(super) fn cells(&self) -> impl Iterator<Item = (usize, Cell)> + '_ {
        self.cells.iter().copied()
    }
    pub(super) fn grid(&self, key: usize) -> Option<Grid> {
        self.grids.get(&key).copied()
    }
    pub(super) fn row_sources(&self, key: usize) -> Option<&[TableRowSource]> {
        self.row_sources.get(&key).map(Vec::as_slice)
    }
    pub(super) fn column_styles(&self, key: usize) -> Option<&[ColumnHint]> {
        self.column_styles.get(&key).map(Vec::as_slice)
    }
    pub(super) fn explicit_root(&self, index: usize) -> bool {
        self.grids
            .get(&index)
            .is_some_and(|grid| grid.explicit_root == Some(index))
    }
    pub(super) fn owner(&self, element: usize) -> Option<usize> {
        self.owners[element]
    }
    pub(super) fn text_cell(
        &self,
        block: usize,
        owner: usize,
        bytes: &Range<usize>,
    ) -> Option<Cell> {
        self.text_cells
            .get(&(block, owner, bytes.start, bytes.end))
            .copied()
    }
    pub(super) fn is_text_owner(&self, element: usize) -> bool {
        self.text_owners.contains(&element)
    }
}

fn available(element: &crate::source::Element, style: &Style) -> bool {
    !element.selector_only
        && !style.flow.suppressed
        && style.writing_mode == WritingMode::Horizontal
        && style.float_side.is_none()
}

fn table_child(display: Display) -> bool {
    matches!(
        display,
        Display::TableCell
            | Display::TableRow
            | Display::TableRowGroup
            | Display::TableHeaderGroup
            | Display::TableFooterGroup
    )
}
fn is_table_role(display: Display) -> bool {
    table_child(display) || matches!(display, Display::Table | Display::InlineTable)
}

fn table_decoration(display: Display) -> bool {
    matches!(
        display,
        Display::TableCaption | Display::TableColumnGroup | Display::TableColumn
    )
}

fn anonymous_cell_content(display: Display) -> bool {
    matches!(
        display,
        Display::Block | Display::Inline | Display::InlineBlock | Display::Ruby | Display::RunIn
    )
}

fn anonymous_cell_parent(display: Display) -> bool {
    matches!(
        display,
        Display::Table
            | Display::InlineTable
            | Display::TableRow
            | Display::TableRowGroup
            | Display::TableHeaderGroup
            | Display::TableFooterGroup
    )
}

fn anonymous_cell_geometry(style: &Style) -> bool {
    style.borders.is_some()
        || style
            .padding
            .iter()
            .chain(&style.vertical_padding)
            .any(|edge| !edge.is_zero())
}

fn bounded_inline_box_height(style: &Style) -> bool {
    let supported = |value: Option<crate::book_style::ImageLength>| {
        value.is_none_or(|value| {
            matches!(
                value,
                crate::book_style::ImageLength::Auto
                    | crate::book_style::ImageLength::Pixels(_)
                    | crate::book_style::ImageLength::Physical(_)
                    | crate::book_style::ImageLength::Em(_)
                    | crate::book_style::ImageLength::RootEm(_)
            )
        })
    };
    supported(style.image_height)
        && supported(style.min_height)
        && supported(style.image_max_height)
}

// A single block child can safely supply its fill and box edges because its
// auto width and content height fill the synthetic cell. An isolated,
// auto-sized inline-block can use the same cell painter. Grouped block
// children carry background through mapped text ranges; atomic inline-blocks
// and grouped border/padding need child-local geometry.
fn anonymous_cell_style(style: &Style) -> bool {
    let inline_box = style.display == Display::InlineBlock;
    let single_block = matches!(style.display, Display::Block | Display::RunIn);
    let bounded_inline_box = !inline_box
        || (bounded_inline_box_height(style)
            && !matches!(
                style.image_width,
                Some(crate::book_style::ImageLength::FitContent)
            ));
    let zero_margin = |margin| match margin {
        crate::book_style::BoxMargin::Auto => true,
        crate::book_style::BoxMargin::Length(length) => length.is_zero(),
    };
    // `vertical-align` has no effect on block/run-in children. A semantic
    // table tag demoted to one of these displays must still reach anonymous
    // cell fix-up; inline members keep their line-level vertical alignment.
    (!style.table_valign_explicit || matches!(style.display, Display::Block | Display::RunIn))
        && style.vertical_margin.iter().all(|margin| margin.is_zero())
        && style.horizontal_margin.iter().copied().all(zero_margin)
        && style.page_breaks == Default::default()
        && style.clear == Default::default()
        && (style.min_width.is_none() || inline_box)
        && (style.min_height.is_none() || inline_box)
        && bounded_inline_box
        && (!anonymous_cell_geometry(style)
            || (single_block || inline_box)
                && style.horizontal_margin.iter().all(|margin| {
                    matches!(margin, crate::book_style::BoxMargin::Length(length)
                        if length.is_zero())
                }))
        && (style.background.is_none() || single_block || inline_box)
}

/// Repeat a column width hint across its bounded HTML `span` count. If the
/// source attribute inventory was truncated, leave the grid usable but omit
/// all declared-column hints rather than guessing the track mapping.
fn column_span(source: &Source, span_element: usize) -> Option<usize> {
    let span_source = &source.elements[span_element];
    let span = if span_source.tag.eq_ignore_ascii_case("col")
        || span_source.tag.eq_ignore_ascii_case("colgroup")
    {
        span_source.table_track_span.max(1)
    } else {
        1
    };
    Some(span)
}

fn declared_column_count(
    source: &Source,
    styles: &[Style],
    children: &[Vec<usize>],
    root: usize,
) -> Option<usize> {
    children[root]
        .iter()
        .filter(|&&element| !styles[element].flow.suppressed)
        .try_fold(0usize, |total, &element| {
            let declared = match styles[element].display {
                Display::TableColumn => column_span(source, element)?,
                Display::TableColumnGroup => {
                    declared_column_group_count(source, styles, children, element, 1)?
                }
                _ => 0,
            };
            let count = total.checked_add(declared)?;
            (count <= MAX_COLUMNS).then_some(count)
        })
}

fn declared_column_group_count(
    source: &Source,
    styles: &[Style],
    children: &[Vec<usize>],
    group: usize,
    depth: usize,
) -> Option<usize> {
    if depth > MAX_COLUMN_GROUP_DEPTH {
        return None;
    }
    let active: Vec<_> = children[group]
        .iter()
        .copied()
        .filter(|&element| !styles[element].flow.suppressed)
        .collect();
    if active.is_empty() {
        return column_span(source, group);
    }
    active.into_iter().try_fold(0usize, |total, element| {
        let declared = match styles[element].display {
            Display::TableColumn => column_span(source, element)?,
            Display::TableColumnGroup => {
                declared_column_group_count(source, styles, children, element, depth + 1)?
            }
            _ => 0,
        };
        let count = total.checked_add(declared)?;
        (count <= MAX_COLUMNS).then_some(count)
    })
}

fn push_column_tracks(
    columns: &mut Vec<ColumnHint>,
    source: &Source,
    span_element: usize,
    element: Option<usize>,
    group_elements: &[usize],
    track_count: usize,
) -> bool {
    let Some(span) = column_span(source, span_element) else {
        return false;
    };
    let remaining = track_count.saturating_sub(columns.len());
    columns.extend((0..span.min(remaining)).map(|_| ColumnHint {
        element,
        group_elements: group_elements.iter().rev().copied().collect(),
    }));
    true
}

fn append_column_group(
    columns: &mut Vec<ColumnHint>,
    source: &Source,
    styles: &[Style],
    children: &[Vec<usize>],
    group: usize,
    track_count: usize,
    ancestors: &mut Vec<usize>,
) -> bool {
    if ancestors.len() >= MAX_COLUMN_GROUP_DEPTH {
        return false;
    }
    ancestors.push(group);
    let active: Vec<_> = children[group]
        .iter()
        .copied()
        .filter(|&child| !styles[child].flow.suppressed)
        .collect();
    let mut complete = true;
    if active.is_empty() {
        complete &= push_column_tracks(columns, source, group, None, ancestors, track_count);
    } else {
        for child in active {
            match styles[child].display {
                Display::TableColumn => {
                    complete &= push_column_tracks(
                        columns,
                        source,
                        child,
                        Some(child),
                        ancestors,
                        track_count,
                    );
                }
                Display::TableColumnGroup => {
                    complete &= append_column_group(
                        columns,
                        source,
                        styles,
                        children,
                        child,
                        track_count,
                        ancestors,
                    );
                }
                _ => complete = false,
            }
        }
    }
    ancestors.pop();
    complete
}

fn build_rows(
    items: &[usize],
    children: &[Vec<usize>],
    styles: &[Style],
    supported: &SourceCells,
) -> Option<Vec<CssRow>> {
    let mut rows = Vec::new();
    let mut implicit_row = Vec::new();
    let mut anonymous_cell = Vec::new();
    let mut group = 0usize;
    let mut group_element = None;
    let flush_row = |implicit: &mut Vec<CssCell>, rows: &mut Vec<_>, group, group_element| {
        if !implicit.is_empty() {
            rows.push(CssRow {
                cells: std::mem::take(implicit),
                group,
                row_element: None,
                group_element,
            });
        }
    };
    let flush_cell = |members: &mut Vec<usize>, row: &mut Vec<CssCell>| {
        if !members.is_empty() {
            let members = std::mem::take(members);
            row.push(CssCell {
                element: members[0],
                members,
                anonymous: true,
                row_text: None,
            });
        }
    };
    for &index in items {
        if supported.unmapped_role_content(index) {
            return None;
        }
        if styles[index].flow.suppressed {
            continue;
        }
        if supported.anonymous_cell(index) {
            anonymous_cell.push(index);
            continue;
        }
        if supported.direct_text_role(index)
            && matches!(styles[index].display, Display::Table | Display::InlineTable)
        {
            anonymous_cell.push(index);
            continue;
        }
        match styles[index].display {
            Display::TableCell => {
                flush_cell(&mut anonymous_cell, &mut implicit_row);
                implicit_row.push(CssCell {
                    element: index,
                    members: vec![index],
                    anonymous: false,
                    row_text: None,
                });
            }
            Display::TableRow => {
                flush_cell(&mut anonymous_cell, &mut implicit_row);
                flush_row(&mut implicit_row, &mut rows, group, group_element);
                rows.push(CssRow {
                    cells: row_cells(index, children, styles, supported)?,
                    group,
                    row_element: Some(index),
                    group_element,
                });
            }
            Display::TableRowGroup | Display::TableHeaderGroup | Display::TableFooterGroup => {
                flush_cell(&mut anonymous_cell, &mut implicit_row);
                flush_row(&mut implicit_row, &mut rows, group, group_element);
                group += 1;
                let row_group = group;
                let row_group_element = Some(index);
                if supported.direct_text_role(index) {
                    rows.push(CssRow {
                        cells: vec![CssCell {
                            element: index,
                            members: vec![index],
                            anonymous: true,
                            row_text: None,
                        }],
                        group: row_group,
                        row_element: None,
                        group_element: row_group_element,
                    });
                    group += 1;
                    group_element = None;
                    continue;
                }
                let mut group_cells = Vec::new();
                let mut group_anonymous_cell = Vec::new();
                for &row in &children[index] {
                    if styles[row].flow.suppressed {
                        continue;
                    }
                    if supported.anonymous_cell(row) {
                        group_anonymous_cell.push(row);
                        continue;
                    }
                    match styles[row].display {
                        Display::TableCell => {
                            flush_cell(&mut group_anonymous_cell, &mut group_cells);
                            group_cells.push(CssCell {
                                element: row,
                                members: vec![row],
                                anonymous: false,
                                row_text: None,
                            });
                        }
                        Display::TableRow => {
                            flush_cell(&mut group_anonymous_cell, &mut group_cells);
                            flush_row(&mut group_cells, &mut rows, row_group, row_group_element);
                            rows.push(CssRow {
                                cells: row_cells(row, children, styles, supported)?,
                                group: row_group,
                                row_element: Some(row),
                                group_element: row_group_element,
                            });
                        }
                        _ => return None,
                    }
                }
                flush_cell(&mut group_anonymous_cell, &mut group_cells);
                flush_row(&mut group_cells, &mut rows, row_group, row_group_element);
                group += 1;
                group_element = None;
            }
            // Captions and column declarations interrupt a run of anonymous
            // cells at the table root. Their own placement/width is handled
            // by dedicated plans, but cells after them start a new row.
            Display::TableCaption | Display::TableColumnGroup | Display::TableColumn => {
                flush_cell(&mut anonymous_cell, &mut implicit_row);
                flush_row(&mut implicit_row, &mut rows, group, group_element);
            }
            _ => return None,
        }
    }
    flush_cell(&mut anonymous_cell, &mut implicit_row);
    flush_row(&mut implicit_row, &mut rows, group, group_element);
    Some(rows)
}

fn row_cells(
    root: usize,
    children: &[Vec<usize>],
    styles: &[Style],
    supported: &SourceCells,
) -> Option<Vec<CssCell>> {
    if styles[root].display != Display::TableRow {
        return None;
    }
    if supported.unmapped_role_content(root) {
        return None;
    }
    if supported.direct_text_role(root) {
        return Some(vec![CssCell {
            element: root,
            members: vec![root],
            anonymous: true,
            row_text: None,
        }]);
    }
    if let Some(parts) = supported.row_parts.get(&root) {
        let mut cells = Vec::new();
        let mut text_run = 0;
        for part in parts {
            match part {
                RowPart::Anonymous { members, .. } => {
                    let (element, members) = if members.is_empty() {
                        (root, vec![root])
                    } else {
                        (members[0], members.clone())
                    };
                    cells.push(CssCell {
                        element,
                        members,
                        anonymous: true,
                        row_text: Some((root, text_run)),
                    });
                    text_run += 1;
                }
                RowPart::Cell(child) => {
                    if styles[*child].flow.suppressed
                        || styles[*child].display != Display::TableCell
                    {
                        return None;
                    }
                    cells.push(CssCell {
                        element: *child,
                        members: vec![*child],
                        anonymous: false,
                        row_text: None,
                    });
                }
            }
        }
        return (!cells.is_empty()).then_some(cells);
    }
    let mut cells = Vec::new();
    let mut anonymous_cell = Vec::new();
    for &child in &children[root] {
        if styles[child].flow.suppressed {
            continue;
        }
        if supported.anonymous_cell(child) {
            anonymous_cell.push(child);
            continue;
        }
        if styles[child].display != Display::TableCell {
            return None;
        }
        if !anonymous_cell.is_empty() {
            let members = std::mem::take(&mut anonymous_cell);
            cells.push(CssCell {
                element: members[0],
                members,
                anonymous: true,
                row_text: None,
            });
        }
        cells.push(CssCell {
            element: child,
            members: vec![child],
            anonymous: false,
            row_text: None,
        });
    }
    if !anonymous_cell.is_empty() {
        let members = anonymous_cell;
        cells.push(CssCell {
            element: members[0],
            members,
            anonymous: true,
            row_text: None,
        });
    }
    Some(cells)
}

// Reject shapes whose text cannot be attributed to a canonical cell. Bounded
// nested block and inline table roots retain their own grids and propagate
// intrinsic width upward; unsupported media, floats and boxes keep fallback.
struct SourceCells<'a> {
    source: &'a Source,
    styles: &'a [Style],
    unsupported: HashSet<usize>,
    rtl: HashSet<usize>,
    anonymous_cells: HashSet<usize>,
    direct_text_roles: HashSet<usize>,
    /// Ordered anonymous text runs and explicit cells for CSS inline-table
    /// rows whose complete source text can be mapped to grid positions.
    row_parts: HashMap<usize, Vec<RowPart>>,
    text_owners: HashSet<usize>,
    source_content_blocks: HashSet<usize>,
}

impl<'a> SourceCells<'a> {
    fn new(source: &'a Source, styles: &'a [Style]) -> Self {
        let mut source_block_present = vec![false; source.elements.len()];
        let mut source_content_blocks = HashSet::new();
        for block in &source.blocks {
            source_block_present[block.element] = true;
            if !block.text.is_empty() || !block.images.is_empty() || !block.ruby.is_empty() {
                source_content_blocks.insert(block.element);
            }
        }
        let mut structural_children = vec![false; source.elements.len()];
        for (index, element) in source.elements.iter().enumerate() {
            if let Some(parent) = element.parent
                && (is_table_role(styles[index].display)
                    || matches!(
                        styles[index].display,
                        Display::Block | Display::InlineBlock | Display::RunIn
                    ))
            {
                structural_children[parent] = true;
            }
        }
        let direct_text_roles: HashSet<_> = source
            .blocks
            .iter()
            .filter_map(|block| {
                let index = block.element;
                (matches!(
                    styles[index].display,
                    Display::Table
                        | Display::InlineTable
                        | Display::TableRow
                        | Display::TableRowGroup
                        | Display::TableHeaderGroup
                        | Display::TableFooterGroup
                ) && !block.text.is_empty()
                    && block.images.is_empty()
                    && block.ruby.is_empty()
                    && !structural_children[index]
                    && !source.elements[index].anonymous
                    && available(&source.elements[index], &styles[index]))
                .then_some(index)
            })
            .collect();
        let sized_raster_floats: HashSet<_> = source
            .blocks
            .iter()
            .flat_map(|block| &block.images)
            .filter_map(|image| {
                let element = source.elements.get(image.element)?;
                let style = styles.get(image.element)?;
                (style.float_side.is_some()
                    && style.writing_mode == WritingMode::Horizontal
                    && !style.flow.suppressed
                    && matches!(element.tag.as_str(), "img")
                    && crate::table_widths::fixed_sized_table_image(image, style))
                .then_some(image.element)
            })
            .collect();
        let anonymous_cells: HashSet<_> = source
            .elements
            .iter()
            .enumerate()
            .filter_map(|(index, element)| {
                let parent = element.parent?;
                (anonymous_cell_parent(styles[parent].display)
                    && anonymous_cell_content(styles[index].display)
                    // A source block on the table/row may contain direct text
                    // and inline wrappers in the same DOM run. Retain those
                    // wrappers as members of the generated anonymous cell;
                    // otherwise their text/ruby/image anchors cannot be
                    // mapped back to the row's cell.
                    && (!source_block_present[parent]
                        || styles[parent].display == Display::TableRow)
                    && available(element, &styles[index])
                    && anonymous_cell_style(&styles[index]))
                .then_some(index)
            })
            .collect();
        let row_parts = inline_table_row_parts(source, styles, &anonymous_cells);
        let text_owners = row_parts.keys().copied().collect();
        let mut hosts = Vec::with_capacity(styles.len());
        let mut nested_tables = Vec::with_capacity(styles.len());
        let mut unsupported = HashSet::new();
        for (index, el) in source.elements.iter().enumerate() {
            let inherited = el.parent.and_then(|parent| hosts[parent]);
            let nested_parent = el.parent.and_then(|parent| nested_tables[parent]);
            let nested_root = inherited.is_some()
                && matches!(styles[index].display, Display::Table | Display::InlineTable);
            let explicit_cell_of_mixed_row = el.parent.is_some_and(|parent| {
                row_parts.contains_key(&parent) && styles[index].display == Display::TableCell
            });
            if let Some(owner) = inherited
                && !styles[index].flow.suppressed
                && !explicit_cell_of_mixed_row
                && (styles[index].float_side.is_some() && !sized_raster_floats.contains(&index)
                    || styles[index].float_side.is_none()
                        && is_table_role(styles[index].display)
                        && nested_parent.is_none()
                        && !nested_root)
            {
                unsupported.insert(owner);
            }
            nested_tables.push(if nested_root {
                Some(index)
            } else {
                nested_parent
            });
            hosts.push(
                if styles[index].display == Display::TableCell
                    || anonymous_cells.contains(&index)
                    || direct_text_roles.contains(&index)
                    || row_parts.contains_key(&index)
                {
                    Some(index)
                } else {
                    inherited
                },
            );
        }
        let mut rtl = HashSet::new();
        for block in &source.blocks {
            if styles[block.element].flow.suppressed {
                continue;
            }
            if let Some(host) = hosts[block.element] {
                if (!block.images.is_empty()
                    && (!crate::table_widths::simple_sized_image_block(block, styles)
                        && !crate::table_widths::simple_sized_inline_images(block, styles)
                        || !block_table_for_image(source, styles, host)))
                    || !available(&source.elements[block.element], &styles[block.element])
                    || block.list_item.is_some_and(|item| {
                        styles[item.element].marker_position
                            == crate::list_marker::MarkerPosition::Outside
                            && inside_inline_table_root(source, styles, host)
                            && !inline_table_cell_keeps_outside_markers(
                                source, styles, &hosts, host,
                            )
                    })
                    || row_parts.contains_key(&host)
                        && (!block.images.is_empty()
                            && !block.images.iter().all(|image| {
                                direct_child_under(source, image.element, host).is_some_and(
                                    |child| {
                                        anonymous_cells.contains(&child)
                                            || styles[child].display == Display::TableCell
                                    },
                                )
                            }))
                    || block.table_cell.is_some()
                {
                    unsupported.insert(host);
                }
                if matches!(
                    table_direction(source, styles, host),
                    parley::BaseDirection::Rtl
                ) {
                    rtl.insert(host);
                }
            }
        }
        Self {
            source,
            styles,
            unsupported,
            rtl,
            anonymous_cells,
            direct_text_roles,
            row_parts,
            text_owners,
            source_content_blocks,
        }
    }
    fn anonymous_cell(&self, element: usize) -> bool {
        self.anonymous_cells.contains(&element)
    }
    fn direct_text_role(&self, element: usize) -> bool {
        self.direct_text_roles.contains(&element)
    }
    fn row_text_run(&self, row: usize, run: usize) -> Option<&[SourceTextSpan]> {
        self.row_parts
            .get(&row)?
            .iter()
            .filter_map(|part| match part {
                RowPart::Anonymous { spans, .. } => Some(spans.as_slice()),
                RowPart::Cell(_) => None,
            })
            .nth(run)
    }
    fn unmapped_role_content(&self, element: usize) -> bool {
        self.source_content_blocks.contains(&element)
            && !self.direct_text_role(element)
            && !self.row_parts.contains_key(&element)
            && matches!(
                self.styles[element].display,
                Display::Table
                    | Display::InlineTable
                    | Display::TableRow
                    | Display::TableRowGroup
                    | Display::TableHeaderGroup
                    | Display::TableFooterGroup
            )
    }
    fn eligible(&self, cell: usize) -> bool {
        let el = &self.source.elements[cell];
        available(el, &self.styles[cell])
            && !std::iter::successors(Some(cell), |&index| self.source.elements[index].parent)
                .any(|owner| self.unsupported.contains(&owner))
    }
    fn styled_anonymous(&self, element: usize) -> bool {
        self.anonymous_cells.contains(&element)
            && (self.styles[element].background.is_some()
                || anonymous_cell_geometry(&self.styles[element]))
            && matches!(
                self.styles[element].display,
                Display::Block | Display::InlineBlock | Display::RunIn
            )
    }
    fn anonymous_cell_requires_atomic_layout(&self, element: usize) -> bool {
        if !self.anonymous_cells.contains(&element) {
            return false;
        }
        match self.styles[element].display {
            Display::InlineBlock => true,
            Display::Block | Display::RunIn => anonymous_cell_geometry(&self.styles[element]),
            _ => false,
        }
    }
    fn collapsed_table_child_border(&self, element: usize) -> bool {
        self.styles[element].borders.is_some()
            && std::iter::successors(Some(element), |&index| self.source.elements[index].parent)
                .find(|&index| {
                    matches!(
                        self.styles[index].display,
                        Display::Table | Display::InlineTable
                    )
                })
                .is_some_and(|table| self.styles[table].border_collapse)
    }
}

/// Reconstruct ordered anonymous cells for CSS rows inside inline tables.
/// CRE groups consecutive non-cell children into a generated cell. This path
/// groups direct row text with eligible block/run-in/inline-block children
/// until an explicit cell interrupts the run; unsupported child boxes and
/// incomplete source maps keep normal-flow fallback.
fn inline_table_row_parts(
    source: &Source,
    styles: &[Style],
    anonymous_cells: &HashSet<usize>,
) -> HashMap<usize, Vec<RowPart>> {
    let mut unsupported_child = vec![false; source.elements.len()];
    let mut inline_table_ancestor = vec![false; source.elements.len()];
    let mut cell_children = HashMap::<usize, HashSet<usize>>::new();
    let mut anonymous_children = HashMap::<usize, HashSet<usize>>::new();
    for (index, element) in source.elements.iter().enumerate() {
        if styles[index].display != Display::TableRow {
            continue;
        }
        inline_table_ancestor[index] =
            std::iter::successors(element.parent, |&parent| source.elements[parent].parent).any(
                |ancestor| {
                    source.elements[ancestor].tag != "table"
                        && styles[ancestor].display == Display::InlineTable
                },
            );
    }
    for (index, element) in source.elements.iter().enumerate() {
        let Some(parent) = element.parent.filter(|&parent| {
            styles[parent].display == Display::TableRow && inline_table_ancestor[parent]
        }) else {
            continue;
        };
        if styles[index].flow.suppressed {
            continue;
        }
        if styles[index].display == Display::TableCell {
            cell_children.entry(parent).or_default().insert(index);
        } else if anonymous_cells.contains(&index) {
            anonymous_children.entry(parent).or_default().insert(index);
        } else {
            unsupported_child[parent] = true;
        }
    }
    if cell_children.is_empty() {
        return HashMap::new();
    }

    // Origins are chapter-wide. Restrict the scan to blocks inside a
    // candidate row or to its containing host block so ordinary books with a
    // single table do not pay to inspect unrelated paragraph spans.
    let mut relevant_blocks = vec![false; source.elements.len()];
    for &row in cell_children.keys() {
        let mut ancestor = Some(row);
        while let Some(index) = ancestor {
            relevant_blocks[index] = true;
            ancestor = source.elements[index].parent;
        }
    }
    for index in 0..source.elements.len() {
        let mut ancestor = Some(index);
        while let Some(owner) = ancestor {
            if cell_children.contains_key(&owner) {
                relevant_blocks[index] = true;
                break;
            }
            ancestor = source.elements[owner].parent;
        }
    }

    let candidates: HashSet<_> = cell_children.keys().copied().collect();
    let mut row_parts = HashMap::<usize, Vec<RowPart>>::new();
    let mut invalid_rows = HashSet::new();
    for (block_index, block) in source.blocks.iter().enumerate() {
        if !relevant_blocks[block.element] {
            continue;
        }
        let Some(events) = block.flow_origins.source_flow_events(&block.text) else {
            return HashMap::new();
        };
        for event in events {
            match event {
                crate::flow_projection::SourceFlowEvent::Boundary {
                    element,
                    entering: true,
                    ..
                } if !styles[element].flow.suppressed
                    && styles[element].display == Display::TableCell =>
                {
                    let Some(row) = source.elements[element].parent else {
                        continue;
                    };
                    if !candidates.contains(&row) || !inline_table_ancestor[row] {
                        continue;
                    }
                    let parts = row_parts.entry(row).or_default();
                    if !matches!(parts.last(), Some(RowPart::Cell(previous)) if *previous == element)
                    {
                        parts.push(RowPart::Cell(element));
                    }
                }
                crate::flow_projection::SourceFlowEvent::Boundary {
                    element,
                    entering: true,
                    ..
                } if !styles[element].flow.suppressed
                    && anonymous_cells.contains(&element)
                    && source.elements[element].parent.is_some_and(|row| {
                        candidates.contains(&row) && inline_table_ancestor[row]
                    }) =>
                {
                    let row = source.elements[element].parent.unwrap();
                    let parts = row_parts.entry(row).or_default();
                    if let Some(RowPart::Anonymous { members, .. }) = parts.last_mut() {
                        if !members.contains(&element) {
                            members.push(element);
                        }
                    } else {
                        parts.push(RowPart::Anonymous {
                            members: vec![element],
                            spans: Vec::new(),
                        });
                    }
                }
                crate::flow_projection::SourceFlowEvent::Text {
                    element: owner,
                    bytes: range,
                } => {
                    let Some(text) = block.text.get(range.clone()) else {
                        return HashMap::new();
                    };
                    if text.chars().all(char::is_whitespace) {
                        continue;
                    }
                    let mut current = owner;
                    let mut direct_child = owner;
                    let row = loop {
                        if styles[current].display == Display::TableRow {
                            break Some((current, direct_child));
                        }
                        let Some(parent) = source.elements[current].parent else {
                            break None;
                        };
                        direct_child = current;
                        current = parent;
                    };
                    let Some((row, direct_child)) = row else {
                        continue;
                    };
                    if !candidates.contains(&row) || !inline_table_ancestor[row] {
                        continue;
                    }
                    let structural_child = direct_child_under(source, block.element, row)
                        .filter(|&child| anonymous_cells.contains(&child))
                        .unwrap_or(direct_child);
                    if owner == row
                        || anonymous_cells.contains(&direct_child)
                        || anonymous_cells.contains(&structural_child)
                    {
                        let parts = row_parts.entry(row).or_default();
                        let source_span = SourceTextSpan {
                            block: block_index,
                            owner,
                            bytes: range,
                        };
                        if let Some(RowPart::Anonymous { members, spans }) = parts.last_mut() {
                            if structural_child != row && !members.contains(&structural_child) {
                                members.push(structural_child);
                            }
                            spans.push(source_span);
                        } else {
                            parts.push(RowPart::Anonymous {
                                members: (structural_child != row)
                                    .then_some(structural_child)
                                    .into_iter()
                                    .collect(),
                                spans: vec![source_span],
                            });
                        }
                    } else if styles[direct_child].display == Display::TableCell {
                        let parts = row_parts.entry(row).or_default();
                        if !matches!(parts.last(), Some(RowPart::Cell(previous)) if *previous == direct_child)
                        {
                            parts.push(RowPart::Cell(direct_child));
                        }
                    } else {
                        invalid_rows.insert(row);
                    }
                }
                crate::flow_projection::SourceFlowEvent::Image { index, element } => {
                    let Some(image) = block.images.get(index) else {
                        return HashMap::new();
                    };
                    if image.element != element {
                        return HashMap::new();
                    }
                    let mut current = element;
                    let mut direct_child = element;
                    let row = loop {
                        if styles[current].display == Display::TableRow {
                            break Some((current, direct_child));
                        }
                        let Some(parent) = source.elements[current].parent else {
                            break None;
                        };
                        direct_child = current;
                        current = parent;
                    };
                    let Some((row, direct_child)) = row else {
                        continue;
                    };
                    if !candidates.contains(&row) || !inline_table_ancestor[row] {
                        continue;
                    }
                    let parts = row_parts.entry(row).or_default();
                    if anonymous_cells.contains(&direct_child) {
                        if let Some(RowPart::Anonymous { members, .. }) = parts.last_mut() {
                            if !members.contains(&direct_child) {
                                members.push(direct_child);
                            }
                        } else {
                            parts.push(RowPart::Anonymous {
                                members: vec![direct_child],
                                spans: Vec::new(),
                            });
                        }
                    } else if styles[direct_child].display == Display::TableCell {
                        if !matches!(parts.last(), Some(RowPart::Cell(previous)) if *previous == direct_child)
                        {
                            parts.push(RowPart::Cell(direct_child));
                        }
                    } else {
                        invalid_rows.insert(row);
                    }
                }
                crate::flow_projection::SourceFlowEvent::Boundary { .. } => {}
            }
        }
    }

    // Ruby is valid in a row-owned anonymous cell only when the annotation's
    // DOM wrapper is a supported inline child and every base byte maps to one
    // source-mapped anonymous cell. Ordinary explicit-cell ruby keeps its
    // existing path; ambiguous row ruby rejects only that row candidate.
    for (block_index, block) in source.blocks.iter().enumerate() {
        for ruby in &block.ruby {
            let Some(row) =
                std::iter::successors(Some(ruby.element), |&index| source.elements[index].parent)
                    .find(|&index| styles[index].display == Display::TableRow)
            else {
                continue;
            };
            if !candidates.contains(&row) || !inline_table_ancestor[row] {
                continue;
            }
            let Some(child) = direct_child_under(source, ruby.element, row) else {
                invalid_rows.insert(row);
                continue;
            };
            if styles[child].display == Display::TableCell {
                continue;
            }
            let base = block.text.get(ruby.bytes.clone());
            let mapped = anonymous_cells.contains(&child)
                && base.is_some_and(|text| !text.is_empty())
                && row_parts.get(&row).is_some_and(|parts| {
                    parts.iter().any(|part| {
                        let RowPart::Anonymous { members, spans } = part else {
                            return false;
                        };
                        if !members.contains(&child) {
                            return false;
                        }
                        let mut covered = ruby.bytes.start;
                        for span in spans.iter().filter(|span| span.block == block_index) {
                            if span.bytes.start <= covered && covered < span.bytes.end {
                                covered = span.bytes.end.min(ruby.bytes.end);
                            }
                        }
                        covered == ruby.bytes.end
                    })
                });
            if !mapped {
                invalid_rows.insert(row);
            }
        }
    }

    row_parts
        .into_iter()
        .filter_map(|(row, parts)| {
            let children = cell_children.get(&row)?;
            let anonymous_children = anonymous_children.get(&row);
            if children.is_empty()
                || unsupported_child[row]
                || invalid_rows.contains(&row)
                || styles[row].generated.is_some()
            {
                return None;
            }
            let observed_cells: HashSet<_> = parts
                .iter()
                .filter_map(|part| match part {
                    RowPart::Cell(cell) => Some(*cell),
                    RowPart::Anonymous { .. } => None,
                })
                .collect();
            let observed_anonymous: HashSet<_> = parts
                .iter()
                .filter_map(|part| match part {
                    RowPart::Anonymous { members, .. } => Some(members.as_slice()),
                    RowPart::Cell(_) => None,
                })
                .flatten()
                .copied()
                .collect();
            if !children.is_subset(&observed_cells) {
                return None;
            }
            if anonymous_children.is_some_and(|children| !children.is_subset(&observed_anonymous)) {
                return None;
            }
            if !parts
                .iter()
                .any(|part| matches!(part, RowPart::Anonymous { .. }))
                || !parts.iter().any(|part| matches!(part, RowPart::Cell(_)))
            {
                return None;
            }
            Some((row, parts))
        })
        .collect()
}

fn direct_child_under(source: &Source, element: usize, ancestor: usize) -> Option<usize> {
    let mut current = element;
    loop {
        let parent = source.elements.get(current)?.parent?;
        if parent == ancestor {
            return Some(current);
        }
        current = parent;
    }
}

fn block_table_for_image(source: &Source, styles: &[Style], cell: usize) -> bool {
    let mut ancestor = source.elements[cell].parent;
    while let Some(index) = ancestor {
        match styles[index].display {
            Display::Table | Display::InlineTable => return true,
            _ => ancestor = source.elements[index].parent,
        }
    }
    false
}

fn inside_inline_table_root(source: &Source, styles: &[Style], element: usize) -> bool {
    std::iter::successors(Some(element), |&index| source.elements[index].parent)
        .any(|index| styles[index].display == Display::InlineTable)
}

fn inline_table_cell_keeps_outside_markers(
    source: &Source,
    styles: &[Style],
    hosts: &[Option<usize>],
    cell: usize,
) -> bool {
    let blocks: Vec<_> = source
        .blocks
        .iter()
        .filter(|block| {
            hosts[block.element] == Some(cell) && !styles[block.element].flow.suppressed
        })
        .collect();
    !blocks.is_empty()
        && blocks.iter().all(|block| match block.list_item {
            None => true,
            Some(item) => {
                styles[item.element].marker_position == crate::list_marker::MarkerPosition::Outside
            }
        })
}

fn table_direction(source: &Source, styles: &[Style], cell: usize) -> parley::BaseDirection {
    if matches!(styles[cell].display, Display::Table | Display::InlineTable)
        && styles[cell].direction != parley::BaseDirection::Auto
    {
        return styles[cell].direction;
    }
    let mut ancestor = source.elements[cell].parent;
    while let Some(index) = ancestor {
        let direction = styles[index].direction;
        let display = styles[index].display;
        if matches!(display, Display::Table | Display::InlineTable) {
            if direction != parley::BaseDirection::Auto {
                return direction;
            }
        } else if !is_table_role(display) && direction != parley::BaseDirection::Auto {
            return direction;
        }
        ancestor = source.elements[index].parent;
    }
    parley::BaseDirection::Auto
}

#[cfg(test)]
mod tests;
