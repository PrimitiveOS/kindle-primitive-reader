//! Find over the open document. A draft can count matches without saving
//! keystrokes or moving the reader. Submit or an arrow follows the result.
use std::{
    collections::VecDeque,
    ops::Range,
    time::{Duration, Instant},
};

use super::{
    Action, Canvas, Change, Editor, Input, Press, Reader, Rect, Result, Screen, bar_icons,
    keyboard_key, navigation_layout::NavigationLayout,
};
use primitive_ui::{BLACK, HAIRLINE, Icon, PAPER, SECONDARY, TextStyle};

const DEBOUNCE: Duration = Duration::from_millis(380);
pub(super) const HEIGHT: i32 = 124;
const MAX_STEPS: usize = 64;
pub(super) const PREVIOUS: Icon = Icon {
    stroke: &["M5 15 L12 8 L19 15"],
    fill: &[],
};
pub(super) const NEXT: Icon = Icon {
    stroke: &["M5 9 L12 16 L19 9"],
    fill: &[],
};

#[derive(Default)]
pub(super) struct Find {
    editing: bool,
    pub(super) deadline: Option<Instant>,
    query: Option<String>,
    saved: bool,
    /// Await the first batch, or the next batch at the live end of the list.
    waiting: VecDeque<Direction>,
    error: Option<String>,
}

#[derive(Clone, Copy, PartialEq)]
enum Direction {
    Previous,
    Next,
}

pub(super) struct Bar {
    pub(super) field: Rect,
    pub(super) clear: Option<Rect>,
    pub(super) paste: Option<Rect>,
    pub(super) count: Rect,
    pub(super) previous: Rect,
    pub(super) next: Rect,
    pub(super) options: Rect,
    pub(super) close: Rect,
}

impl Bar {
    pub(super) fn new(layout: NavigationLayout, clear: bool, paste: bool) -> Self {
        let x = layout.width - 20;
        let area = |x, width| layout.chrome_horizontal(Rect::new(x, 10, width, 100));
        let end = x - 648;
        let right = end - if clear || paste { 104 } else { 0 };
        Self {
            field: area(24, right - 24),
            clear: clear.then(|| area(end - 100, 100)),
            paste: paste.then(|| area(end - 100, 100)),
            count: area(end, 208),
            previous: area(x - 436, 104),
            next: area(x - 326, 104),
            options: area(x - 212, 104),
            close: area(x - 104, 104),
        }
    }

    pub(super) fn draw_editor_controls(&self, canvas: &mut Canvas, text: &str) {
        if let Some(rect) = self.clear {
            let ink = control(canvas, rect, true);
            canvas.circle(rect.inset(24), ink);
            canvas.icon(rect.inset(30), bar_icons::CLOSE, 255 - ink);
        }
        if let Some(rect) = self.paste {
            let ink = control(canvas, rect, true);
            canvas.icon(rect.inset(23), bar_icons::COPY, ink);
        }
        let mut size = 34;
        while size > 22 && canvas.measure(text, size) > self.count.w - 8 {
            size -= 2;
        }
        let h = size * 5 / 4;
        canvas.text(
            Rect::new(self.count.x, 60 - h / 2, self.count.w, h + 6),
            text,
            TextStyle::new(size).center().ink(SECONDARY),
        );
    }
}

impl Reader {
    pub(super) fn open_inline_find(&mut self) -> Result<()> {
        self.close_fixed_search_fit()?;
        self.cancel_search();
        self.search_result = None;
        self.result_selection = None;
        self.pdf_result_regions.clear();
        self.selection = None;
        self.pdf_selection = None;
        self.editor = Editor::new(crate::search::MAX_QUERY_BYTES);
        if let Some(last) = self
            .open_book_id()
            .and_then(|id| self.library.state(id))
            .and_then(|s| s.last_search.as_deref())
        {
            self.editor.text = last.chars().collect();
            self.editor.caret = self.editor.text.len();
        }
        self.inline_find = Some(Find {
            editing: true,
            deadline: (!self.editor.text.is_empty()).then(|| Instant::now() + DEBOUNCE),
            ..Find::default()
        });
        self.show(self.surface_screen());
        self.sync_auto_turn(Instant::now());
        Ok(())
    }

