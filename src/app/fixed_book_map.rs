//! Page slots for the fixed-layout book map. Browsing the map leaves document history alone.
use std::ops::Range;

use primitive_app::Change;
use primitive_ui::{CAPTION, Canvas, Input, Rect, TextStyle};

use super::navigation_layout::NavigationLayout;
use super::{LIST_X, Reader, Screen, bar_icons};

const COLUMNS: usize = 6;
const ROWS: usize = 8;
const CAPACITY: usize = ROWS * COLUMNS;
const MIN_CAPACITY: usize = 10;
const MAX_CAPACITY: usize = 72;
const TOP: i32 = 214;
const GAP: i32 = 10;
const HELP_PANEL: Rect = Rect::new(160, 420, 944, 900);
const HELP_DONE: Rect = Rect::new(868, 443, 197, 100);

fn help_button(layout: NavigationLayout) -> Rect {
    layout.chrome_horizontal(Rect::new(
        layout.width / 2 + 48,
        layout.height - 118,
        240,
        100,
    ))
}

fn return_to_book_button(layout: NavigationLayout) -> Rect {
    layout.chrome_horizontal(Rect::new(
        layout.width / 2 - 312,
        layout.height - 118,
        300,
        100,
    ))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct MapWindow {
    start: usize,
    // A span of zero denotes the whole document.
    span: usize,
    flat: bool,
    capacity: usize,
}

impl Default for MapWindow {
    fn default() -> Self {
        Self {
            start: 0,
            span: 0,
            flat: false,
            capacity: CAPACITY,
        }
    }
}

impl MapWindow {
    #[cfg(test)]
    pub(super) fn test_window(span: usize, flat: bool) -> Self {
        Self {
            span,
            flat,
            ..Self::default()
        }
    }

    #[cfg(test)]
    pub(super) fn is_flat_for_test(self) -> bool {
        self.flat
    }

    pub(super) fn capacity(self) -> usize {
        self.capacity
    }

    pub(super) fn with_capacity(mut self, capacity: usize, total: usize) -> Self {
        let capacity = capacity.clamp(MIN_CAPACITY, MAX_CAPACITY);
        if self.flat && self.span > 0 {
            self.span = capacity.min(total.saturating_sub(self.start));
        }
        self.capacity = capacity;
        self
    }

    pub(super) fn focused(page: usize, total: usize) -> Self {
        Self::focused_with_capacity(page, total, CAPACITY)
    }

    fn focused_with_capacity(page: usize, total: usize, capacity: usize) -> Self {
        let capacity = capacity.clamp(MIN_CAPACITY, MAX_CAPACITY);
        if total <= capacity {
            return Self {
                capacity,
                ..Self::default()
            };
        }
        let page = page.min(total - 1);
        Self {
            start: page / capacity * capacity,
            span: capacity.min(total.saturating_sub(page / capacity * capacity)),
            flat: false,
            capacity,
        }
    }

    pub(super) fn initial(page: usize, total: usize, flat: bool, focus_current: bool) -> Self {
        Self::initial_with_capacity(page, total, flat, focus_current, CAPACITY)
    }

    pub(super) fn initial_with_capacity(
        page: usize,
        total: usize,
        flat: bool,
        focus_current: bool,
        capacity: usize,
    ) -> Self {
        let capacity = capacity.clamp(MIN_CAPACITY, MAX_CAPACITY);
        if flat && total > capacity {
            let start = if focus_current {
                page.min(total - 1) / capacity * capacity
            } else {
                0
            };
            Self {
                start,
                span: capacity.min(total.saturating_sub(start)),
                flat: true,
                capacity,
            }
        } else if focus_current {
            let mut window = Self::focused_with_capacity(page, total, capacity);
            window.flat = flat;
            window
        } else {
            Self {
                flat,
                capacity,
                ..Self::default()
            }
        }
    }

    fn pages(self, total: usize) -> Range<usize> {
        let length = if self.span == 0 { total } else { self.span };
        self.start..self.start.saturating_add(length).min(total)
    }

    fn slot_span(self, total: usize) -> usize {
        if self.flat {
            return 1;
        }
        let span = if self.span == 0 { total } else { self.span };
        let needed = span.div_ceil(self.capacity).max(1);
        // Align nested groups so swipes cover adjoining pages even in the last partial group.
        let mut quantum = 1;
        while quantum <= needed / self.capacity {
            quantum *= self.capacity;
        }
        needed.next_multiple_of(quantum)
    }

    fn slots(self, total: usize) -> impl Iterator<Item = Range<usize>> {
        let pages = self.pages(total);
        let step = self.slot_span(total);
        let end = pages.end;
        pages
            .step_by(step)
            .map(move |start| start..start.saturating_add(step).min(end))
    }

    fn adjacent(self, forward: bool, total: usize) -> Option<Self> {
        if self.span == 0 {
            return None;
        }
        // Flat windows sit on a fixed grid of `capacity` pages; the last window is
        // shorter, so step by the capacity and recompute the span, not reuse it.
        let step = if self.flat { self.capacity } else { self.span };
        let start = if forward {
            self.start
                .checked_add(step)
                .filter(|start| *start < total)?
        } else {
            self.start.checked_sub(step)?
        };
        let span = if self.flat {
            self.capacity.min(total.saturating_sub(start))
        } else {
            self.span
        };
        Some(Self {
            start,
            span,
            ..self
        })
    }

    fn parent(self, total: usize) -> Self {
        if self.flat {
            return Self {
                start: 0,
                span: total.min(self.capacity),
                flat: true,
                capacity: self.capacity,
            };
        }
        let mut parent = Self {
            capacity: self.capacity,
            ..Self::default()
        };
        // Each parent's slot span shrinks (capacity is at least 2), so the
        // walk reaches a slot no larger than this group.
        if self.span > 0 {
            loop {
                let step = parent.slot_span(total);
                if step <= self.span {
                    break;
                }
                parent = Self {
                    start: (self.start / step) * step,
                    span: step,
                    flat: false,
                    capacity: self.capacity,
                };
            }
        }
        parent
    }

    fn zoom(self, slot: &Range<usize>, total: usize) -> Self {
        Self {
            start: slot.start,
            span: self.slot_span(total),
            flat: self.flat,
            capacity: self.capacity,
        }
    }
}

pub(super) fn projected_cell(layout: NavigationLayout, index: usize) -> Rect {
    projected_cell_with_capacity(layout, index, CAPACITY)
}

fn projected_cell_with_capacity(layout: NavigationLayout, index: usize, capacity: usize) -> Rect {
    let capacity = capacity.clamp(MIN_CAPACITY, MAX_CAPACITY);
    let (columns, rows) = if capacity == CAPACITY {
        if layout.width > layout.height {
            (ROWS, COLUMNS)
        } else {
            (COLUMNS, ROWS)
        }
    } else {
        let available_width = (layout.width - 2 * LIST_X).max(1) as f64;
        let available_height = (layout.height - 140 - TOP).max(1) as f64;
        let columns = ((capacity as f64 * available_width / available_height / 1.1)
            .sqrt()
            .round() as usize)
            .clamp(1, capacity);
        let rows = capacity.div_ceil(columns);
        (columns, rows)
    };
    let width = (layout.width - 2 * LIST_X - (columns as i32 - 1) * GAP) / columns as i32;
    let height = (layout.height - 140 - TOP - (rows as i32 - 1) * GAP) / rows as i32;
    layout.horizontal(Rect::new(
        LIST_X + (index % columns) as i32 * (width + GAP),
        TOP + (index / columns) as i32 * (height + GAP),
        width,
        height,
    ))
}

#[cfg(test)]
pub(super) fn cell(index: usize) -> Rect {
    projected_cell(NavigationLayout::PORTRAIT, index)
}

#[cfg(test)]
pub(super) fn cell_for_capacity(index: usize, capacity: usize) -> Rect {
    projected_cell_with_capacity(NavigationLayout::PORTRAIT, index, capacity)
}

fn range_label(range: &Range<usize>) -> String {
    if range.len() == 1 {
        (range.start + 1).to_string()
    } else {
        format!("{}–{}", range.start + 1, range.end)
    }
}

fn printed_page_range_label(
    pages: &Range<usize>,
    first: Option<String>,
    last: Option<String>,
) -> Option<String> {
    let first_physical = (pages.start + 1).to_string();
    let last_physical = pages.end.to_string();
    let first = first.unwrap_or_else(|| first_physical.clone());
    let last = last.unwrap_or_else(|| last_physical.clone());
    if first == first_physical && last == last_physical {
        return None;
    }
    Some(if pages.len() == 1 {
        first
    } else {
        format!("{first}–{last}")
    })
}

fn fixed_pinned_page(
    position: Option<&crate::library::ReadingPosition>,
    count: usize,
) -> Option<usize> {
    position.and_then(|position| {
        (position.chapter == 0 && position.anchor.is_none() && position.page < count)
            .then_some(position.page)
    })
}

fn adjusted_toc_depth(depth: u8, maximum: u8, flat: bool, overview: bool, delta: i8) -> (u8, bool) {
    let mut next = if flat {
        i16::from(depth) - i16::from(delta)
    } else {
        i16::from(depth) + i16::from(delta)
    };
    let mut next_flat = flat;
    if next < 0 && !overview {
        next = -next;
        next_flat = !next_flat;
    }
    (next.clamp(0, i16::from(maximum)) as u8, next_flat)
}

fn adjusted_page_slot_capacity(current: usize, dx: f32, width: i32, mirrored: bool) -> usize {
    let west = (dx < 0.0) ^ mirrored;
    let ratio = dx.abs() / width.max(1) as f32;
    let mut next = if west {
        (current as f32 * (1.0 + ratio)).ceil() as usize
    } else {
        (current as f32 / (1.0 + ratio)).floor() as usize
    };
    if (current < CAPACITY && next > CAPACITY) || (current > CAPACITY && next < CAPACITY) {
        next = CAPACITY;
    }
    next.clamp(MIN_CAPACITY, MAX_CAPACITY)
}

impl Reader {
    pub(super) fn fixed_book_map_capacity(&self, book_id: u64) -> usize {
        self.library
            .state(book_id)
            .and_then(|state| state.book_map_pages_per_row)
            .map_or(CAPACITY, |capacity| {
                usize::from(capacity).clamp(MIN_CAPACITY, MAX_CAPACITY)
            })
    }

    pub(super) fn fixed_book_map_edge_swipe(
        &mut self,
        input: Input,
        start_x: f32,
    ) -> Option<Change> {
        if self.screen != Screen::BookMap || self.fixed.is_none() || self.fixed_map_help {
            return None;
        }
        let Input::Swipe { dx, dy, .. } = input else {
            return None;
        };
        if dy == 0.0 || dy.abs() < dx.abs() {
            return None;
        }
        let layout = self.navigation_layout();
        let on_edge = if layout.mirrored {
            start_x >= layout.width as f32 * 7.0 / 8.0
        } else {
            start_x < layout.width as f32 / 8.0
        };
        if !on_edge {
            return None;
        }

        let overview = self.book_map_overview;
        let depth = self.book_map_toc_depth();
        let delta = if dy > 0.0 { 1 } else { -1 };
        let (next_depth, next_flat) = adjusted_toc_depth(
            depth,
            self.overview_max_chapter_levels(),
            self.map_window.flat,
            overview,
            delta,
        );
        if next_depth == depth && next_flat == self.map_window.flat {
            return Some(Change::None);
        }
        let id = self.open_book_id()?;
        let custom = self
            .library
            .state(id)
            .is_some_and(|state| state.custom_contents.enabled);
        let flat_preference = (!overview).then_some(next_flat);
        if let Err(error) = self.library.save_book_map_preferences(
            id,
            custom,
            overview,
            next_depth,
            flat_preference,
            None,
        ) {
            return Some(self.report(error));
        }

        let previous = self.map_window;
        if next_flat != previous.flat {
            let fixed = self.fixed.as_ref()?;
            let count = fixed.reading.count();
            let mut window = previous;
            window.flat = next_flat;
            if next_flat && window.span == 0 && count > window.capacity {
                window = MapWindow::initial_with_capacity(
                    fixed.reading.page(),
                    count,
                    true,
                    self.controls.book_map_opens_at_current(),
                    window.capacity,
                );
            }
            self.map_window = window;
        }
        Some(if next_depth != depth || next_flat != previous.flat {
            Change::Partial
        } else {
            Change::None
        })
    }

    pub(super) fn fixed_book_map_width_swipe(&mut self, input: Input) -> Option<Change> {
        if self.screen != Screen::BookMap || self.fixed.is_none() || self.fixed_map_help {
            return None;
        }
        let Input::Swipe { dx, dy, start_y } = input else {
            return None;
        };
        if dx.abs() <= dy.abs() {
            return None;
        }
        let layout = self.navigation_layout();
        if start_y <= layout.height as f32 * 7.0 / 8.0 {
            return None;
        }
        if self.book_map_overview {
            return Some(Change::None);
        }

        let current = self.map_window.capacity;
        let next = adjusted_page_slot_capacity(current, dx, layout.width, layout.mirrored);
        if next == current {
            return Some(Change::None);
        }

        let id = self.open_book_id()?;
        let depth = self.book_map_toc_depth();
        let custom = self
            .library
            .state(id)
            .is_some_and(|state| state.custom_contents.enabled);
        if let Err(error) = self.library.save_book_map_preferences(
            id,
            custom,
            false,
            depth,
            Some(self.map_window.flat),
            Some(next as u8),
        ) {
            return Some(self.report(error));
        }
        let total = self.fixed.as_ref()?.reading.count();
        self.map_window = self.map_window.with_capacity(next, total);
        Some(Change::Partial)
    }

    pub(super) fn book_map_toc_depth(&self) -> u8 {
        let maximum = self.overview_max_chapter_levels();
        let Some(id) = self.open_book_id() else {
            return 0;
        };
        let Some(state) = self.library.state(id) else {
            return maximum;
        };
        let custom = state.custom_contents.enabled;
        let saved = match (self.book_map_overview, custom) {
            (false, false) => state.book_map_toc_depth,
            (false, true) => state.book_map_custom_toc_depth,
            (true, false) => state.book_map_overview_toc_depth,
            (true, true) => state.book_map_overview_custom_toc_depth,
        };
        saved.unwrap_or(maximum).min(maximum)
    }

    pub(super) fn book_map_sections(&self, fixed: &super::ActiveFixed) -> Vec<(usize, String)> {
        let levels = usize::from(self.book_map_toc_depth());
        if levels == 0 {
            return Vec::new();
        }
        let count = fixed.reading.count();
        let mut sections: Vec<(usize, String)> = if let Some(custom) = self
            .library
            .state(fixed.id)
            .map(|state| &state.custom_contents)
            .filter(|custom| custom.enabled)
        {
            custom
                .entries()
                .iter()
                .filter_map(|entry| {
                    let position = &entry.position;
                    (position.chapter == 0 && position.anchor.is_none() && position.page < count)
                        .then(|| (position.page, entry.label.clone()))
                })
                .collect()
        } else {
            fixed
                .reading
                .chapter_outline()
                .filter(|entry| entry.depth < levels)
                .filter_map(|entry| {
                    entry
                        .page
                        .filter(|page| *page < count)
                        .map(|page| (page, entry.title.clone()))
                })
                .collect()
        };
        sections.sort_by_key(|(page, _)| *page);
        sections.dedup_by_key(|(page, _)| *page);
        sections
    }

    pub(super) fn draw_fixed_book_map(&self, canvas: &mut Canvas) {
        let Some(fixed) = &self.fixed else { return };
        let reading = &fixed.reading;
        let language = self.controls.interface_language;
        let layout = self.navigation_layout();
        let count = reading.count();
        let reading_page = reading.page();
        let ribbon = self.fixed_ribbon_map_focus();
        let focus = ribbon.map_or(reading_page, |(page, _)| page);
        let state = self.library.state(fixed.id);
        let window = self.map_window;
        let pages = window.pages(count);
        let alternative_theme = self.controls.book_map_uses_alternative_theme();
        let marker_level = self.controls.book_map_ten_page_markers();
        let sections = self.book_map_sections(fixed);
        let pinned_page =
            state.and_then(|state| fixed_pinned_page(state.pinned_position.as_ref(), count));
        let history_pages = |locations: &[super::HistoryLocation]| {
            locations
                .iter()
                .rev()
                .take(3)
                .enumerate()
                .filter_map(|(index, location)| {
                    let position = &location.position;
                    (position.chapter == 0 && position.anchor.is_none() && position.page < count)
                        .then_some((position.page, index + 1))
                })
                .collect::<Vec<_>>()
        };
        let previous_history = history_pages(&self.back);
        let next_history = history_pages(&self.forward);
        // Fixed-document visit keys are zero-based physical pages. Aggregate
        // only the visible bounded slots, not unrelated or undated totals.
        let mut slot_seconds = [0u64; MAX_CAPACITY];
        let mut slot_current_session = [false; MAX_CAPACITY];
        let now = crate::mark_time::now();
        if self.reading_history.options().enabled {
            let span = window.slot_span(count);
            for visit in self
                .reading_history
                .visits()
                .iter()
                .filter(|visit| visit.book == fixed.id)
            {
                let Ok(page) = usize::try_from(visit.page) else {
                    continue;
                };
                if !pages.contains(&page) {
                    continue;
                }
                let slot = (page - pages.start) / span;
                if let Some(seconds) = slot_seconds.get_mut(slot) {
                    *seconds = seconds.saturating_add(u64::from(visit.seconds));
                    slot_current_session[slot] |= now.is_some_and(|now| {
                        self.reading_history.visit_in_current_session(visit, now)
                    });
                }
            }
        }
        let max_seconds = slot_seconds.iter().copied().max().unwrap_or(0);
        let mut summary = format!(
            "{} {}   ·   {} {}",
            language.book_map_text("Pages"),
            range_label(&pages),
            language.book_map_text("Reading page"),
            reading_page + 1
        );
        if !self.book_map_overview {
            summary.push_str(&format!("   ·   Slots {}", window.capacity));
        }
        if ribbon.is_some() {
            summary.push_str(&format!(
                "   ·   {} {}",
                language.book_map_text("Map focus"),
                focus + 1
            ));
        }
        if let Some(page) = pinned_page.filter(|page| pages.contains(page)) {
            summary.push_str("   ·   ");
            summary.push_str(language.book_map_text("Pinned location"));
            summary.push(' ');
            summary.push_str(&page.saturating_add(1).to_string());
        }
        if max_seconds > 0 {
            summary.push_str("   ·   ");
            summary.push_str(language.book_map_text("Reading time"));
            if slot_current_session.iter().any(|&current| current) {
                summary.push_str("   ·   ");
                summary.push_str(language.book_map_text("Gray: this session"));
            }
        }
        if previous_history
            .iter()
            .chain(&next_history)
            .any(|(page, _)| pages.contains(page))
        {
            summary.push_str("   ·   ");
            summary.push_str(language.book_map_text("Filled: previous; outline: next"));
        }
        canvas.text(layout.body(137, 65), &summary, CAPTION.lines(2));
        for (index, slot) in window.slots(count).enumerate() {
            let rect = projected_cell_with_capacity(layout, index, window.capacity);
            let previous = previous_history
                .iter()
                .find(|(page, _)| slot.contains(page))
                .map(|(_, number)| *number);
            let next = next_history
                .iter()
                .find(|(page, _)| slot.contains(page))
                .map(|(_, number)| *number);
            let selected = slot.contains(&focus);
            let hidden = reading
                .hidden_flow_map()
                .is_some_and(|flows| flows.count_in(0, slot.clone()) < slot.len());
            let pressed = canvas.control_pressed(rect, false);
            let ink = if pressed { 255 } else { 0 };
            let tile_paper = if pressed {
                0
            } else if hidden {
                235
            } else if alternative_theme {
                if index % 2 == 0 { 230 } else { 246 }
            } else {
                255
            };
            canvas.panel(rect, 16, if selected { 6 } else { 2 }, tile_paper);
            let browser_marker = ribbon.is_some_and(|(_, page)| slot.contains(&page));
            let pinned_marker = pinned_page.is_some_and(|page| slot.contains(&page));
            let reading_marker = slot.contains(&reading_page);
            if slot.len() == 1 && marker_level > 0 {
                let page_number = slot.start + 1;
                let is_ten = page_number % 10 == 0;
                let is_five = marker_level == 3 && page_number % 5 == 0;
                if is_ten || is_five {
                    let large = is_ten && marker_level > 1;
                    let width = if large { 10 } else { 6 };
                    let height = if large { 16 } else { 10 };
                    canvas.fill(
                        Rect::new(rect.x + (rect.w - width) / 2, rect.y, width, height),
                        ink,
                    );
                }
            }
            let label_inset = if reading_marker { 38 } else { 12 };
            let right_inset =
                10 + if browser_marker { 28 } else { 0 } + if pinned_marker { 28 } else { 0 };
            let label_width = (rect.w - label_inset - right_inset).max(1);
            if reading_marker {
                // Keep the actual reading page visible even when the map's
                // focus came from a different Page Browser position.
                let x = rect.x + 12;
                let y = rect.y + 23;
                canvas.fill(Rect::new(x + 6, y, 6, 6), ink);
                canvas.fill(Rect::new(x + 3, y + 6, 12, 6), ink);
                canvas.fill(Rect::new(x, y + 12, 18, 6), ink);
            }
            canvas.text(
                Rect::new(rect.x + label_inset, rect.y + 10, label_width, 53),
                &range_label(&slot),
                TextStyle::new(29).bold().ink(ink),
            );
            if browser_marker {
                canvas.panel(
                    Rect::new(rect.right() - 31, rect.y + 27, 17, 17),
                    4,
                    3,
                    if pressed { 0 } else { 255 },
                );
            }
            if pinned_marker {
                let x = rect.right() - if browser_marker { 64 } else { 31 };
                canvas.icon(Rect::new(x, rect.y + 23, 26, 26), bar_icons::PINNED, ink);
            }
            let chapter = sections
                .get(sections.partition_point(|(page, _)| *page < slot.start))
                .filter(|(page, _)| *page < slot.end)
                .map(|(_, title)| title.as_str());
            let folio = printed_page_range_label(
                &slot,
                reading.page_label(slot.start),
                reading.page_label(slot.end.saturating_sub(1)),
            );
            let detail = match (chapter, folio.as_deref()) {
                (Some(chapter), Some(folio)) => Some(format!("{chapter}\n{folio}")),
                (Some(chapter), None) => Some(chapter.to_owned()),
                (None, Some(folio)) => Some(folio.to_owned()),
                (None, None) => None,
            };
            if let Some(detail) = detail {
                canvas.text(
                    Rect::new(
                        rect.x + 12,
                        rect.y + 54,
                        (rect.w
                            - 24
                            - if previous.is_some() || next.is_some() {
                                66
                            } else {
                                0
                            })
                        .max(1),
                        rect.h - 110,
                    ),
                    &detail,
                    TextStyle::new(19).ink(ink).lines(2),
                );
            }
            // Filled and outlined numbered badges mirror the two history
            // directions. Grouped slots show only the nearest in each stack.
            let background = tile_paper;
            if let Some(number) = previous {
                let badge = Rect::new(rect.right() - 72, rect.y + 64, 24, 24);
                canvas.fill(badge, ink);
                canvas.text(
                    badge,
                    &number.to_string(),
                    TextStyle::new(18).bold().center().ink(background),
                );
            }
            if let Some(number) = next {
                let badge = Rect::new(rect.right() - 43, rect.y + 64, 24, 24);
                canvas.fill(badge, ink);
                canvas.fill(badge.inset(2), background);
                canvas.text(
                    badge,
                    &number.to_string(),
                    TextStyle::new(18).bold().center().ink(ink),
                );
            }
            // The rail locates the current page inside a grouped tile.
            if slot.len() > 1 {
                let rail = Rect::new(rect.x + 12, rect.bottom() - 15, rect.w - 24, 5);
                canvas.fill(
                    rail,
                    if pressed {
                        160
                    } else if alternative_theme {
                        130
                    } else {
                        186
                    },
                );
                let divisions = slot.len().min((rail.w / 6) as usize);
                for i in 1..divisions {
                    canvas.fill(
                        Rect::new(
                            rail.x + (i * rail.w as usize / divisions) as i32,
                            rail.y,
                            2,
                            rail.h,
                        ),
                        if pressed { 0 } else { 255 },
                    );
                }
                if marker_level > 0 {
                    let interval = if marker_level == 3 { 5 } else { 10 };
                    let mut page = (slot.start / interval + 1) * interval;
                    while page <= slot.end {
                        if marker_level == 3 || page % 10 == 0 {
                            let large = page % 10 == 0 && marker_level > 1;
                            let marker_width = if large { 4 } else { 2 };
                            let marker_height = if large { 11 } else { 7 };
                            let offset = (page - slot.start) * rail.w as usize / slot.len();
                            let x = (rail.x + offset as i32 - marker_width / 2)
                                .clamp(rail.x, rail.right() - marker_width);
                            canvas.fill(
                                Rect::new(
                                    x,
                                    rail.y - (marker_height - rail.h) / 2,
                                    marker_width,
                                    marker_height,
                                ),
                                0,
                            );
                        }
                        let Some(next) = page.checked_add(interval) else {
                            break;
                        };
                        page = next;
                    }
                }
                if selected {
                    let x = ((focus - slot.start) as f64 / slot.len() as f64 * f64::from(rail.w))
                        as i32;
                    let width = (rail.w as f64 / slot.len() as f64).ceil() as i32;
                    let width = width.max(3).min(rail.w - x);
                    let x = if layout.mirrored {
                        rail.right() - x - width
                    } else {
                        rail.x + x
                    };
                    canvas.fill(Rect::new(x, rail.y - 4, width, 9), ink);
                }
            }
            if let Some(state) = state {
                let icon_y = rect.bottom() - 50;
                if state
                    .bookmarks
                    .iter()
                    .any(|mark| slot.contains(&mark.position.page))
                {
                    canvas.icon(
                        Rect::new(rect.x + 12, icon_y, 30, 30),
                        bar_icons::BOOKMARK,
                        ink,
                    );
                }
                let highlighted = state
                    .pdf_highlights
                    .iter()
                    .any(|mark| mark.parts().any(|(page, _, _)| slot.contains(&page)));
                let noted = state.bookmarks.iter().any(|mark| {
                    mark.position.chapter == 0
                        && mark.position.anchor.is_none()
                        && slot.contains(&mark.position.page)
                        && mark
                            .note
                            .as_ref()
                            .is_some_and(|note| !note.trim().is_empty())
                }) || state.pdf_highlights.iter().any(|mark| {
                    mark.note
                        .as_ref()
                        .is_some_and(|note| !note.trim().is_empty())
                        && mark.parts().any(|(page, _, _)| slot.contains(&page))
                });
                let separate_note = highlighted && noted && !hidden && rect.w >= 150;
                if highlighted && (!noted || separate_note) {
                    canvas.icon(
                        Rect::new(rect.x + 50, icon_y, 30, 30),
                        bar_icons::HIGHLIGHT,
                        ink,
                    );
                }
                if noted {
                    canvas.icon(
                        Rect::new(rect.x + if separate_note { 88 } else { 50 }, icon_y, 30, 30),
                        bar_icons::EDIT,
                        ink,
                    );
                }
            }
            if hidden {
                canvas.text(
                    Rect::new(rect.right() - 105, rect.bottom() - 50, 93, 34),
                    language.book_map_text("Hidden"),
                    TextStyle::new(22).ink(ink),
                );
            }
            let seconds = slot_seconds.get(index).copied().unwrap_or(0);
            if max_seconds > 0 && seconds > 0 {
                let max_height = (rect.h - 20).max(1);
                let height =
                    ((u128::from(seconds) * max_height as u128) / u128::from(max_seconds)) as i32;
                let height = height.clamp(6.min(max_height), max_height);
                let current = slot_current_session.get(index).copied().unwrap_or(false);
                let bar_ink = match (pressed, current) {
                    (true, true) => 170,
                    (true, false) => 255,
                    (false, true) => 140,
                    (false, false) => 0,
                };
                canvas.fill(
                    Rect::new(rect.right() - 12, rect.bottom() - 10 - height, 4, height),
                    bar_ink,
                );
            }
        }
        if window.adjacent(false, count).is_some() {
            canvas.button(
                layout.previous(),
                language.book_map_text("Previous"),
                false,
                false,
            );
        }
        if window.adjacent(true, count).is_some() {
            canvas.button(layout.next(), language.book_map_text("Next"), false, false);
        }
        canvas.button(
            return_to_book_button(layout),
            language.book_map_text("Return to book"),
            false,
            false,
        );
        canvas.button(
            help_button(layout),
            language.book_map_text("Help"),
            false,
            false,
        );
        if self.fixed_map_help {
            self.draw_fixed_map_help(canvas, layout);
        }
    }

    fn draw_fixed_map_help(&self, canvas: &mut Canvas, layout: NavigationLayout) {
        let language = self.controls.interface_language;
        let place = |rect| layout.centered(rect);
        canvas.popup(place(HELP_PANEL));
        canvas.text(
            place(Rect::new(196, 449, 624, 84)),
            language.book_map_text("Book map help"),
            TextStyle::new(42).bold(),
        );
        canvas.button(
            place(HELP_DONE),
            language.book_map_text("Done"),
            true,
            false,
        );
        for (index, line) in [
            "Tap a group to open its Page Browser or go to its first page.",
            "Page buttons move between groups. Back returns to the book.",
            "Bookmark, marker and pencil icons indicate bookmarks, highlights and notes.",
            "Reading-time bars show visits; gray includes this session when known.",
            "Filled numbered badges are previous locations; outlines are next locations.",
            "Triangle: reading page. Small outline: browser focus. Shading: hidden pages.",
            "In a crowded slot, a note icon can replace a highlight icon.",
            "Return to book closes nested maps without moving the reading page.",
        ]
        .into_iter()
        .enumerate()
        {
            canvas.text(
                place(Rect::new(196, 555 + index as i32 * 82, 864, 76)),
                language.book_map_text(line),
                TextStyle::new(25).lines(2),
            );
        }
    }

    pub(super) fn fixed_map_help_input(&mut self, input: Input) -> Option<Change> {
        if matches!(input, Input::Sleep | Input::Wake) {
            return None;
        }
        let layout = self.navigation_layout();
        if self.fixed_map_help {
            if matches!(input, Input::PageBack)
                || matches!(input, Input::Tap(x, y) if layout.centered(HELP_DONE).contains(x, y)
                    || layout.back().contains(x, y) || !layout.centered(HELP_PANEL).contains(x, y))
            {
                self.fixed_map_help = false;
                return Some(Change::Partial);
            }
            return Some(Change::None);
        }
        if matches!(input, Input::Tap(x, y) if return_to_book_button(layout).contains(x, y)) {
            self.show(Screen::Fixed);
            return Some(Change::Full);
        }
        if matches!(input, Input::Tap(x, y) if help_button(layout).contains(x, y)) {
            self.fixed_map_help = true;
            return Some(Change::Partial);
        }
        None
    }

    pub(super) fn fixed_map_input(&mut self, input: Input) -> Change {
        let Some((count, current_page)) = self
            .fixed
            .as_ref()
            .map(|fixed| (fixed.reading.count(), fixed.reading.page()))
        else {
            return Change::None;
        };
        let layout = self.navigation_layout();
        let window = self.map_window;
        if let Input::LongTap(x, y) = input {
            let on_slot = window.slots(count).enumerate().any(|(index, _)| {
                projected_cell_with_capacity(layout, index, window.capacity).contains(x, y)
            });
            if on_slot {
                self.show_book_map_overview();
                return Change::Partial;
            }
            return Change::None;
        }
        let forward = match input {
            Input::Tap(x, y) if layout.back().contains(x, y) => {
                if self.return_to_reading_menu() {
                    return Change::Partial;
                }
                self.show(Screen::Fixed);
                return Change::Full;
            }
            Input::Tap(x, y) if layout.next().contains(x, y) => true,
            Input::Tap(x, y) if layout.previous().contains(x, y) => false,
            Input::Tap(x, y) => {
                let Some(slot) = window.slots(count).enumerate().find_map(|(i, pages)| {
                    projected_cell_with_capacity(layout, i, window.capacity)
                        .contains(x, y)
                        .then_some(pages)
                }) else {
                    return Change::None;
                };
                return match self.select_book_map_page(
                    super::page_overview::MapOrigin::Fixed(window),
                    slot.start,
                ) {
                    Ok(()) if self.screen == Screen::PageOverview => Change::Partial,
                    Ok(()) => Change::Full,
                    Err(err) => self.report(err),
                };
            }
            Input::PageForward => true,
            Input::PageBack => false,
            Input::Swipe { dx, dy, .. } => {
                if dy.abs() >= dx.abs() {
                    dy < 0.0
                } else {
                    (dx < 0.0) ^ layout.mirrored
                }
            }
            _ => return Change::None,
        };
        if window.span == 0 && count > window.capacity {
            let focus = current_page;
            if let Some(active) = window.slots(count).find(|pages| pages.contains(&focus)) {
                let at = window.zoom(&active, count);
                self.map_window = at.adjacent(forward, count).unwrap_or(at);
                return Change::Partial;
            }
        }
        if let Some(next) = window.adjacent(forward, count) {
            self.map_window = next;
            Change::Partial
        } else {
            Change::None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn book_map_edge_depth_crossing_zero_toggles_flat_but_overview_stays_nested() {
        assert_eq!(adjusted_toc_depth(0, 8, false, false, -1), (1, true));
        assert_eq!(adjusted_toc_depth(1, 8, true, false, 1), (0, true));
        assert_eq!(adjusted_toc_depth(0, 8, true, false, 1), (1, false));
        assert_eq!(adjusted_toc_depth(0, 8, false, true, -1), (0, false));
        assert_eq!(adjusted_toc_depth(8, 8, false, true, 1), (8, false));
    }

    #[test]
    fn a_nested_detail_restores_its_parent_even_after_moving_to_a_sibling() {
        let total = 12543;
        let root = MapWindow::default();
        let upper = root.slots(total).nth(4).unwrap();
        let group = root.zoom(&upper, total);
        let leaf = group.zoom(&group.slots(total).nth(7).unwrap(), total);
        let next = leaf.adjacent(true, total).unwrap();
        assert_eq!(next.parent(total).pages(total), upper);
        assert_eq!(next.parent(total).parent(total).pages(total), 0..total);
        assert!(next.pages(total).start == leaf.pages(total).end);
    }

    #[test]
    fn fixed_book_map_pin_marker_ignores_reflow_and_out_of_range_locations() {
        use crate::library::ReadingPosition;

        let fixed = ReadingPosition {
            chapter: 0,
            page: 12,
            anchor: None,
        };
        let reflow = ReadingPosition {
            chapter: 1,
            page: 12,
            anchor: None,
        };
        let anchored = ReadingPosition {
            chapter: 0,
            page: 12,
            anchor: Some(crate::Anchor {
                raw_caret: None,
                book: 0,
                chapter: "chapter.xhtml".into(),
                revision: 0,
                block: 0,
                offset: 20,
                illustration: None,
                side_bias: None,
            }),
        };
        assert_eq!(fixed_pinned_page(Some(&fixed), 20), Some(12));
        assert_eq!(fixed_pinned_page(Some(&fixed), 12), None);
        assert_eq!(fixed_pinned_page(Some(&reflow), 20), None);
        assert_eq!(fixed_pinned_page(Some(&anchored), 20), None);
    }

    #[test]
    fn whole_map_covers_each_page_once_and_preserves_the_last_partial_window() {
        for count in [1, 48, 49, 1066, 12543] {
            let root = MapWindow::default();
            let slots: Vec<_> = root.slots(count).collect();
            assert!(slots.len() <= CAPACITY);
            assert!(slots.iter().cloned().flatten().eq(0..count));
            let last = slots.last().unwrap();
            if last.len() > 1 {
                let detail = root.zoom(last, count);
                assert_eq!(detail.pages(count), *last);
                assert!(detail.adjacent(true, count).is_none());
                assert_eq!(
                    detail.adjacent(false, count).unwrap().pages(count).end,
                    last.start
                );
            }
        }
    }

    #[test]
    fn configurable_page_slot_capacity_keeps_flat_windows_bounded_and_covers_the_document() {
        let total = 12_543;
        for capacity in [10, 24, CAPACITY, MAX_CAPACITY] {
            let window = MapWindow::default().with_capacity(capacity, total);
            let slots: Vec<_> = window.slots(total).collect();
            assert!(slots.len() <= capacity);
            assert!(slots.iter().cloned().flatten().eq(0..total));

            let flat = MapWindow::initial_with_capacity(8_888, total, true, true, capacity);
            assert_eq!(flat.capacity(), capacity);
            assert!(flat.span <= capacity);
            assert!(flat.slots(total).all(|slot| slot.len() == 1));
            assert!(flat.slots(total).count() <= capacity);
        }
        assert!(projected_cell_with_capacity(NavigationLayout::PORTRAIT, 71, 72).h >= 120);
    }

    #[test]
    fn printed_page_labels_are_shown_for_ranges_and_physical_labels_stay_compact() {
        assert_eq!(
            printed_page_range_label(&(0..4), Some("iv".into()), Some("vii".into())),
            Some("iv–vii".into())
        );
        assert_eq!(
            printed_page_range_label(&(8..9), Some("ix".into()), Some("ix".into())),
            Some("ix".into())
        );
        assert_eq!(printed_page_range_label(&(0..4), None, None), None);
        assert_eq!(
            printed_page_range_label(&(0..4), Some("iv".into()), None),
            Some("iv–4".into())
        );
    }

    #[test]
    fn bottom_edge_density_swipe_scales_snaps_to_default_and_respects_mirroring() {
        assert_eq!(adjusted_page_slot_capacity(48, -600.0, 1264, false), 71);
        assert_eq!(adjusted_page_slot_capacity(48, 600.0, 1264, true), 71);
        assert_eq!(adjusted_page_slot_capacity(24, -1264.0, 1264, false), 48);
        assert_eq!(adjusted_page_slot_capacity(20, 1264.0, 1264, false), 10);
        assert_eq!(adjusted_page_slot_capacity(72, -1264.0, 1264, false), 72);
    }

    #[test]
    fn flat_map_pages_in_bounded_windows_and_can_start_at_the_origin_or_current_page() {
        let total = 130;
        let current = 101;
        let focused = MapWindow::initial(current, total, true, true);
        assert_eq!(focused.pages(total), 96..(144.min(total)));
        assert!(focused.slots(total).all(|slot| slot.len() == 1));
        assert_eq!(focused.slots(total).count(), 34);
        assert_eq!(focused.adjacent(false, total).unwrap().pages(total), 48..96);

        let initial = MapWindow::initial(current, total, true, false);
        assert_eq!(initial.pages(total), 0..CAPACITY);
        assert!(initial.slots(total).all(|slot| slot.len() == 1));
        assert_eq!(initial.slots(total).count(), CAPACITY);
        assert_eq!(initial.adjacent(true, total).unwrap().pages(total), 48..96);

        let short = MapWindow::initial(5, 20, true, false);
        assert_eq!(short.pages(20), 0..20);
        assert_eq!(short.slots(20).count(), 20);
    }

    #[test]
    fn grouped_book_map_can_open_at_current_or_at_the_initial_overview() {
        let total = 130;
        let current = 101;
        let focused = MapWindow::initial(current, total, false, true);
        assert_eq!(focused.pages(total), 96..130);
        assert_eq!(focused.slots(total).count(), total - 96);
        assert!(focused.slots(total).all(|slot| slot.len() == 1));

        let initial = MapWindow::initial(current, total, false, false);
        assert_eq!(initial.pages(total), 0..130);
        assert!(initial.slots(total).count() <= CAPACITY);
        assert!(initial.slots(total).any(|slot| slot.contains(&current)));
    }

    #[test]
    fn flat_map_parent_never_expands_to_the_whole_document() {
        let flat = MapWindow::initial(101, 130, true, true);
        let parent = flat.parent(130);
        assert_eq!(parent.pages(130), 0..CAPACITY);
        assert!(parent.flat);
        assert_eq!(parent.slots(130).count(), CAPACITY);
    }
}
