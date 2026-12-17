//! A native table grid over retained CSS boxes; canonical cells never change.
use super::{
    Cell, MAX_COLUMNS,
    css::{self, CssTables},
};
use crate::{
    book_style::Style,
    source::{Block, Source},
};
use std::{
    borrow::Cow,
    collections::{BTreeMap, HashMap, HashSet},
    fmt,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TableFlowError {
    HintReprojection,
}
impl fmt::Display for TableFlowError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("CSS-hidden cells change publisher column hints; a readable source-order table fallback is required")
    }
}
impl std::error::Error for TableFlowError {}

pub(crate) struct TableFlow<'a> {
    cells: Cow<'a, [(usize, Cell)]>,
    // Only a transformed grid needs this sparse lookup. In particular, normal
    // chapters allocate neither a dense element index nor a copied cell array.
    remapped: Option<HashMap<Cell, Option<Cell>>>,
    rows: Option<HashMap<usize, Option<usize>>>,
    css: Option<CssTables>,
}

impl<'a> TableFlow<'a> {
    pub(crate) fn identity(source: &'a Source) -> Self {
        Self {
            cells: Cow::Borrowed(&source.table_cells),
            remapped: None,
            rows: None,
            css: None,
        }
    }
    pub(crate) fn is_identity(&self) -> bool {
        self.remapped.is_none() && self.css.is_none()
    }
    /// An explicit degraded table view. The caller reports the narrowly typed
    /// hint limitation; CSS text masks and canonical positions stay unchanged.
    pub(crate) fn source_order(source: &'a Source) -> Self {
        Self {
            cells: Cow::Owned(Vec::new()),
            remapped: Some(
                source
                    .table_cells
                    .iter()
                    .map(|(_, cell)| (*cell, None))
                    .collect(),
            ),
            rows: Some(HashMap::new()),
            css: None,
        }
    }
    pub(crate) fn with_repaired_css(mut self, source: &Source, styles: &[Style]) -> Self {
        if let Some(repair) = CssTables::plan(source, styles) {
            let cells = self.cells.to_mut();
            cells.extend(repair.cells());
            cells.sort_unstable_by_key(|entry| entry.0);
            self.css = Some(repair);
        }
        self
    }
    pub(crate) fn has_repaired_css(&self) -> bool {
        self.css.is_some()
    }
    pub(crate) fn css_grid(&self, key: usize) -> Option<css::Grid> {
        self.css.as_ref()?.grid(key)
    }
    pub(crate) fn css_row_sources(&self, key: usize) -> Option<&[super::TableRowSource]> {
        self.css.as_ref()?.row_sources(key)
    }
    pub(crate) fn css_column_styles(&self, key: usize) -> Option<&[css::ColumnHint]> {
        self.css.as_ref()?.column_styles(key)
    }
    pub(crate) fn css_root(&self, element: usize) -> bool {
        self.css
            .as_ref()
            .is_some_and(|css| css.explicit_root(element))
    }
    pub(crate) fn css_owner(&self, element: usize) -> Option<usize> {
        self.css.as_ref()?.owner(element)
    }
    pub(crate) fn css_text_cell(
        &self,
        block: usize,
        owner: usize,
        bytes: &std::ops::Range<usize>,
    ) -> Option<Cell> {
        self.css.as_ref()?.text_cell(block, owner, bytes)
    }
    pub(crate) fn is_css_text_owner(&self, element: usize) -> bool {
        self.css
            .as_ref()
            .is_some_and(|css| css.is_text_owner(element))
    }
    pub(crate) fn cells(&self) -> &[(usize, Cell)] {
        &self.cells
    }
    pub(crate) fn cell(&self, element: usize) -> Option<Cell> {
        let element = match &self.css {
            Some(css) if css.is_text_owner(element) => return None,
            Some(css) => css.owner(element).unwrap_or(element),
            None => element,
        };
        self.cells
            .binary_search_by_key(&element, |entry| entry.0)
            .ok()
            .map(|i| self.cells[i].1)
    }
    pub(crate) fn block_cell(&self, block: &Block) -> Option<Cell> {
        if let Some(owner) = self.css_owner(block.element) {
            return self.cell(owner);
        }
        let old = block.table_cell?;
        self.remapped
            .as_ref()
            .map_or(Some(old), |map| map.get(&old).copied().flatten())
    }
    pub(crate) fn parent_cell_for_table(
        &self,
        source: &Source,
        table: super::TableKey,
    ) -> Option<(usize, Cell)> {
        let root = match table {
            super::TableKey::Native(root) | super::TableKey::Css(root) => root,
        };
        let mut parent = source.elements.get(root)?.parent?;
        while let Some(element) = source.elements.get(parent) {
            if let Some(owner) = self.css_owner(parent)
                && let Some(cell) = self.cell(owner)
                && cell.table != table
            {
                return Some((owner, cell));
            }
            if let Some(cell) = self.cell(parent)
                && cell.table != table
            {
                return Some((parent, cell));
            }
            parent = element.parent?;
        }
        None
    }

