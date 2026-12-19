//! Collect a bounded table's natural geometry and place its finished tracks.

use std::collections::{HashMap, HashSet};

use crate::{
    Line,
    book_style::Style,
    table_borders::{Borders, Positions},
    table_layout::{
        Cell, TableFlow, TableKey,
        vertical::{self, CellAlignment, Measure},
    },
};

use super::{MarkerPaint, ParleyChapter};

#[cfg(test)]
mod tests;

#[derive(Default)]
struct Grid {
    rows: usize,
    alignments: HashMap<Cell, CellAlignment>,
}

#[derive(Clone, Copy)]
struct Cursor {
    lines: usize,
    paragraphs: usize,
    pictures: usize,
    markers: usize,
    fills: usize,
    breaks: usize,
    height_spaces: usize,
    tails: usize,
}

impl Cursor {
    fn at(chapter: &ParleyChapter, lines: usize, fills: usize) -> Self {
        Self {
            lines,
            paragraphs: chapter.paragraphs.len(),
            pictures: chapter.illustrations.len(),
            markers: chapter.markers.len(),
            fills,
            breaks: chapter.physical_break_runs.len(),
            height_spaces: chapter.publisher_height_spaces.len(),
            tails: chapter.fitted_height_tails.len(),
        }
    }
}

struct Run {
    cell: Cell,
    top: f32,
    content_top: f32,
    end: f32,
    gap: f32,
    before: Cursor,
    after: Cursor,
}

struct Pending {
    key: TableKey,
    /// For a nested table, the top of its host row.
    host_top: f32,
    /// For a nested table, its host cells' bottom padding and border.
    host_trail: f32,
    runs: Vec<Run>,
    unsupported: bool,
    trailing_wrapper: bool,
}

pub(super) struct Pass {
    grids: HashMap<TableKey, Grid>,
    parents: HashMap<TableKey, TableKey>,
    /// The cell each nested table sits in.
    hosts: HashMap<TableKey, Cell>,
    pending: Vec<Pending>,
}

impl Pass {
    pub(super) fn new(
        flow: &TableFlow<'_>,
        source: &crate::source::Source,
        styles: &[Style],
        enabled: bool,
    ) -> Self {
        let mut grids = HashMap::<_, Grid>::new();
        let mut parents = HashMap::new();
        let mut hosts = HashMap::new();
        if enabled {
            for &(element, cell) in flow.cells() {
                if let Some((_, parent)) = flow.parent_cell_for_table(source, cell.table) {
                    parents.insert(cell.table, parent.table);
                    hosts.insert(cell.table, parent);
                }
                let style = &styles[element];
                let native_override =
                    matches!(cell.table, TableKey::Native(_)) && style.table_valign_explicit;
                let repaired_cell = matches!(cell.table, TableKey::Css(_))
                    && style.display == crate::book_style::flow::Display::TableCell;
                if native_override || repaired_cell {
                    grids.entry(cell.table).or_default();
                }
            }
            for &(element, cell) in flow.cells() {
                if let Some(grid) = grids.get_mut(&cell.table) {
                    let style = &styles[element];
                    let alignment = match cell.table {
                        TableKey::Css(_) if cell.anonymous => CellAlignment::Baseline,
                        TableKey::Css(_) => CellAlignment::from_css(style.image_align),
                        TableKey::Native(_) if style.table_valign_explicit => {
                            CellAlignment::from_css(style.image_align)
                        }
                        TableKey::Native(_) => CellAlignment::Top,
                    };
                    grid.alignments.insert(cell, alignment);
                    grid.rows = grid.rows.max(cell.after_row);
                }
            }
            grids.retain(|_, grid| grid.alignments.len() <= 4096 && grid.rows <= 8192);
        }
        Self {
            grids,
            parents,
            hosts,
            pending: Vec::new(),
        }
    }

    fn is_nested_in(&self, table: TableKey, ancestor: TableKey) -> bool {
        let mut current = table;
        while let Some(&parent) = self.parents.get(&current) {
            if parent == ancestor {
                return true;
            }
            current = parent;
        }
        false
    }

    pub(super) fn is_idle(&self) -> bool {
        self.pending.is_empty()
    }

