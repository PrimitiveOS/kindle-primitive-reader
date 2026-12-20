//! Publisher table strokes belong to cells. Their rectangles share the same
//! column tracks and row starts as text, links and selections.
use crate::{
    book_style::{
        CssLength, Style,
        borders::{Border, Pattern},
    },
    publisher_padding::BoxArea,
    source::Source,
    table_layout::{Cell, TableKey},
    vertical_padding::Fill,
};
use std::{
    collections::{BTreeMap, HashMap},
    ops::Range,
};

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub(crate) struct Stroke {
    pub width: u32,
    pub pattern: Pattern,
    pub gray: Option<(u8, u8)>,
}
impl Stroke {
    pub(crate) fn read(border: Border, font: f32) -> Self {
        Self::read_width(border, border.width.box_pixels(0, font))
    }
    pub(crate) fn read_with_settings(border: Border, settings: &crate::Settings) -> Self {
        Self::read_width(border, border.width.box_pixels_with_settings(0, settings))
    }
    fn read_width(border: Border, width: f32) -> Self {
        if matches!(border.pattern, Pattern::None | Pattern::Hidden) {
            return Self::default();
        }
        Self {
            width: (width as u32).min(64),
            pattern: border.pattern,
            gray: border.gray,
        }
    }
    fn prefer(&mut self, other: Self) {
        if other.width > self.width {
            *self = other;
        }
    }
}
fn edges(style: &Style, font: f32, settings: Option<crate::Settings>) -> [Stroke; 4] {
    style
        .borders
        .as_ref()
        .map(|s| {
            s.map(|edge| {
                settings.map_or_else(
                    || Stroke::read(edge, font),
                    |settings| Stroke::read_with_settings(edge, &settings),
                )
            })
        })
        .unwrap_or_default()
}

type ShadedColumn = (TableKey, usize, usize, usize, usize, bool, u8);

fn native_column_backgrounds(
    source: &Source,
    styles: &[Style],
    root: usize,
    table: TableKey,
    columns: usize,
    rtl: bool,
) -> Vec<ShadedColumn> {
    let mut fills = Vec::new();
    let mut next = 0usize;
    let span = |element: usize| source.elements[element].table_track_span.max(1);
    let painted_background = |element: usize| {
        styles[element]
            .flow
            .painted
            .then_some(styles[element].background)
            .flatten()
            .map(|color| (element, color))
    };
    let mut append = |start: usize, column: Option<usize>, group: Option<usize>, count: usize| {
        let owner = column
            .and_then(painted_background)
            .or_else(|| group.and_then(painted_background));
        let after = start.saturating_add(count).min(columns);
        if let Some((element, color)) = owner {
            fills.extend(
                (start..after).map(|track| (table, root, element, track, columns, rtl, color)),
            );
        }
        after
    };
    let is_column = |index: usize| {
        source.elements[index].tag == "col"
            || styles[index].display == crate::book_style::flow::Display::TableColumn
    };
    let is_group = |index: usize| {
        source.elements[index].tag == "colgroup"
            || styles[index].display == crate::book_style::flow::Display::TableColumnGroup
    };

    for (index, element) in source.elements.iter().enumerate() {
        if element.parent != Some(root) {
            continue;
        }
        if is_column(index) {
            next = append(next, Some(index), None, span(index));
        } else if is_group(index) {
            let child_columns: Vec<_> = source
                .elements
                .iter()
                .enumerate()
                .filter_map(|(column, element)| {
                    (element.parent == Some(index) && is_column(column)).then_some(column)
                })
                .collect();
            if child_columns.is_empty() {
                next = append(next, None, Some(index), span(index));
            } else {
                for column in child_columns {
                    next = append(next, Some(column), Some(index), span(column));
                }
            }
        }
        if next >= columns {
            break;
        }
    }
    fills
}

struct Table {
    element: usize,
    active: bool,
    backgrounds: bool,
    rows: usize,
    collapsed: bool,
    border: [Stroke; 4],
    spacing: [u32; 2],
    padding: [u32; 2],
    painted: bool,
    caption_bottom: Option<bool>,
}