    fn containing_cells(&self, source: &Source, mut table: super::TableKey) -> Vec<(usize, Cell)> {
        let mut hosts = Vec::new();
        while let Some(host) = self.parent_cell_for_table(source, table) {
            hosts.push(host);
            table = host.1.table;
        }
        hosts
    }
    /// The cell with its host cells, outermost first, for vertical row flow.
    pub(crate) fn cell_path(&self, source: &Source, cell: Cell) -> Vec<Cell> {
        let mut path: Vec<Cell> = self
            .containing_cells(source, cell.table)
            .into_iter()
            .rev()
            .map(|(_, host)| host)
            .collect();
        path.push(cell);
        path
    }
    /// Resolve a cell's horizontal bounds within its containing cell when the
    /// table is nested. The parent cell can be separated from the nested table
    /// by arbitrary block wrappers, so walk the source ancestry from the table
    /// root instead of relying on direct DOM parentage.
    pub(crate) fn cell_bounds(
        &self,
        source: &Source,
        cell: Cell,
        width: u32,
        padding: u32,
    ) -> (u32, u32) {
        let mut x = 0_u32;
        let mut available = width;
        for (_, host) in self.containing_cells(source, cell.table).into_iter().rev() {
            let (local_x, local_width) = host.bounds(available, padding);
            x = x.saturating_add(local_x);
            available = local_width;
        }
        let (local_x, cell_width) = cell.bounds(available, padding);
        (x.saturating_add(local_x), cell_width)
    }
    /// Resolve the horizontal box occupied by a nested table in fallback
    /// reflow. A nested table fills its containing cell's content box unless
    /// publisher box geometry supplies a more precise rectangle.
    pub(crate) fn table_bounds(
        &self,
        source: &Source,
        table: super::TableKey,
        width: u32,
        padding: u32,
    ) -> (u32, u32) {
        let mut x = 0_u32;
        let mut available = width;
        for (_, host) in self.containing_cells(source, table).into_iter().rev() {
            let (local_x, local_width) = host.bounds(available, padding);
            x = x.saturating_add(local_x);
            available = local_width;
        }
        (x, available)
    }
    /// A retained empty row can be spanned by an earlier cell and still own
    /// collapsed-edge metadata, even though no cell starts on this row.
    pub(crate) fn row_index(&self, element: usize, original_row: usize) -> Option<usize> {
        self.rows.as_ref().map_or(Some(original_row), |rows| {
            rows.get(&element).copied().flatten()
        })
    }