    pub(super) fn find_selected_text(&mut self, excerpt: Vec<char>, shortened: bool) -> Result<()> {
        self.open_inline_find()?;
        self.editor.caret = excerpt.len();
        self.editor.text = excerpt;
        if shortened {
            let find = self.inline_find.as_mut().unwrap();
            find.deadline = None;
            find.error = Some("Edit this excerpt to search a shorter passage".into());
        } else {
            self.submit_inline(None)?;
        }
        Ok(())
    }

    #[cfg(test)]
    pub(super) fn inline_find_close(&self) -> Rect {
        self.find_bar(self.inline_find.as_ref().unwrap()).close
    }

    fn find_bar(&self, find: &Find) -> Bar {
        let clear = find.editing && !self.editor.text.is_empty();
        let paste = find.editing && !clear && self.clipboard_text.is_some();
        Bar::new(self.navigation_layout(), clear, paste)
    }

    /// Canvas composites page bitmaps after UI controls. Clip the page to
    /// the gap and translate its raster when the match would be obscured.
    /// This never changes the anchor, zoom, page count or pagination.
    pub(super) fn inline_find_clip(
        &self,
        mut rows: Range<u32>,
        header: u32,
    ) -> (Range<u32>, u32, i32) {
        if self.goto_visible() {
            return self.goto_clip(rows);
        }
        let Some(find) = &self.inline_find else {
            return (rows, header, 0);
        };
        if find.editing {
            rows.end = rows
                .end
                .min(self.navigation_layout().keyboard().keyboard_area().y.max(0) as u32);
        }
        let top = HEIGHT + 12;
        let bottom = (rows.end.min(self.reading_viewport().page_height()) as i32 - 16).max(top);
        let target = if let (Some(doc), Some(hit)) = (&self.active, &self.result_selection) {
            doc.reading
                .highlight_rects(hit)
                .first()
                .map(|r| (r.y, r.y + r.height))
        } else if let Some(doc) = &self.fixed {
            self.pdf_result_regions.iter().find_map(|(page, bounds)| {
                doc.reading
                    .visible_rectangle(*page, *bounds)
                    .map(|r| (r.y0.floor() as i32, r.y1.ceil() as i32))
            })
        } else {
            None
        };
        let shift = match target {
            Some((start, _)) if start < top => top - start,
            Some((start, end)) if end > bottom => (bottom - end).max(top - start),
            _ => 0,
        };
        (rows, HEIGHT as u32, shift)
    }

    fn inline_count(&self) -> usize {
        if self
            .inline_find
            .as_ref()
            .is_none_or(|find| find.query.is_none())
        {
            return 0;
        }
        if self.fixed.is_some() {
            self.pdf_hits.len()
        } else {
            self.hits.len()
        }
    }

    fn collecting_hits(&self) -> bool {
        self.nearby.searching_all() || self.search_at.is_some()
    }

    fn can_step_inline(&self, find: &Find) -> bool {
        !self.editor.string().trim().is_empty()
            && find.error.is_none()
            && (find.query.is_none() || self.inline_count() > 0 || self.collecting_hits())
    }

    fn inline_counter(&self, find: &Find) -> String {
        let count = self.inline_count();
        if find.error.is_some() {
            return "!".into();
        }
        if find.deadline.is_some() || (count == 0 && self.collecting_hits()) {
            return "…".into();
        }
        if find.query.is_none() {
            return String::new();
        }
        if count == 0 {
            return self
                .controls
                .interface_language
                .document_search_text("No matches")
                .into();
        }
        let suffix = if self.collecting_hits() {
            "+"
        } else if self.reflow_results_completeness().is_some()
            || self.pdf_search.as_ref().is_some_and(|s| {
                s.skipped > 0
                    || s.memory_limited
                    || self.pdf_hits.len() == super::MAX_FIXED_SEARCH_HITS
            })
        {
            "*"
        } else {
            ""
        };
        if let Some(index) = self.search_result {
            format!("{} / {count}{suffix}", index + 1)
        } else {
            format!("{count}{suffix}")
        }
    }