impl Table {
    fn grid_stroke(&self, bottom: bool) -> u32 {
        if self.caption_bottom == Some(bottom) {
            0
        } else {
            self.border[if bottom { 2 } else { 0 }].width
        }
    }
}
pub(crate) struct CellBorder {
    pub element: usize,
    pub edges: [Stroke; 4],
    pub offset: u32,
    pub spacing: [u32; 2],
}
pub(crate) struct Borders {
    pub cells: HashMap<Cell, CellBorder>,
    table: HashMap<TableKey, Table>,
    outer: HashMap<usize, ([Stroke; 4], u32, u32)>,
    shaded_columns: Vec<ShadedColumn>,
    shaded_cells: Vec<(usize, Cell, u8)>,
}
impl Borders {
    pub(crate) fn read(source: &Source, styles: &[Style], font: f32) -> Option<Self> {
        Self::read_with_flow(
            source,
            styles,
            font,
            &crate::table_layout::TableFlow::identity(source),
        )
    }
    pub(crate) fn read_with_flow(
        source: &Source,
        styles: &[Style],
        font: f32,
        flow: &crate::table_layout::TableFlow<'_>,
    ) -> Option<Self> {
        Self::read_impl(source, styles, font, flow, None)
    }
    pub(crate) fn read_with_settings(
        source: &Source,
        styles: &[Style],
        settings: crate::Settings,
        flow: &crate::table_layout::TableFlow<'_>,
    ) -> Option<Self> {
        Self::read_impl(source, styles, settings.font_size, flow, Some(settings))
    }
    fn read_impl(
        source: &Source,
        styles: &[Style],
        font: f32,
        flow: &crate::table_layout::TableFlow<'_>,
        settings: Option<crate::Settings>,
    ) -> Option<Self> {
        let css_pixels = |index: usize, length: CssLength, width: u32| {
            let font = settings.map_or(font, |cfg| cfg.styled_font(styles[index].size_scale));
            settings.map_or_else(
                || length.pixels(width, font),
                |cfg| length.pixels_with_settings(width, &cfg),
            )
        };
        let has_padding = |index: usize| {
            styles[index]
                .vertical_padding
                .iter()
                .any(|side| css_pixels(index, *side, 100) > 0.)
        };
        let shaded_cell = |idx: usize| {
            (matches!(source.elements[idx].tag.as_str(), "td" | "th")
                || styles[idx].display == crate::book_style::flow::Display::TableCell)
                && styles[idx].background.is_some()
                && has_padding(idx)
        };
        let separate_geometry = |index: usize| {
            !styles[index].border_collapse
                && (source.elements[index].tag == "table" || flow.css_root(index))
                && (has_padding(index)
                    || (styles[index].has_table_spacing
                        || styles[index].border_spacing != [CssLength::Pixels(1.); 2])
                        && styles[index]
                            .border_spacing
                            .iter()
                            .any(|side| css_pixels(index, *side, 100) > 0.))
        };
        let has_background = |index: usize| {
            !styles[index].flow.suppressed
                && styles[index].background.is_some()
                && (matches!(
                    source.elements[index].tag.as_str(),
                    "table" | "thead" | "tbody" | "tfoot" | "tr" | "th" | "td" | "col" | "colgroup"
                ) || matches!(
                    styles[index].display,
                    crate::book_style::flow::Display::Table
                        | crate::book_style::flow::Display::TableRowGroup
                        | crate::book_style::flow::Display::TableHeaderGroup
                        | crate::book_style::flow::Display::TableFooterGroup
                        | crate::book_style::flow::Display::TableRow
                        | crate::book_style::flow::Display::TableCell
                        | crate::book_style::flow::Display::TableColumnGroup
                        | crate::book_style::flow::Display::TableColumn
                ))
        };
        if flow.cells().is_empty()
            || !styles.iter().enumerate().any(|(index, s)| {
                s.borders.is_some() || separate_geometry(index) || has_background(index)
            })
        {
            return None;
        }
        let mut table = HashMap::new();
        let mut hierarchy = HashMap::new();
        let mut rows = HashMap::new();
        let mut native_shaded_columns = HashMap::<TableKey, Vec<ShadedColumn>>::new();
        for &(element, cell) in flow.cells() {
            let mut current = Some(element);
            let (mut row, mut group) = (None, None);
            let css_root = match cell.table {
                TableKey::Css(root) => Some(root),
                TableKey::Native(_) => None,
            };
            let mut table_element = None;
            while let Some(i) = current {
                if let Some(root) = css_root {
                    use crate::book_style::flow::Display;
                    if styles[i].display == Display::TableRow {
                        row = Some(i);
                    }
                    if matches!(
                        styles[i].display,
                        Display::TableRowGroup
                            | Display::TableHeaderGroup
                            | Display::TableFooterGroup
                    ) {
                        group = Some(i);
                    }
                    if i == root {
                        table_element = Some(root);
                        break;
                    }
                } else {
                    match source.elements[i].tag.as_str() {
                        "tr" => row = Some(i),
                        "tbody" | "thead" | "tfoot" => group = Some(i),
                        "table" => {
                            table_element = Some(i);
                            break;
                        }
                        _ => (),
                    }
                }
                current = source.elements[i].parent;
            }
            let Some(i) = table_element else { continue };
            let t = table.entry(cell.table).or_insert_with(|| Table {
                element: i,
                active: separate_geometry(i),
                backgrounds: false,
                padding: [0, 0],
                rows: 0,
                collapsed: styles[i].border_collapse,
                border: edges(&styles[i], font, settings),
                spacing: styles[i].border_spacing.map(|s| {
                    (s.box_pixels(
                        0,
                        settings.filter(|s| s.logical_font_size.is_some()).map_or(
                            font * styles[i].size_scale,
                            |cfg| {
                                if matches!(s, crate::book_style::CssLength::ComputedEm { .. }) {
                                    font
                                } else {
                                    cfg.styled_font(styles[i].size_scale)
                                }
                            },
                        ),
                    ) as u32)
                        .min(64)
                }),
                painted: styles[i].flow.painted,
                caption_bottom: None,
            });
            t.rows = t.rows.max(cell.after_row);
            t.active |= shaded_cell(element);
            let cell_owner = (!cell.anonymous || cell.styled_anonymous).then_some(element);
            let owners = [Some(i), cell_owner, row, group];
            t.active |= owners
                .into_iter()
                .flatten()
                .any(|elem| styles[elem].borders.is_some());
            t.backgrounds |= owners.into_iter().flatten().any(has_background);
            if let TableKey::Css(root) = cell.table {
                t.backgrounds |= flow.css_column_styles(root).is_some_and(|columns| {
                    columns.iter().any(|column| {
                        column
                            .element
                            .into_iter()
                            .chain(column.group_elements.iter().copied())
                            .any(|element| {
                                styles[element].flow.painted && styles[element].background.is_some()
                            })
                    })
                });
            } else {
                let columns = native_shaded_columns.entry(cell.table).or_insert_with(|| {
                    native_column_backgrounds(
                        source,
                        styles,
                        i,
                        cell.table,
                        usize::from(cell.columns),
                        cell.rtl,
                    )
                });
                t.backgrounds |= !columns.is_empty();
            }
            // CSS table fix-up can create anonymous rows for cells that are
            // direct children of a table or row group. Keep the visual row
            // index even when there is no source element to donate row edges.
            rows.insert((cell.table, cell.row), (row, group));
            hierarchy.insert(cell, (row, group));
        }
        table.retain(|_, t| t.active || t.backgrounds);
        if table.is_empty() {
            return None;
        }
        let mut shaded_columns: Vec<_> = native_shaded_columns.into_values().flatten().collect();
        for &key in table.keys() {
            let TableKey::Css(root) = key else {
                continue;
            };
            let Some(hints) = flow.css_column_styles(root) else {
                continue;
            };
            let Some((_, first_cell)) = flow.cells().iter().find(|(_, cell)| cell.table == key)
            else {
                continue;
            };
            let columns = usize::from(first_cell.columns);
            let rtl = first_cell.rtl;
            for (track, hint) in hints.iter().enumerate().take(columns) {
                let owner = hint
                    .element
                    .filter(|&element| {
                        styles[element].flow.painted && styles[element].background.is_some()
                    })
                    .or_else(|| {
                        hint.group_elements.iter().copied().find(|&element| {
                            styles[element].flow.painted && styles[element].background.is_some()
                        })
                    });
                if let Some(element) = owner
                    && let Some(color) = styles[element].background
                {
                    shaded_columns.push((key, root, element, track, columns, rtl, color));
                }
            }
        }
        // A retained empty row can still be covered by an earlier rowspan.
        // Preserve its own border/group metadata even when no cell starts there.
        let native_tables: HashMap<_, _> = table
            .iter()
            .filter_map(|(id, t)| matches!(id, TableKey::Native(_)).then_some((t.element, *id)))
            .collect();
        let css_tables: HashMap<_, _> = table
            .iter()
            .filter_map(|(id, t)| match id {
                TableKey::Css(root) => Some((*root, *id)),
                TableKey::Native(_) => None,
            })
            .collect();
        let mut table_owners = Vec::with_capacity(source.elements.len());
        let mut group_owners = Vec::with_capacity(source.elements.len());
        let mut original_rows = HashMap::<TableKey, usize>::new();
        for (index, element) in source.elements.iter().enumerate() {
            let owner = if let Some(css_table) = css_tables.get(&index) {
                Some(*css_table)
            } else if element.tag == "table" {
                native_tables.get(&index).copied()
            } else {
                element.parent.and_then(|parent| table_owners[parent])
            };
            let css_group = matches!(
                styles[index].display,
                crate::book_style::flow::Display::TableRowGroup
                    | crate::book_style::flow::Display::TableHeaderGroup
                    | crate::book_style::flow::Display::TableFooterGroup
            );
            let group = if element.tag == "table" || css_tables.contains_key(&index) {
                None
            } else if matches!(element.tag.as_str(), "thead" | "tbody" | "tfoot") || css_group {
                Some(index)
            } else {
                element.parent.and_then(|parent| group_owners[parent])
            };
            table_owners.push(owner);
            group_owners.push(group);
            if element.tag == "tr"
                && !element.selector_only
                && let Some(owner) = owner
                && matches!(owner, TableKey::Native(_))
            {
                let original = original_rows.entry(owner).or_default();
                if let Some(row) = flow.row_index(index, *original) {
                    rows.insert((owner, row), (Some(index), group));
                }
                *original += 1;
            }
        }
        let mut cells = HashMap::new();
        let mut outer = HashMap::new();
        let mut shaded_cells = Vec::new();
        for &(element, cell) in flow.cells() {
            let Some(t) = table.get(&cell.table) else {
                continue;
            };
            let (row, group) = hierarchy
                .get(&cell)
                .copied()
                .or_else(|| rows.get(&(cell.table, cell.row)).copied())
                .unwrap_or((None, None));
            let cell_owner = (!cell.anonymous || cell.styled_anonymous).then_some(element);
            if styles[element].flow.painted
                && let Some(gray) = [cell_owner, row, group]
                    .into_iter()
                    .flatten()
                    .find_map(|i| has_background(i).then_some(styles[i].background).flatten())
            {
                shaded_cells.push((element, cell, gray));
            }
            if !t.active {
                continue;
            }
            let mut border = if cell.anonymous && !cell.styled_anonymous {
                [Stroke::default(); 4]
            } else {
                edges(&styles[element], font, settings)
            };
            let leading = if cell.rtl {
                cell.columns - cell.column - cell.span
            } else {
                cell.column
            };
            let first = leading == 0;
            let last = leading + cell.span == cell.columns;
            if t.collapsed {
                let (r, g) = hierarchy[&cell];
                let end = rows
                    .get(&(cell.table, cell.after_row - 1))
                    .copied()
                    .unwrap_or((r, g));
                let start_group = cell.row == 0
                    || rows.get(&(cell.table, cell.row - 1)).and_then(|(_, g)| *g) != g;
                let end_group = cell.after_row == t.rows
                    || rows
                        .get(&(cell.table, cell.after_row))
                        .and_then(|(_, g)| *g)
                        != end.1;
                let row_edges = [r, r, end.0, r];
                let group_edges = [g, g, end.1, g];
                for side in 0..4 {
                    if [true, last, true, first][side]
                        && let Some(e) = row_edges[side]
                    {
                        border[side].prefer(edges(&styles[e], font, settings)[side]);
                    }
                    if [start_group, last, end_group, first][side]
                        && let Some(e) = group_edges[side]
                    {
                        border[side].prefer(edges(&styles[e], font, settings)[side]);
                    }
                    if [cell.row == 0, last, cell.after_row == t.rows, first][side] {
                        border[side].prefer(t.border[side]);
                    }
                }
                // CREngine owns an interior boundary on the cell below/right.
                // It drops an interior right/bottom declaration on the other cell.
                if !last {
                    border[1] = Stroke::default();
                }
                if cell.after_row < t.rows {
                    border[2] = Stroke::default();
                }
            } else {
                outer.insert(
                    t.element,
                    (t.border, t.spacing[0], u32::from(cell.columns) + 1),
                );
            }
            // Collapsed donors contribute geometry first. The final cell owns
            // painting, matching CRE's post-conflict cell-style draw gate.
            if !styles[element].flow.painted {
                for edge in &mut border {
                    edge.gray = None;
                }
            }
            cells.insert(
                cell,
                CellBorder {
                    element,
                    edges: border,
                    offset: u32::from(leading) + 1,
                    spacing: if t.collapsed { [0, 0] } else { t.spacing },
                },
            );
        }
        Some(Self {
            cells,
            table,
            outer,
            shaded_columns,
            shaded_cells,
        })
    }
    pub(crate) fn has_geometry(&self) -> bool {
        !self.cells.is_empty()
    }
    pub(crate) fn tracks(&self, cell: Cell) -> bool {
        self.table.contains_key(&cell.table)
    }
    pub(crate) fn place_caption(&mut self, table: TableKey, bottom: bool) {
        if let Some(table) = self.table.get_mut(&table) {
            table.caption_bottom = Some(bottom);
        }
    }
    pub(crate) fn caption_stroke(&self, table: TableKey, bottom: bool) -> u32 {
        self.table
            .get(&table)
            .filter(|t| t.active && !t.collapsed)
            .map_or(0, |t| t.border[if bottom { 2 } else { 0 }].width)
    }
    pub(crate) fn resolve_padding(
        &mut self,
        boxes: &[crate::publisher_padding::BoxArea],
        styles: &[Style],
        cfg: crate::Settings,
    ) {
        for table in self.table.values_mut().filter(|t| !t.collapsed) {
            let width = boxes[table.element].outer_width;
            table.padding = styles[table.element].vertical_padding.map(|edge| {
                (edge.box_pixels_with_settings(width, &cfg) as u32).min(cfg.text_height() / 2)
            });
        }
    }
    pub(crate) fn outer_edges(&self, elem: usize) -> Option<[Stroke; 4]> {
        self.outer.get(&elem).map(|s| s.0)
    }
    pub(crate) fn spacing_for_table(&self, element: usize) -> (u32, u32) {
        self.outer
            .get(&element)
            .map(|a| (a.1, a.2))
            .unwrap_or_default()
    }
    pub(crate) fn horizontal(&self, cell: Cell, width: u32) -> (u32, u32) {
        let c = &self.cells[&cell];
        let spaces = u32::from(cell.columns) + 1;
        let spacing = c.spacing[0].min(width.saturating_sub(u32::from(cell.columns)) / spaces);
        (spacing * c.offset, width - spacing * spaces)
    }
    pub(crate) fn vertical(&self, cell: Cell) -> (u32, u32) {
        let c = &self.cells[&cell];
        let t = &self.table[&cell.table];
        (
            c.edges[0].width
                + c.spacing[1]
                + if !t.collapsed && cell.row == 0 {
                    t.grid_stroke(false) + t.padding[0]
                } else {
                    0
                },
            c.edges[2].width
                + if !t.collapsed && cell.after_row == t.rows {
                    c.spacing[1] + t.grid_stroke(true) + t.padding[1]
                } else {
                    0
                },
        )
    }