    pub(crate) fn new(source: &'a Source, styles: &[Style]) -> crate::Result<Self> {
        if styles.len() != source.elements.len() {
            return Err("The table styles do not match the chapter".into());
        }
        if source.table_cells.is_empty() {
            return Ok(Self::identity(source));
        }
        // Project direction onto the visual grid only. The source cells and
        // their offsets remain canonical for saved locations and annotations.
        let mut table_owner: Vec<Option<usize>> = Vec::with_capacity(source.elements.len());
        for (i, element) in source.elements.iter().enumerate() {
            let owner = if element.tag == "table" {
                Some(i)
            } else {
                element
                    .parent
                    .and_then(|parent| table_owner.get(parent).copied().flatten())
            };
            table_owner.push(owner);
        }
        let mut directions: HashMap<_, Option<usize>> = HashMap::new();
        for &(element, cell) in &source.table_cells {
            let owner = table_owner.get(element).copied().flatten();
            directions
                .entry(cell.table)
                .and_modify(|existing| {
                    if *existing != owner {
                        *existing = None;
                    }
                })
                .or_insert(owner);
        }
        let use_css_columns = styles.first().is_some_and(|style| style.ignore_table_hints);
        let effective = |cell: Cell| {
            let mut cell = if use_css_columns {
                cell.css_columns()
            } else {
                cell
            };
            match directions
                .get(&cell.table)
                .copied()
                .flatten()
                .map(|owner| styles[owner].direction)
            {
                Some(parley::BaseDirection::Ltr) => cell.rtl = false,
                Some(parley::BaseDirection::Rtl) => cell.rtl = true,
                _ => {} // Auto and unverified ownership retain the original grid.
            }
            cell
        };
        if !styles.iter().zip(&source.elements).any(|(style, element)| {
            style.flow.suppressed
                && (matches!(
                    element.tag.as_str(),
                    "table" | "thead" | "tbody" | "tfoot" | "tr" | "td" | "th" | "col" | "colgroup"
                ) || matches!(
                    style.display,
                    crate::book_style::flow::Display::TableColumn
                        | crate::book_style::flow::Display::TableColumnGroup
                ))
        }) {
            if source
                .table_cells
                .iter()
                .all(|&(_, cell)| cell == effective(cell))
            {
                return Ok(Self::identity(source));
            }
            let mut flow = Self::identity(source);
            flow.remapped = Some(
                source
                    .table_cells
                    .iter()
                    .map(|&(_, cell)| (cell, Some(effective(cell))))
                    .collect(),
            );
            flow.cells = Cow::Owned(
                source
                    .table_cells
                    .iter()
                    .map(|&(element, cell)| (element, effective(cell)))
                    .collect(),
            );
            return Ok(flow);
        }
        let mut groups: HashMap<_, Vec<_>> = HashMap::new();
        for &(element, cell) in &source.table_cells {
            groups.entry(cell.table).or_default().push((element, cell));
        }
        let mut table_rows = HashMap::<usize, Vec<usize>>::new();
        let mut hidden_columns = HashSet::new();
        for (i, element) in source.elements.iter().enumerate() {
            let table = table_owner[i];
            if let Some(table) = table {
                if element.tag == "tr" && !element.selector_only {
                    table_rows.entry(table).or_default().push(i);
                }
                if styles[i].flow.suppressed
                    && (matches!(element.tag.as_str(), "col" | "colgroup")
                        || matches!(
                            styles[i].display,
                            crate::book_style::flow::Display::TableColumn
                                | crate::book_style::flow::Display::TableColumnGroup
                        ))
                {
                    hidden_columns.insert(table);
                }
            }
        }
        let mut out = Vec::with_capacity(source.table_cells.len());
        let mut remapped = HashMap::with_capacity(source.table_cells.len());
        let mut row_indices = HashMap::new();
        for entries in groups.into_values() {
            let table =
                table_owner[entries[0].0].ok_or("The table cell has no native table owner")?;
            let rows = table_rows.remove(&table).unwrap_or_default();
            let mut row_map = Vec::with_capacity(rows.len());
            let mut row_count = 0;
            for &row in &rows {
                let mapped = (!styles[row].flow.suppressed && !styles[table].flow.suppressed)
                    .then_some(row_count);
                row_map.push(mapped);
                row_indices.insert(row, mapped);
                if mapped.is_some() {
                    row_count += 1;
                }
            }
            if styles[table].flow.suppressed
                || entries.iter().all(|&(i, _)| styles[i].flow.suppressed)
            {
                for (_, cell) in entries {
                    remapped.insert(cell, None);
                }
                continue;
            }
            let removed = styles[table].flow.suppressed
                || rows.iter().any(|&i| styles[i].flow.suppressed)
                || entries.iter().any(|&(i, _)| styles[i].flow.suppressed);
            let columns_hidden = hidden_columns.contains(&table);
            if !removed && !columns_hidden {
                for (element, cell) in entries {
                    let resolved = effective(cell);
                    out.push((element, resolved));
                    remapped.insert(cell, Some(resolved));
                }
                continue;
            }
            if columns_hidden
                && entries
                    .iter()
                    .any(|&(_, cell)| effective(cell).fractions.is_some())
            {
                return Err(TableFlowError::HintReprojection.into());
            }
            let mut grouped = BTreeMap::<usize, Vec<_>>::new();
            for (element, cell) in entries {
                remapped.insert(cell, None);
                if !styles[element].flow.suppressed && !styles[table].flow.suppressed {
                    let row = row_map.get(cell.row).copied().flatten();
                    if let Some(row) = row {
                        grouped.entry(row).or_default().push((element, cell));
                    }
                }
            }
            let mut occupied = [0usize; MAX_COLUMNS];
            let mut projected = Vec::new();
            let mut columns = 0;
            for (row, entries) in grouped {
                let mut column = 0;
                for (element, old) in entries {
                    let span = usize::from(old.span);
                    while column + span <= MAX_COLUMNS
                        && occupied[column..column + span].iter().any(|&end| end > row)
                    {
                        column += 1;
                    }
                    if span == 0 || column + span > MAX_COLUMNS {
                        return Err(
                            "The CSS-projected table exceeds the 64-column grid limit".into()
                        );
                    }
                    // Pinned CRE reads rowspan after removing display:none rows;
                    // its duration counts remaining rows, not old DOM row indices.
                    // Preserve Reader's pre-existing bounded HTML duration here.
                    let after_row = row
                        + old
                            .after_row
                            .saturating_sub(old.row)
                            .max(1)
                            .min(row_count - row);
                    occupied[column..column + span].fill(after_row);
                    let cell = Cell {
                        row,
                        after_row,
                        column: column as u8,
                        fractions: None,
                        ..effective(old)
                    };
                    projected.push((element, old, cell));
                    column += span;
                    columns = columns.max(column);
                }
            }
            for (element, old, mut cell) in projected {
                cell.columns = columns as u8;
                if effective(old).fractions.is_some() {
                    if (old.column, old.span, old.columns) != (cell.column, cell.span, cell.columns)
                    {
                        return Err(TableFlowError::HintReprojection.into());
                    }
                    cell.fractions = effective(old).fractions;
                }
                remapped.insert(old, Some(cell));
                out.push((element, cell));
            }
        }
        out.sort_unstable_by_key(|entry| entry.0);
        Ok(Self {
            cells: Cow::Owned(out),
            remapped: Some(remapped),
            rows: Some(row_indices),
            css: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::book_style::BookStyle;
    fn styled(body: &str) -> (Source, Vec<Style>) {
        let source = Source::parse(&format!("<html><body>{body}</body></html>")).unwrap();
        let mut book = crate::Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
        let href = book.chapters[0].href.clone();
        let styles = BookStyle::load_for_flow(&mut book, &href, &source, true, &Default::default())
            .unwrap()
            .compute(&source.elements);
        (source, styles)
    }
    fn id(source: &Source, id: &str) -> usize {
        source
            .elements
            .iter()
            .position(|e| e.id.as_deref() == Some(id))
            .unwrap()
    }
    #[test]
    fn identity_is_borrowed_and_visibility_cannot_change_any_cell_geometry() {
        let (source, styles) = styled(
            "<table><tr><td style='visibility:hidden'>Hidden</td><td>Visible</td></tr></table>",
        );
        let plan = TableFlow::new(&source, &styles).unwrap();
        assert!(plan.is_identity());
        assert!(matches!(plan.cells, Cow::Borrowed(_)));
        assert_eq!(plan.cells(), source.table_cells.as_slice());
        for block in &source.blocks {
            assert_eq!(plan.block_cell(block), block.table_cell);
        }
    }
    #[test]
    fn removed_rows_and_cells_repack_and_keep_rowspan_duration_in_retained_rows() {
        let (source, styles) = styled(
            "<table><tr><td id='a' rowspan='2'>A</td><td style='display:none'>Gone</td><td id='b'>B</td></tr><tr style='display:none'><td>Gone row</td></tr><tr><td id='c' colspan='2'>C</td></tr><tr><td id='d'>D</td><td>E</td></tr></table>",
        );
        let canonical = source.table_cells.clone();
        let plan = TableFlow::new(&source, &styles).unwrap();
        let a = plan.cell(id(&source, "a")).unwrap();
        let b = plan.cell(id(&source, "b")).unwrap();
        let c = plan.cell(id(&source, "c")).unwrap();
        let d = plan.cell(id(&source, "d")).unwrap();
        assert_eq!((a.row, a.after_row, a.column, a.columns), (0, 2, 0, 3));
        assert_eq!((b.row, b.column), (0, 1));
        assert_eq!((c.row, c.column, c.span), (1, 1, 2));
        assert_eq!((d.row, d.column), (2, 0));
        assert_eq!(source.table_cells, canonical);
        for block in &source.blocks {
            assert_eq!(
                plan.block_cell(block).is_none(),
                styles[block.element].flow.suppressed
            );
        }
    }
    #[test]
    fn a_single_surviving_column_keeps_its_native_cell_and_fills_available_width() {
        let (source, styles) = styled(
            "<table dir='rtl'><tr><td style='display:none'>Gone</td><td id='kept'>Kept</td></tr></table>",
        );
        let plan = TableFlow::new(&source, &styles).unwrap();
        let cell = plan.cell(id(&source, "kept")).unwrap();
        assert_eq!(
            (cell.column, cell.span, cell.columns, cell.rtl),
            (0, 1, 1, true)
        );
        assert_eq!(cell.bounds(600, 0), (0, 600));
    }
    #[test]
    fn nested_native_tables_inherit_containing_cell_width_through_wrappers() {
        let (source, styles) = styled(
            "<table><tr><td id='host'><div><table><tr><td id='inner-left'>L</td><td id='inner-right'>R</td></tr></table></div></td><td>Outer right</td></tr></table>",
        );
        let plan = TableFlow::new(&source, &styles).unwrap();
        let host = plan.cell(id(&source, "host")).unwrap();
        let left = plan.cell(id(&source, "inner-left")).unwrap();
        let right = plan.cell(id(&source, "inner-right")).unwrap();
        assert_eq!(plan.cell_bounds(&source, host, 1000, 0), (0, 500));
        assert_eq!(plan.table_bounds(&source, left.table, 1000, 0), (0, 500));
        assert_eq!(plan.cell_bounds(&source, left, 1000, 0), (0, 250));
        assert_eq!(plan.cell_bounds(&source, right, 1000, 0), (250, 250));
    }
    #[test]
    fn nested_css_table_inherits_aliased_anonymous_host_cell_bounds() {
        let (source, styles) = styled(
            "<div id='outer' style='display:table'><div style='display:table-row'>\
               <div id='outer-left' style='display:table-cell'>Left</div>\
               <div id='host' style='display:block'>Host text</div>\
               <div id='alias' style='display:block'><div id='inner' style='display:table'><div style='display:table-row'>\
                 <div id='inner-left' style='display:table-cell'>Left</div>\
                 <div style='display:table-cell'>Right</div>\
               </div></div></div>\
               <div id='outer-right' style='display:table-cell'>Outside</div>\
             </div></div>",
        );
        let plan = TableFlow::identity(&source).with_repaired_css(&source, &styles);
        let host_element = id(&source, "host");
        let alias_element = id(&source, "alias");
        let inner = id(&source, "inner");
        let host = plan.cell(host_element).expect("anonymous host cell");
        assert_eq!(plan.cell(alias_element), Some(host));
        assert_eq!(plan.css_owner(alias_element), Some(host_element));
        assert_eq!(
            plan.parent_cell_for_table(&source, super::super::TableKey::Css(inner)),
            Some((host_element, host)),
            "nested-grid ownership should retain the aliased source cell"
        );

        let (host_x, host_width) = plan.cell_bounds(&source, host, 900, 0);
        assert!(
            host_x > 0,
            "the aliased host should occupy a nonzero column"
        );
        assert_eq!(
            plan.table_bounds(&source, super::super::TableKey::Css(inner), 900, 0),
            (host_x, host_width),
            "the child grid should inherit its aliased host cell's x offset and width"
        );
    }
    #[test]
    fn suppressed_computed_column_roles_enter_the_native_table_projection() {
        let (source, styles) = styled(
            "<table><span style='display:none'><span style='display:table-column'></span></span>\
             <tr><td id='left'>Left</td><td id='right'>Right</td></tr></table>",
        );
        let plan = TableFlow::new(&source, &styles).unwrap();
        assert!(!plan.is_identity());
        assert_eq!(plan.cell(id(&source, "left")).unwrap().column, 0);
        assert_eq!(plan.cell(id(&source, "right")).unwrap().column, 1);
    }
    #[test]
    fn removing_a_whole_table_is_empty_without_changing_canonical_cells() {
        let (source, styles) =
            styled("<table style='display:none'><tr><td>A</td><td>B</td></tr></table>");
        let plan = TableFlow::new(&source, &styles).unwrap();
        assert!(!source.table_cells.is_empty());
        assert!(plan.cells().is_empty());
        assert!(
            source
                .blocks
                .iter()
                .all(|block| plan.block_cell(block).is_none())
        );
    }
    #[test]
    fn ambiguous_changed_column_hints_are_explicit_errors_not_invented_widths() {
        let (source, styles) = styled(
            "<table><colgroup><col width='25%'/><col width='75%'/></colgroup><tr><td style='display:none'>Gone</td><td>Kept</td></tr></table>",
        );
        let canonical = source.table_cells.clone();
        let error = TableFlow::new(&source, &styles).err().unwrap();
        assert_eq!(
            error.downcast_ref::<TableFlowError>(),
            Some(&TableFlowError::HintReprojection)
        );
        let fallback = TableFlow::source_order(&source);
        assert!(fallback.cells().is_empty());
        assert!(
            source
                .blocks
                .iter()
                .all(|block| fallback.block_cell(block).is_none())
        );
        assert_eq!(source.table_cells, canonical);
        let (source, styles) = styled(
            "<table><col width='25%'/><col width='75%'/><tr style='display:none'><td>Gone</td><td>Gone</td></tr><tr><td>A</td><td>B</td></tr></table>",
        );
        let plan = TableFlow::new(&source, &styles).unwrap();
        assert!(
            plan.cells()
                .iter()
                .all(|(_, cell)| cell.row == 0 && cell.fractions.is_some())
        );
    }
    #[test]
    fn projected_overflow_and_style_mismatch_are_not_hint_fallback_errors() {
        let (source, styles) = styled(
            "<table><tr><td rowspan='2' colspan='32'>A</td><td colspan='32'>B</td></tr><tr style='display:none'><td colspan='32'>Removed row</td></tr><tr><td colspan='33'>Wide after row</td></tr></table>",
        );
        assert!(!source.table_cells.is_empty());
        let error = TableFlow::new(&source, &styles).err().unwrap();
        assert!(error.to_string().contains("64-column"));
        assert!(error.downcast_ref::<TableFlowError>().is_none());
        assert!(TableFlow::new(&source, &styles[..styles.len() - 1]).is_err());
    }
}