    pub(super) fn draw_inline_find(&self, canvas: &mut Canvas) {
        let Some(find) = &self.inline_find else {
            return;
        };
        let bar = self.find_bar(find);
        let language = self.controls.interface_language;
        let width = canvas.bounds().w;
        canvas.fill(Rect::new(0, 0, width, HEIGHT), PAPER);
        canvas.fill(Rect::new(0, HEIGHT - 3, width, 3), BLACK);
        let hint = language.document_search_text(if self.active.is_some() && self.find_regex {
            "Regular expression"
        } else {
            "Find in book"
        });
        if find.editing {
            canvas.single_line_field(bar.field, &self.editor, hint, false);
            canvas.keyboard(self.editor.layer, language.library_view_text("Find"), None);
        } else {
            let ink = control(canvas, bar.field, true);
            let x = bar.field.x;
            let icon_x = if language.is_rtl() {
                bar.field.right() - 64
            } else {
                x + 8
            };
            canvas.icon(Rect::new(icon_x, 32, 56, 56), bar_icons::SEARCH, ink);
            let label = Rect::new(
                if language.is_rtl() { x + 12 } else { x + 80 },
                36,
                bar.field.w - 96,
                54,
            );
            let style = TextStyle::new(38).ink(ink);
            canvas.text(
                label,
                &self.editor.string().replace(['\n', '\r'], " "),
                if language.is_rtl() {
                    style.right()
                } else {
                    style
                },
            );
        }
        bar.draw_editor_controls(canvas, &self.inline_counter(find));
        let can_step = self.can_step_inline(find);
        for (rect, icon, enabled) in [
            (bar.previous, PREVIOUS, can_step),
            (bar.next, NEXT, can_step),
            (bar.options, bar_icons::SLIDERS, true),
            (bar.close, bar_icons::CLOSE, true),
        ] {
            let ink = control(canvas, rect, enabled);
            canvas.icon(rect.inset(22), icon, ink);
        }
        if let Some(error) = find.error.as_deref() {
            let area = Rect::new(0, HEIGHT, width, 80);
            canvas.popup(area.inset(-8));
            canvas.text(area.inset(18), error, TextStyle::new(30).center());
        }
    }

    /// An unsubmitted preview must never surface as the previous search
    /// under Search results. Submitted searches retain the normal list.
    pub(super) fn forget_inline_preview(&mut self) {
        if self
            .inline_find
            .as_ref()
            .is_some_and(|find| !find.saved && find.query.is_some())
        {
            self.hits.clear();
            self.pdf_hits.clear();
            self.focused_result = None;
            self.reset_match_window();
            self.search_results_navigation = Default::default();
            self.cancel_search();
            self.nearby.discard_all_completeness();
        }
    }

    fn clear_inline_target(&mut self) -> Result<()> {
        self.close_fixed_search_fit()?;
        self.forget_inline_preview();
        self.cancel_search();
        self.result_selection = None;
        self.pdf_result_regions.clear();
        self.search_result = None;
        self.notice = None;
        Ok(())
    }

    fn change_draft(&mut self) -> Result<Change> {
        self.clear_inline_target()?;
        let nonempty = !self.editor.string().trim().is_empty();
        self.inline_find = Some(Find {
            editing: true,
            deadline: nonempty.then(|| Instant::now() + DEBOUNCE),
            ..Find::default()
        });
        Ok(Change::Partial)
    }