    pub(crate) fn vertical_track_insets(
        &self,
        table: TableKey,
    ) -> crate::table_layout::vertical::Insets {
        let Some(t) = self.table.get(&table).filter(|t| t.active && !t.collapsed) else {
            return crate::table_layout::vertical::Insets::default();
        };
        crate::table_layout::vertical::Insets {
            head: t.spacing[1] + t.grid_stroke(false) + t.padding[0],
            spacing: t.spacing[1],
            tail: t.spacing[1] + t.grid_stroke(true) + t.padding[1],
        }
    }
}

#[derive(Default)]
pub(crate) struct Positions {
    rows: HashMap<TableKey, BTreeMap<usize, f32>>,
    bottom: HashMap<TableKey, f32>,
    captions: HashMap<TableKey, Range<f32>>,
}
impl Positions {
    pub(crate) fn record_caption(&mut self, table: TableKey, span: Range<f32>) {
        self.captions.insert(table, span);
    }

    pub(crate) fn outer_extent(&self, table: TableKey) -> Option<Range<f32>> {
        let top = *self.rows.get(&table)?.first_key_value()?.1;
        let bottom = self.bottom[&table];
        Some(self.captions.get(&table).map_or(top..bottom, |caption| {
            top.min(caption.start)..bottom.max(caption.end)
        }))
    }