    pub(super) fn ends_before(&self, next: Option<Cell>) -> bool {
        self.pending.last().is_some_and(|pending| {
            !next.is_some_and(|cell| {
                pending.key == cell.table || self.is_nested_in(cell.table, pending.key)
            })
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn begin(
        &mut self,
        cell: Cell,
        chapter: &ParleyChapter,
        lines: usize,
        fills: usize,
        top: f32,
        content_top: f32,
        wrapper_before: bool,
        host_top: Option<f32>,
    ) {
        if !self.grids.contains_key(&cell.table) {
            return;
        }
        let push = self
            .pending
            .last()
            .is_none_or(|pending| pending.key != cell.table);
        if push {
            if self
                .pending
                .last()
                .is_some_and(|pending| !self.is_nested_in(cell.table, pending.key))
            {
                return;
            }
            self.pending.push(Pending {
                key: cell.table,
                host_top: host_top.unwrap_or(top),
                host_trail: 0.0,
                runs: Vec::new(),
                unsupported: cell.row != 0,
                trailing_wrapper: false,
            });
        }
        let Some(pending) = self.pending.last_mut() else {
            return;
        };
        if pending.trailing_wrapper || wrapper_before && !pending.runs.is_empty() {
            pending.unsupported = true;
        }
        if pending.runs.last().is_some_and(|r| r.cell == cell) {
            return;
        }
        let indices = Cursor::at(chapter, lines, fills);
        pending.runs.push(Run {
            cell,
            top,
            content_top,
            end: top,
            gap: 0.0,
            before: indices,
            after: indices,
        });
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn end_block(
        &mut self,
        chapter: &ParleyChapter,
        lines: usize,
        fills: usize,
        end: f32,
        gap: f32,
        wrapper_after: bool,
        host_trail: f32,
    ) {
        if let Some(pending) = self.pending.last_mut()
            && let Some(run) = pending.runs.last_mut()
        {
            run.after = Cursor::at(chapter, lines, fills);
            run.end = end;
            run.gap = gap;
            pending.trailing_wrapper = wrapper_after;
            pending.host_trail = host_trail;
        }
    }

    pub(super) fn finish(
        &mut self,
        provisional_bottom: f32,
        chapter: &mut ParleyChapter,
        lines: &mut [Line],
        fills: &mut [(f32, f32)],
        borders: Option<&Borders>,
        positions: &mut Positions,
    ) -> f32 {
        let Some(table) = self.pending.pop() else {
            return provisional_bottom;
        };
        let key = table.key;
        let host_top = table.host_top;
        let host_trail = table.host_trail;
        let span = table
            .runs
            .first()
            .zip(table.runs.last())
            .map(|(first, last)| (first.before, last.after, last.gap));
        let raw = table
            .runs
            .iter()
            .map(|run| run.end - run.gap)
            .fold(f32::MIN, f32::max);
        let (bottom, own_bottom) = if table.unsupported {
            (provisional_bottom, raw)
        } else {
            self.place(table, provisional_bottom, chapter, lines, fills, borders, positions)
                .unwrap_or((provisional_bottom, raw))
        };
        // The host cell ends at the grid's painted bottom, then its own
        // trailing padding and border, then the last block's gap.
        let own_bottom = own_bottom + host_trail + span.map_or(0.0, |(_, _, gap)| gap);
        // A nested table becomes one run of its host cell, so the host row
        // is sized and moved with the nested grid inside it.
        if let Some((before, after, gap)) = span
            && let Some(&host) = self.hosts.get(&key)
            && let Some(parent) = self.pending.last_mut()
            && parent.key == host.table
        {
            match parent.runs.last_mut() {
                Some(run) if run.cell == host => {
                    run.after = after;
                    run.end = run.end.max(own_bottom);
                    run.gap = gap;
                }
                _ => parent.runs.push(Run {
                    cell: host,
                    top: host_top,
                    content_top: host_top,
                    end: own_bottom,
                    gap,
                    before,
                    after,
                }),
            }
        }
        bottom
    }

    /// Solve and place one table's tracks. Returns the flow bottom and the
    /// table's painted bottom, or `None` when the table cannot be solved.
    #[allow(clippy::too_many_arguments)]
    fn place(
        &self,
        table: Pending,
        provisional_bottom: f32,
        chapter: &mut ParleyChapter,
        lines: &mut [Line],
        fills: &mut [(f32, f32)],
        borders: Option<&Borders>,
        positions: &mut Positions,
    ) -> Option<(f32, f32)> {
        let grid = &self.grids[&table.key];
        let insets = borders.map_or_else(Default::default, |b| b.vertical_track_insets(table.key));
        let mut raw_bottom = 0.0_f32;
        let mut raw_paint_bottom = 0.0_f32;
        let mut measures = Vec::with_capacity(table.runs.len());
        let mut seen = HashSet::new();
        for run in &table.runs {
            let &alignment = grid.alignments.get(&run.cell)?;
            if !seen.insert(run.cell) {
                return None;
            }
            let origin = run.top + insets.before(run.cell.row);
            let tail = if run.cell.after_row == grid.rows {
                insets.tail as f32
            } else {
                0.0
            };
            let height = (run.end - origin - tail - run.gap).max(0.0);
            let baseline = chapter.paragraphs[run.before.paragraphs..run.after.paragraphs]
                .iter()
                .find_map(|p| p.layout.first_baseline().map(|baseline| p.y + baseline))
                .unwrap_or_else(|| {
                    chapter.illustrations[run.before.pictures..run.after.pictures]
                        .iter()
                        .map(|image| image.y + image.display.1 as f32)
                        .fold(run.content_top, f32::max)
                });
            measures.push(Measure {
                cell: run.cell,
                alignment,
                height,
                baseline: (baseline - origin).clamp(0.0, height),
            });
            raw_bottom = raw_bottom.max(run.end);
            raw_paint_bottom = raw_paint_bottom.max(run.end - run.gap);
        }
        let tracks = vertical::solve(&measures, grid.rows, insets)?;
        let start = table.runs[0].top;
        let content_bottom = start + tracks.height;
        let flow_gap = raw_bottom - raw_paint_bottom;
        let bottom = content_bottom + flow_gap;
        let paint_bottom = bottom - flow_gap;
        if borders.is_some_and(|b| b.tracks(table.runs[0].cell)) {
            positions.record_tracks(table.key, start, &tracks.rows, paint_bottom);
        }
        for (run, pad) in table.runs.into_iter().zip(tracks.padding) {
            let delta = start + tracks.rows[run.cell.row].start + pad - run.top;
            if delta != 0.0 {
                run.shift(chapter, lines, fills, delta);
            }
        }
        Some((bottom + (provisional_bottom - raw_bottom).max(0.0), paint_bottom))
    }
}

impl Run {
    fn shift(
        &self,
        chapter: &mut ParleyChapter,
        lines: &mut [Line],
        fills: &mut [(f32, f32)],
        delta: f32,
    ) {
        let start = self.before;
        let end = self.after;
        for line in &mut lines[start.lines..end.lines] {
            line.top += delta;
            line.bottom += delta;
        }
        for p in &mut chapter.paragraphs[start.paragraphs..end.paragraphs] {
            p.y += delta;
            p.text_bottom += delta;
            p.bottom += delta;
        }
        for image in &mut chapter.illustrations[start.pictures..end.pictures] {
            image.y += delta;
            if let Some((_, top)) = &mut image.render_line {
                *top += delta;
            }
        }
        for marker in &mut chapter.markers[start.markers..end.markers] {
            marker.top += delta;
            marker.bottom += delta;
            if let MarkerPaint::Text { y, .. } = &mut marker.paint {
                *y += delta;
            }
        }
        for (top, bottom) in &mut fills[start.fills..end.fills] {
            *top += delta;
            *bottom += delta;
        }
        for positioned in &mut chapter.physical_break_runs[start.breaks..end.breaks] {
            for cut in &mut positioned.cuts {
                *cut += delta;
            }
        }
        for space in &mut chapter.publisher_height_spaces[start.height_spaces..end.height_spaces] {
            space.start += delta;
            space.end += delta;
        }
        for tail in &mut chapter.fitted_height_tails[start.tails..end.tails] {
            tail.closing.start += delta;
            tail.closing.end += delta;
        }
    }
}