    fn start_inline_query(&mut self, save: bool) -> Result<()> {
        let text = self.editor.string();
        let find = self.inline_find.as_mut().unwrap();
        find.deadline = None;
        find.error = None;
        if text.trim().is_empty() {
            return Ok(());
        }
        if find.query.as_deref() != Some(text.as_str()) {
            self.start_document_search(&text)?;
            self.inline_find.as_mut().unwrap().query = Some(text.clone());
        }
        if save && !self.inline_find.as_ref().unwrap().saved {
            let regex = self.active.is_some() && self.find_regex;
            let case = self.find_match_case;
            let accents = self.find_ignore_accents && !regex;
            self.update_lookup_history(|history| history.search(&text, case, accents, regex))?;
            if let Some(book) = self
                .open_book_id()
                .and_then(|id| self.library.state_mut(id))
            {
                book.last_search = Some(text);
                self.mark_dirty();
            }
            self.inline_find.as_mut().unwrap().saved = true;
        }
        Ok(())
    }

    pub(super) fn poll_inline_find(&mut self, now: Instant) -> Option<Change> {
        if self.inline_find.as_ref()?.deadline? > now {
            return None;
        }
        let result = self.start_inline_query(false).map(|_| Change::Partial);
        Some(self.inline_change(result))
    }

    fn inline_change(&mut self, result: Result<Change>) -> Change {
        match result {
            Ok(change) => change,
            Err(error) => {
                if let Some(find) = self.inline_find.as_mut() {
                    find.error = Some(error.to_string());
                    find.waiting.clear();
                    find.deadline = None;
                    Change::Partial
                } else {
                    self.report(error)
                }
            }
        }
    }

    pub(super) fn on_search_delivery(&mut self, delivery: Result<Change>) -> Change {
        let result = delivery.and_then(|change| {
            if self
                .inline_find
                .as_ref()
                .is_some_and(|f| !f.waiting.is_empty())
            {
                return self.follow_inline_hit(change);
            }
            Ok(change)
        });
        self.inline_change(result)
    }

    fn submit_inline(&mut self, direction: Option<Direction>) -> Result<Change> {
        if self.editor.string().trim().is_empty()
            || direction.is_some() && !self.can_step_inline(self.inline_find.as_ref().unwrap())
        {
            return Ok(Change::None);
        }
        self.start_inline_query(true)?;
        let find = self.inline_find.as_mut().unwrap();
        find.editing = false;
        if direction.is_some() || self.search_result.is_none() && find.waiting.is_empty() {
            if find.waiting.len() == MAX_STEPS {
                return Ok(Change::None);
            }
            find.waiting.push_back(direction.unwrap_or(Direction::Next));
            self.follow_inline_hit(Change::Partial)
        } else {
            Ok(Change::Partial)
        }
    }

    /// Consume as far as the known prefix permits, rendering at most one
    /// passage per delivery even after a burst of physical page button presses.
    fn follow_inline_hit(&mut self, change: Change) -> Result<Change> {
        let count = self.inline_count();
        if count == 0 {
            if !self.collecting_hits() {
                self.inline_find.as_mut().unwrap().waiting.clear();
            }
            return Ok(change);
        }
        let mut target = self.search_result;
        while let Some(&direction) = self.inline_find.as_ref().unwrap().waiting.front() {
            let backward = direction == Direction::Previous;
            let index = if let Some(current) = target {
                if backward {
                    current.checked_sub(1)
                } else {
                    (current + 1 < count).then_some(current + 1)
                }
            } else {
                // Search providers append hits in publication order. Only compare
                // to the current page until the first target has been selected.
                let split = if let Some(doc) = &self.fixed {
                    let page = doc.reading.page();
                    self.pdf_hits
                        .partition_point(|h| h.page < page || backward && h.page == page)
                } else if let Some(doc) = &self.active {
                    let r = &doc.reading;
                    self.hits.partition_point(|h| {
                        h.chapter < r.chapter
                            || h.chapter == r.chapter
                                && r.probe
                                    .page_for(&h.anchor)
                                    .is_some_and(|page| page < r.page || backward && page == r.page)
                    })
                } else {
                    return Err("Open a document first".into());
                };
                if backward && split == count && self.collecting_hits() {
                    break;
                }
                if backward {
                    split.checked_sub(1)
                } else {
                    (split < count).then_some(split)
                }
            };
            // Never wrap to the start of a partially delivered result set.
            if index.is_none() && self.collecting_hits() {
                break;
            }
            self.inline_find.as_mut().unwrap().waiting.pop_front();
            target = Some(index.unwrap_or(if backward { count - 1 } else { 0 }));
        }
        if let Some(index) = target
            && self.search_result != Some(index)
        {
            self.activate(if self.fixed.is_some() {
                Action::PdfSearchHit(index)
            } else {
                Action::SearchHit(index)
            })?;
            return Ok(Change::Partial);
        }
        Ok(change)
    }