    pub(crate) fn record_tracks(
        &mut self,
        table: TableKey,
        start: f32,
        rows: &[Range<f32>],
        bottom: f32,
    ) {
        self.rows.insert(
            table,
            rows.iter()
                .enumerate()
                .map(|(index, row)| (index, start + row.start))
                .collect(),
        );
        self.bottom.insert(table, bottom);
    }

    pub fn record(&mut self, cell: Cell, start: f32, end: f32) {
        self.rows
            .entry(cell.table)
            .or_default()
            .entry(cell.row)
            .and_modify(|y| *y = y.min(start))
            .or_insert(start);
        self.bottom
            .entry(cell.table)
            .and_modify(|y| *y = y.max(end))
            .or_insert(end);
    }
    fn extent(
        &self,
        table: TableKey,
        first: usize,
        after: usize,
        spec: &Table,
    ) -> Option<Range<f32>> {
        let rows = self.rows.get(&table)?;
        let top = *rows.get(&first)?;
        let bottom = rows
            .range(after..)
            .next()
            .map_or(self.bottom[&table], |(_, v)| *v);
        if spec.active && !spec.collapsed {
            let before = spec.spacing[1]
                + if first == 0 {
                    spec.grid_stroke(false) + spec.padding[0]
                } else {
                    0
                };
            let after = if after == spec.rows {
                spec.spacing[1] + spec.grid_stroke(true) + spec.padding[1]
            } else {
                0
            };
            Some(top + before as f32..bottom - after as f32)
        } else {
            Some(top..bottom)
        }
    }

    fn row_extent(&self, table: TableKey) -> Option<Range<f32>> {
        let rows = self.rows.get(&table)?;
        Some(*rows.first_key_value()?.1..self.bottom[&table])
    }

    pub(crate) fn backgrounds(
        &self,
        borders: &Borders,
        source: &Source,
        table_flow: &crate::table_layout::TableFlow<'_>,
        boxes: Option<&[BoxArea]>,
        styles: &[Style],
        width: u32,
        font: f32,
        out: &mut Vec<Fill>,
    ) {
        let padding = (font * 0.22).round() as u32;
        let mut table_fills = Vec::new();
        for (&id, spec) in &borders.table {
            let style = &styles[spec.element];
            let Some(color) = style.background.filter(|_| style.flow.painted) else {
                continue;
            };
            let Some(extent) = self.outer_extent(id) else {
                continue;
            };
            let outer = boxes.map_or_else(
                || {
                    let (x, table_width) = table_flow.table_bounds(source, id, width, padding);
                    x..x + table_width
                },
                |b| {
                    let root = b[spec.element];
                    root.outer_x..root.outer_x + root.outer_width
                },
            );
            table_fills.push(Fill::rectangle(
                spec.element,
                outer,
                extent.start,
                extent.end,
                color,
            ));
        }
        // Native and computed CSS table columns paint beneath row groups,
        // rows, and cells. Keep their fills between the table background and
        // cell-owned fills so transparent cells reveal the appropriate color.
        for &(table, root, element, track, columns, rtl, color) in &borders.shaded_columns {
            let Some(y) = self.row_extent(table) else {
                continue;
            };
            if columns == 0 || track >= columns {
                continue;
            }
            let (left, table_width, inline_tracks) = boxes.map_or_else(
                || {
                    let (left, table_width) =
                        table_flow.table_bounds(source, table, width, padding);
                    (left, table_width, None)
                },
                |areas| {
                    let area = areas[root];
                    (area.x, area.width, area.inline_tracks)
                },
            );
            let physical_track = if rtl { columns - track - 1 } else { track };
            let (track_left, track_width) = inline_tracks
                .filter(|tracks| tracks.columns == columns)
                .map(|tracks| {
                    let before = tracks.widths[..physical_track].iter().sum::<u32>();
                    (left + before, tracks.widths[physical_track])
                })
                .unwrap_or_else(|| {
                    let edge =
                        |index: usize| table_width.saturating_mul(index as u32) / columns as u32;
                    let start = edge(physical_track);
                    (left + start, edge(physical_track + 1) - start)
                });
            if track_width > 0 && y.start < y.end {
                table_fills.push(Fill::rectangle(
                    element,
                    track_left..track_left + track_width,
                    y.start,
                    y.end,
                    color,
                ));
            }
        }
        // Rows and groups paint through their cells, leaving separate-border
        // spacing clear. A row-spanning cell keeps its originating fill.
        for &(element, cell, color) in &borders.shaded_cells {
            let Some(y) = self.extent(
                cell.table,
                cell.row,
                cell.after_row,
                &borders.table[&cell.table],
            ) else {
                continue;
            };
            match boxes {
                Some(b) => table_fills.push(Fill::cell(element, b[element], y.start, y.end, color)),
                None => {
                    let (x, w) = table_flow.cell_bounds(source, cell, width, padding);
                    table_fills.push(Fill::rectangle(element, x..x + w, y.start, y.end, color));
                }
            }
        }
        // Source order nests the paint contexts correctly: a parent cell fill
        // precedes a nested table root and its cells, so the child table can
        // cover its host while a nested cell can still cover its table.
        table_fills.sort_by_key(|fill| fill.element);
        out.extend(table_fills);
    }

    pub fn finish(self, borders: &Borders, boxes: &[BoxArea]) -> Vec<Frame> {
        self.finish_except(borders, boxes, |_| false)
    }