    fn close_inline(&mut self) -> Result<()> {
        self.clear_inline_target()?;
        self.inline_find = None;
        self.sync_auto_turn(Instant::now());
        Ok(())
    }

    pub(super) fn inline_find_input(&mut self, input: Input) -> Option<Change> {
        self.inline_find.as_ref()?;
        if matches!(input, Input::Sleep | Input::Wake) || self.read_alarm.modal() {
            return None;
        }
        let result = self.handle_inline_find(input);
        Some(self.inline_change(result))
    }

    fn handle_inline_find(&mut self, input: Input) -> Result<Change> {
        match input {
            Input::PageForward => return self.submit_inline(Some(Direction::Next)),
            Input::PageBack => return self.submit_inline(Some(Direction::Previous)),
            _ => {}
        }
        let Input::Tap(x, y) = input else {
            return Ok(Change::None);
        };
        let find = self.inline_find.as_ref().unwrap();
        let bar = self.find_bar(find);
        if bar.close.contains(x, y) {
            self.close_inline()?;
        } else if bar.options.contains(x, y) {
            let editor = self.editor.clone();
            self.close_inline()?;
            self.show(Screen::Find);
            self.editor = editor;
        } else if bar.previous.contains(x, y) {
            return self.submit_inline(Some(Direction::Previous));
        } else if bar.next.contains(x, y) {
            return self.submit_inline(Some(Direction::Next));
        } else if bar.field.contains(x, y) {
            self.inline_find.as_mut().unwrap().editing = true;
        } else if bar.clear.is_some_and(|rect| rect.contains(x, y)) {
            self.editor = Editor::new(crate::search::MAX_QUERY_BYTES);
            return self.change_draft();
        } else if bar.paste.is_some_and(|rect| rect.contains(x, y)) {
            self.paste_text();
            if let Some(error) = self.notice.take() {
                return Err(error.into());
            }
            return self.change_draft();
        } else if y < HEIGHT as f32 {
            return Ok(Change::None);
        } else if find.editing {
            let layout = self.navigation_layout().keyboard();
            let action = self.controls.interface_language.library_view_text("Find");
            if let Some(key) = keyboard_key(&layout, &self.editor, action, x, y) {
                match self.editor.press(key) {
                    Press::Go => return self.submit_inline(None),
                    Press::Edited => return self.change_draft(),
                    Press::Nothing => return Ok(Change::None),
                    _ => {}
                }
            } else if !layout.keyboard_area().contains(x, y) {
                if self.editor.string().trim().is_empty() {
                    self.close_inline()?;
                } else {
                    return self.submit_inline(None);
                }
            }
        } else {
            self.close_inline()?;
            if self.reading_viewport().done().contains(x, y) {
                return Ok(self.exit());
            }
        }
        Ok(Change::Partial)
    }
}

pub(super) fn control(canvas: &mut Canvas, rect: Rect, enabled: bool) -> u8 {
    if !enabled {
        return HAIRLINE;
    }
    if canvas.control_pressed(rect, false) {
        canvas.panel(rect.inset(4), 16, 2, BLACK);
        PAPER
    } else {
        BLACK
    }
}

#[cfg(test)]
mod tests;