    /// As [`Self::finish`], leaving out the frames of tables whose element
    /// another path draws (a text-only `display: table` box sized to its text).
    pub fn finish_except(
        self,
        borders: &Borders,
        boxes: &[BoxArea],
        drawn_elsewhere: impl Fn(usize) -> bool,
    ) -> Vec<Frame> {
        let mut frames = Vec::new();
        for (cell, spec) in &borders.cells {
            if drawn_elsewhere(borders.table[&cell.table].element) {
                continue;
            }
            let Some(y) = self.extent(
                cell.table,
                cell.row,
                cell.after_row,
                &borders.table[&cell.table],
            ) else {
                continue;
            };
            let bounds = boxes[spec.element];
            Frame::push(
                &mut frames,
                bounds.outer_x,
                bounds.outer_width,
                y.start,
                y.end,
                spec.edges,
            );
        }
        for (id, t) in &borders.table {
            if t.active
                && !t.collapsed
                && !drawn_elsewhere(t.element)
                && let Some(extent) = self.outer_extent(*id)
            {
                let b = boxes[t.element];
                Frame::push(
                    &mut frames,
                    b.outer_x,
                    b.outer_width,
                    extent.start,
                    extent.end,
                    if t.painted {
                        t.border
                    } else {
                        t.border.map(|edge| Stroke { gray: None, ..edge })
                    },
                );
            }
        }
        frames.sort_by(|a, b| a.top.total_cmp(&b.top).then(a.x.cmp(&b.x)));
        frames
    }
}
pub(crate) struct Frame {
    x: u32,
    width: u32,
    top: f32,
    bottom: f32,
    edges: [Stroke; 4],
}
impl Frame {
    pub(crate) fn push(
        out: &mut Vec<Self>,
        x: u32,
        width: u32,
        top: f32,
        bottom: f32,
        edges: [Stroke; 4],
    ) {
        if bottom > top && edges.iter().any(|s| s.width > 0 && s.gray.is_some()) {
            out.push(Self {
                x,
                width,
                top,
                bottom,
                edges,
            });
        }
    }
    pub(crate) fn bottom(&self) -> f32 {
        self.bottom
    }
    pub(crate) fn paint(
        &self,
        page: &mut [u8],
        stride: usize,
        columns: &Range<usize>,
        range: &Range<f32>,
    ) {
        if self.top >= range.end || self.bottom <= range.start {
            return;
        }
        let rows = (page.len() / stride) as i64;
        let top = self.top.round() as i64;
        let bottom = self.bottom.round() as i64;
        let offset = range.start.round() as i64;
        let l = self.x as i64;
        let r = l + i64::from(self.width);
        for (side, rule) in self.edges.iter().enumerate() {
            let Some((base_gray, alpha)) = rule.gray else {
                continue;
            };
            let gray = rule.pattern.gray_for_side(base_gray, side);
            let w = i64::from(rule.width);
            if w == 0 {
                continue;
            }
            let (x0, x1, y0, y1) = match side {
                0 => (l, r, top, (top + w).min(bottom)),
                1 => ((r - w).max(l), r, top, bottom),
                2 => (l, r, (bottom - w).max(top), bottom),
                _ => (l, (l + w).min(r), top, bottom),
            };
            let (x0, x1) = (
                x0.clamp(0, columns.len() as i64),
                x1.clamp(0, columns.len() as i64),
            );
            for y in y0.max(offset)..y1.min(offset + rows) {
                let row = (y - offset) as usize * stride + columns.start;
                if matches!(
                    rule.pattern,
                    Pattern::Solid | Pattern::Inset | Pattern::Outset
                ) && alpha == 255
                {
                    page[row + x0 as usize..row + x1 as usize].fill(gray);
                    continue;
                }
                for x in x0..x1 {
                    let (across, along) = if side == 0 || side == 2 {
                        (y - y0, x - x0)
                    } else {
                        (x - x0, y - y0)
                    };
                    let paint = match rule.pattern {
                        Pattern::Double if w >= 3 => {
                            across < (w + 1) / 3 || across >= w - (w + 1) / 3
                        }
                        Pattern::Dotted => along % (2 * w) < w,
                        Pattern::Dashed => along % (6 * w) < 3 * w,
                        Pattern::Solid | Pattern::Double | Pattern::Inset | Pattern::Outset => true,
                        Pattern::None | Pattern::Hidden => false,
                    };
                    if paint {
                        let pixel = &mut page[row + x as usize];
                        *pixel = ((u32::from(gray) * u32::from(alpha)
                            + u32::from(*pixel) * u32::from(255 - alpha)
                            + 127)
                            / 255) as u8;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod flow_tests {
    use super::*;

    #[test]
    fn css_column_and_group_backgrounds_paint_under_transparent_cells_in_track_order() {
        for (direction, expected) in [("ltr", [170, 204]), ("rtl", [204, 170])] {
            let source = Source::parse(&format!(
                "<html><body dir='{direction}'><div id='grid' style='display:table'>\
                 <div style='display:table-column-group;background:#ccc'>\
                 <div style='display:table-column;background:#aaa'></div>\
                 <div style='display:table-column'></div></div>\
                 <div style='display:table-row-group'><div style='display:table-row'>\
                 <div style='display:table-cell'>East</div><div style='display:table-cell'>West</div>\
                 </div></div></div></body></html>"
            ))
            .unwrap();
            let mut book =
                crate::Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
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
            let flow = crate::table_layout::TableFlow::identity(&source)
                .with_repaired_css(&source, &styles);
            let root = source
                .elements
                .iter()
                .position(|element| element.id.as_deref() == Some("grid"))
                .unwrap();
            assert_eq!(flow.css_column_styles(root).unwrap().len(), 2);
            let borders = Borders::read_with_flow(&source, &styles, 40., &flow).unwrap();
            assert_eq!(borders.shaded_columns.len(), 2);
            let settings = crate::Settings {
                width: 600,
                height: 240,
                margin: 0,
                font_size: 40.,
                ..crate::Settings::default()
            };
            let boxes = crate::publisher_padding::layout_with_flow(
                &source,
                &styles,
                600,
                40.,
                Some(&borders),
                &flow,
                settings,
                None,
                |_| (40, 80),
            )
            .unwrap();
            let mut positions = Positions::default();
            for &(_, cell) in flow.cells() {
                positions.record(cell, 0., 100.);
            }
            let mut fills = Vec::new();
            positions.backgrounds(
                &borders,
                &source,
                &flow,
                Some(&boxes),
                &styles,
                600,
                40.,
                &mut fills,
            );
            let mut pixels = vec![255; 600 * 100];
            for fill in fills {
                fill.paint(&mut pixels, 600, 0, &(0.0..100.0));
            }
            let area = boxes[root];
            let widths = area.inline_tracks.map_or_else(
                || {
                    let mut widths = [0; crate::table_layout::MAX_COLUMNS];
                    widths[0] = area.width / 2;
                    widths[1] = area.width - widths[0];
                    widths
                },
                |tracks| tracks.widths,
            );
            let first = area.x + widths[0] / 2;
            let second = area.x + widths[0] + widths[1] / 2;
            assert_eq!(pixels[10 * 600 + first as usize], expected[0]);
            assert_eq!(pixels[10 * 600 + second as usize], expected[1]);
        }
    }

    #[test]
    fn native_html_col_and_colgroup_backgrounds_use_the_table_tracks() {
        for (direction, expected) in [("ltr", [170, 204]), ("rtl", [204, 170])] {
            let source = Source::parse(&format!(
                "<html><body dir='{direction}'><table id='grid'>\
                 <colgroup style='background:#ccc'><col style='background:#aaa'/><col/></colgroup>\
                 <tbody><tr><td>East</td><td>West</td></tr></tbody></table></body></html>"
            ))
            .unwrap();
            let mut book =
                crate::Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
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
            let flow = crate::table_layout::TableFlow::identity(&source);
            let root = source
                .elements
                .iter()
                .position(|element| element.id.as_deref() == Some("grid"))
                .unwrap();
            let borders = Borders::read_with_flow(&source, &styles, 40., &flow).unwrap();
            assert_eq!(borders.shaded_columns.len(), 2);
            let settings = crate::Settings {
                width: 600,
                height: 240,
                margin: 0,
                font_size: 40.,
                ..crate::Settings::default()
            };
            let boxes = crate::publisher_padding::layout_with_flow(
                &source,
                &styles,
                600,
                40.,
                Some(&borders),
                &flow,
                settings,
                None,
                |_| (40, 80),
            )
            .unwrap();
            let mut positions = Positions::default();
            for &(_, cell) in flow.cells() {
                positions.record(cell, 0., 100.);
            }
            let mut fills = Vec::new();
            positions.backgrounds(
                &borders,
                &source,
                &flow,
                Some(&boxes),
                &styles,
                600,
                40.,
                &mut fills,
            );
            let mut pixels = vec![255; 600 * 100];
            for fill in fills {
                fill.paint(&mut pixels, 600, 0, &(0.0..100.0));
            }
            let area = boxes[root];
            let (first_width, second_width) = area
                .inline_tracks
                .filter(|tracks| tracks.columns == 2)
                .map_or((area.width / 2, area.width - area.width / 2), |tracks| {
                    (tracks.widths[0], tracks.widths[1])
                });
            let first = area.x + first_width / 2;
            let second = area.x + first_width + second_width / 2;
            assert_eq!(pixels[10 * 600 + first as usize], expected[0]);
            assert_eq!(pixels[10 * 600 + second as usize], expected[1]);
        }
    }

    #[test]
    fn nested_table_and_cell_backgrounds_use_parent_cell_geometry_in_fallback() {
        let source = Source::parse(
            "<html><body><table id='outer'><tr><td id='host' style='background:#aaa'>\
             <div><table id='inner' style='background:#ccc'><tr>\
             <td id='inner-left' style='background:#eee'>Left</td><td>Right</td>\
             </tr></table></div></td><td>Outer right</td></tr></table></body></html>",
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
        let flow = crate::table_layout::TableFlow::identity(&source);
        let borders = Borders::read_with_flow(&source, &styles, 40., &flow).unwrap();
        let element = |id| {
            source
                .elements
                .iter()
                .position(|element| element.id.as_deref() == Some(id))
                .unwrap()
        };
        let inner = element("inner");
        let host = element("host");
        let inner_left = element("inner-left");
        let cell = flow.cell(inner_left).unwrap();
        let padding = (40.0_f32 * 0.22).round() as u32;
        let mut positions = Positions::default();
        for &(_, cell) in flow.cells() {
            positions.record(cell, 0., 100.);
        }
        let mut fills = Vec::new();
        positions.backgrounds(
            &borders, &source, &flow, None, &styles, 1000, 40., &mut fills,
        );
        let table_fill = fills.iter().find(|fill| fill.element == inner).unwrap();
        let host_fill = fills.iter().find(|fill| fill.element == host).unwrap();
        let cell_fill = fills
            .iter()
            .find(|fill| fill.element == inner_left)
            .unwrap();
        let (table_x, table_width) = flow.table_bounds(&source, cell.table, 1000, padding);
        let (cell_x, cell_width) = flow.cell_bounds(&source, cell, 1000, padding);
        assert_eq!(
            (table_fill.left, table_fill.right),
            (table_x as i32, (table_x + table_width) as i32)
        );
        assert_eq!(
            (cell_fill.left, cell_fill.right),
            (cell_x as i32, (cell_x + cell_width) as i32)
        );
        let host_order = fills.iter().position(|fill| fill.element == host).unwrap();
        let table_order = fills.iter().position(|fill| fill.element == inner).unwrap();
        let cell_order = fills
            .iter()
            .position(|fill| fill.element == inner_left)
            .unwrap();
        assert!(host_order < table_order);
        assert!(table_order < cell_order);
    }

    #[test]
    fn computed_css_column_roles_inside_native_tables_paint_group_fallbacks() {
        let source = Source::parse(
            "<html><body><table><span style='display:table-column-group;background:#ccc'>\
             <span style='display:table-column;background:#aaa'></span>\
             <span style='display:table-column'></span></span>\
             <tr><td>East</td><td>West</td></tr></table></body></html>",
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
        let flow = crate::table_layout::TableFlow::identity(&source);
        let borders = Borders::read_with_flow(&source, &styles, 40., &flow).unwrap();
        let mut tracks: Vec<_> = borders
            .shaded_columns
            .iter()
            .map(|fill| (fill.3, fill.6))
            .collect();
        tracks.sort_unstable();
        assert_eq!(tracks, vec![(0, 170), (1, 204)]);
    }

    #[test]
    fn childless_native_colgroup_span_repeats_its_background_per_track() {
        let source = Source::parse(
            "<html><body><table><colgroup span='2' style='background:#bbb'></colgroup>\
             <tbody><tr><td>East</td><td>West</td></tr></tbody></table></body></html>",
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
        let flow = crate::table_layout::TableFlow::identity(&source);
        let borders = Borders::read_with_flow(&source, &styles, 40., &flow).unwrap();
        let tracks: Vec<_> = borders
            .shaded_columns
            .iter()
            .map(|fill| (fill.3, fill.6))
            .collect();
        assert_eq!(tracks, vec![(0, 187), (1, 187)]);
    }

    #[test]
    fn a_retained_empty_row_still_donates_the_ending_edge_to_a_visible_rowspan() {
        let source=Source::parse("<html><body><table style='border-collapse:collapse;border:1px solid #000'><tr><td id='span' rowspan='2' style='border-bottom:2px solid #000'>Spanning</td><td>B</td></tr><tr style='visibility:hidden;border-bottom:9px solid #000'><td style='display:none'>Removed</td></tr></table></body></html>").unwrap();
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
        let flow = crate::table_layout::TableFlow::new(&source, &styles).unwrap();
        let owner = source
            .elements
            .iter()
            .position(|e| e.id.as_deref() == Some("span"))
            .unwrap();
        let cell = flow.cell(owner).unwrap();
        assert_eq!((cell.row, cell.after_row), (0, 2));
        let borders = Borders::read_with_flow(&source, &styles, 40., &flow).unwrap();
        assert_eq!(borders.cells[&cell].edges[2].width, 9);
        assert!(borders.cells[&cell].edges[2].gray.is_some());
    }

    #[test]
    fn hidden_cells_keep_collapsed_geometry_but_visible_cells_paint_donated_edges() {
        let source=Source::parse("<html><body><table style='visibility:hidden;border-collapse:collapse;border:12px solid #000'><tr><td id='hidden' style='padding-top:5px;background:#888'>Hidden</td><td id='visible' style='visibility:visible'>Visible</td></tr></table></body></html>").unwrap();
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
        let flow = crate::table_layout::TableFlow::new(&source, &styles).unwrap();
        let hidden = source
            .elements
            .iter()
            .position(|e| e.id.as_deref() == Some("hidden"))
            .unwrap();
        let visible = source
            .elements
            .iter()
            .position(|e| e.id.as_deref() == Some("visible"))
            .unwrap();
        let hidden_cell = flow.cell(hidden).unwrap();
        let visible_cell = flow.cell(visible).unwrap();
        let borders = Borders::read_with_flow(&source, &styles, 40., &flow).unwrap();
        assert!(
            borders.cells[&hidden_cell]
                .edges
                .iter()
                .all(|edge| edge.gray.is_none())
        );
        assert_eq!(borders.cells[&hidden_cell].edges[0].width, 12);
        assert_eq!(borders.cells[&visible_cell].edges[0].width, 12);
        assert!(borders.cells[&visible_cell].edges[0].gray.is_some());
        let mut shown = styles.clone();
        for style in &mut shown {
            style.flow.painted = true;
        }
        let control = Borders::read_with_flow(&source, &shown, 40., &flow).unwrap();
        for &(_, cell) in flow.cells() {
            assert_eq!(
                borders.cells[&cell].edges.map(|e| e.width),
                control.cells[&cell].edges.map(|e| e.width)
            );
            assert_eq!(borders.vertical(cell), control.vertical(cell));
            assert_eq!(borders.horizontal(cell, 600), control.horizontal(cell, 600));
        }
        let boxes = crate::publisher_padding::layout_with_flow(
            &source,
            &styles,
            600,
            40.,
            Some(&borders),
            &flow,
            crate::Settings::default(),
            None,
            |_| (40, 80),
        )
        .unwrap();
        let mut positions = Positions::default();
        for &(_, cell) in flow.cells() {
            positions.record(cell, 0., 100.);
        }
        let mut backgrounds = Vec::new();
        positions.backgrounds(
            &borders,
            &source,
            &flow,
            Some(&boxes),
            &styles,
            600,
            40.,
            &mut backgrounds,
        );
        let frames = positions.finish(&borders, &boxes);
        assert!(backgrounds.is_empty());
        assert_eq!(frames.len(), 1);
        let mut pixels = vec![255; 600 * 100];
        frames[0].paint(&mut pixels, 600, &(0..600), &(0.0..100.0));
        let edge = boxes[visible].outer_x as usize;
        assert!(pixels[..edge].iter().all(|&value| value == 255));
        assert_eq!(pixels[edge], 0);
    }

    #[test]
    fn reading_style_table_stripes_and_borders_preserve_anchors_and_cascade() {
        use crate::{Anchor, Book, Engine, Probe, Settings, user_styles};

        const ROWS: [(&str, u8); 13] = [
            ("Head row", 221),
            ("Body first", 238),
            ("Own background", 170),
            ("Body third", 238),
            ("Body fourth", 204),
            ("New group", 238),
            ("Foot row", 238),
            ("Direct first", 238),
            ("Direct second", 204),
            ("Publisher left", 238),
            ("Publisher right", 238),
            ("Single column", 238),
            ("Second solo", 204),
        ];
        let settings = Settings {
            width: 640,
            height: 880,
            margin: 40,
            font_size: 22.,
            ..Settings::default()
        };
        let open = |data: &user_styles::Data| {
            Probe::from_book_with_rules(
                Book::open(&crate::test_fixture("table-style-presets.xhtml")).unwrap(),
                Engine::Parley,
                &[
                    crate::test_fixture("fonts/NotoSans-Regular.ttf"),
                    crate::test_fixture("fonts/NotoSans-Bold.ttf"),
                ],
                settings,
                0,
                None,
                &crate::user_hyphenation::Rules::default(),
                &data.snapshot(1).unwrap(),
            )
            .unwrap()
        };
        let area = |probe: &Probe, word: &str| {
            let mut matches = probe.matches(word);
            assert_eq!(matches.len(), 1, "{word}");
            let start = matches.pop().unwrap();
            let end = Anchor {
                raw_caret: None,
                offset: start.offset + word.len(),
                ..start.clone()
            };
            let text = probe.select_range(&start, &end).unwrap();
            assert_eq!(text.text, word);
            assert_eq!(probe.page_for(&start), Some(0));
            let rectangles = probe.selection_rects(0, &text);
            assert_eq!(rectangles.len(), 1, "{word}");
            rectangles[0]
        };
        let sample =
            |frame: &[u8], x: i32, y: i32| frame[y as usize * settings.width as usize + x as usize];
        let mut data = user_styles::Data::default();
        let original = open(&data);
        let mut frames = Vec::new();
        for (name, stripe, force) in [
            ("original", false, false),
            ("striped", true, false),
            ("combined", true, true),
            ("borders", false, true),
        ] {
            data.choose(1, "table_row_odd_even", Some(stripe)).unwrap();
            data.choose(1, "table_force_border", Some(force)).unwrap();
            let mut probe = open(&data);
            let frame = probe.capture(0).unwrap();
            assert!(probe.matches("Hidden row").is_empty());
            assert_eq!(probe.coverage(), original.coverage());
            for (word, expected) in ROWS {
                assert_eq!(probe.matches(word), original.matches(word));
                let rect = area(&probe, word);
                let y = rect.y + rect.height / 2;
                let x = rect.x + rect.width + 8;
                if stripe {
                    assert_eq!(sample(&frame, x, y), expected, "{name} {word}");
                }
                if !force {
                    let original = area(&original, word);
                    assert_eq!((rect.x, rect.y), (original.x, original.y), "{name} {word}");
                }
                if matches!(word, "Publisher left" | "Single column") {
                    let edge = if word == "Publisher left" {
                        102
                    } else if force {
                        0
                    } else {
                        255
                    };
                    assert_eq!(sample(&frame, 40, y), edge, "{name} {word}");
                }
            }
            let right = area(&probe, "Publisher right");
            assert_eq!(
                sample(&frame, right.x - 11, right.y + right.height / 2),
                255
            );
            #[cfg(feature = "kindle")]
            if let Some(dir) = std::env::var_os("READER_TABLE_STYLE_CAPTURES") {
                let dir = std::path::PathBuf::from(dir);
                std::fs::create_dir_all(&dir).unwrap();
                primitive_app::write_png(
                    &dir.join(format!("reader-table-style-{name}.png")),
                    settings.width,
                    settings.height,
                    &frame,
                )
                .unwrap();
            }
            frames.push(frame);
        }
        assert!(frames.windows(2).all(|pair| pair[0] != pair[1]));

        let legacy: user_styles::Data =
            serde_json::from_str(r#"{"version":1,"global":["table-visible-borders"],"books":{}}"#)
                .unwrap();
        let mut probe = open(&legacy);
        let row = area(&probe, "Publisher left");
        assert_eq!(
            sample(&probe.capture(0).unwrap(), 40, row.y + row.height / 2),
            0
        );
    }
}
