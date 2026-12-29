//! Jump without replacing the document. GoToPage still owns the keyboard
//! and deferred indexing. On success only the compact navigation bar remains.
use super::{
    Canvas, Change, Editor, Input, Press, Reader, Rect, Screen, bar_icons,
    inline_find::{Bar, HEIGHT, NEXT, PREVIOUS, control},
    keyboard_key,
};
use primitive_ui::{BLACK, PAPER, TextStyle};
use std::{ops::Range, time::Instant};

#[derive(Default)]
pub(super) struct GoTo {
    submitted: bool,
    landed: bool,
    help: bool,
}

impl Reader {
    pub(super) fn prepare_inline_goto(&mut self, screen: Screen) {
        // Both immediate jumps and pending screen-page jobs finish via show().
        let landed = self.screen == Screen::GoToPage
            && self.inline_goto.submitted
            && matches!(screen, Screen::Book | Screen::Fixed);
        self.inline_goto = GoTo {
            landed,
            ..GoTo::default()
        };
    }

    pub(super) fn goto_visible(&self) -> bool {
        self.screen == Screen::GoToPage
            || self.inline_goto.landed && matches!(self.screen, Screen::Book | Screen::Fixed)
    }

    pub(super) fn goto_bar(&self) -> Bar {
        let editing = self.screen == Screen::GoToPage;
        let clear = editing && !self.editor.text.is_empty();
        let paste = editing && !clear && self.clipboard_text.is_some();
        Bar::new(self.navigation_layout(), clear, paste)
    }

    fn goto_header_height(&self) -> i32 {
        HEIGHT
            + if self.inline_goto.help {
                180
            } else if self.screen == Screen::GoToPage && self.notice.is_some() {
                118
            } else {
                0
            }
    }

    pub(super) fn goto_clip(&self, mut rows: Range<u32>) -> (Range<u32>, u32, i32) {
        let heading = self.goto_header_height() as u32;
        if self.screen == Screen::GoToPage {
            let keyboard = self.navigation_layout().keyboard().keyboard_area();
            rows.end = rows.end.min(keyboard.y.max(0) as u32);
            // Suppress partial text lines at both edges while typing.
            rows.start = rows.start.max(heading).min(rows.end);
        }
        (rows, heading, 0)
    }

    /// A bare number is a document page. Until indexing completes, show
    /// chapter:page instead of presenting the chapter length as a book total.
    fn goto_counter(&self) -> String {
        if let Some(fixed) = &self.fixed {
            let r = &fixed.reading;
            return format!("{} / {}", r.page() + 1, r.count());
        }
        let Some(active) = &self.active else {
            return String::new();
        };
        let r = &active.reading;
        if let Some((prefix, page, total)) = self.goto_flow_position() {
            return format!("{prefix}{page} / {total}");
        }
        if let Some((page, total)) = r.whole_book_screen_pages() {
            return format!("{page} / {total}");
        }
        format!(
            "{}:{} / {}",
            r.chapter + 1,
            r.page + 1,
            r.probe.page_count()
        )
    }

    fn goto_can_step(&self, forward: bool) -> bool {
        if let Some(fixed) = &self.fixed {
            let r = &fixed.reading;
            if let Some(flow) = r.hidden_flow_map() {
                let delta = if forward { 1 } else { -1 };
                return flow
                    .relative_page(r.page(), delta)
                    .is_some_and(|p| p != r.page());
            }
            return if forward {
                r.page() + 1 < r.count()
            } else {
                r.page() > 0
            };
        }
        let Some(active) = &self.active else {
            return false;
        };
        let r = &active.reading;
        if let Some((page, total, _)) = r.whole_book_flow_position() {
            return if forward { page < total } else { page > 1 };
        }
        if forward {
            r.chapter + 1 < r.probe.chapter_count() || r.page + 1 < r.probe.page_count()
        } else {
            r.chapter > 0 || r.page > 0
        }
    }

    pub(super) fn draw_inline_goto(&self, canvas: &mut Canvas) {
        if !self.goto_visible() {
            return;
        }
        let editing = self.screen == Screen::GoToPage;
        let language = self.controls.interface_language;
        let bar = self.goto_bar();
        let width = canvas.bounds().w;
        let height = self.goto_header_height();
        canvas.fill(Rect::new(0, 0, width, height), PAPER);
        canvas.fill(Rect::new(0, height - 3, width, 3), BLACK);
        let hint = language.text("Go to page");
        if editing {
            canvas.single_line_field(bar.field, &self.editor, hint, false);
            canvas.fill(self.navigation_layout().keyboard().keyboard_area(), PAPER);
            canvas.keyboard(self.editor.layer, language.library_view_text("Go"), None);
        } else {
            let ink = control(canvas, bar.field, true);
            let rtl = language.is_rtl();
            let icon = if rtl {
                bar.field.right() - 64
            } else {
                bar.field.x + 8
            };
            canvas.icon(Rect::new(icon, 32, 56, 56), bar_icons::JUMP, ink);
            let label = Rect::new(
                bar.field.x + if rtl { 12 } else { 80 },
                36,
                bar.field.w - 96,
                54,
            );
            let style = TextStyle::new(38).ink(ink);
            canvas.text(label, hint, if rtl { style.right() } else { style });
        }
        bar.draw_editor_controls(canvas, &self.goto_counter());
        for (rect, icon, enabled) in [
            (bar.previous, PREVIOUS, self.goto_can_step(false)),
            (bar.next, NEXT, self.goto_can_step(true)),
            (bar.options, bar_icons::INFO, true),
            (bar.close, bar_icons::CLOSE, true),
        ] {
            let ink = control(canvas, rect, enabled);
            canvas.icon(rect.inset(22), icon, ink);
        }
        if height > HEIGHT {
            let text = if self.inline_goto.help {
                let examples = if self.fixed.is_some() {
                    "15, +5, -3, 50%, label iii"
                } else {
                    "15, +5, -3, 50%, 2:4, label iii"
                };
                format!("{}\n{examples}", self.page_jump_context())
            } else {
                self.notice.clone().unwrap_or_default()
            };
            let rect = Rect::new(24, HEIGHT + 12, width - 48, height - HEIGHT - 20);
            canvas.text(rect, &text, TextStyle::new(30).center().lines(4));
        }
    }

    fn close_goto(&mut self) -> Change {
        self.inline_goto = GoTo::default();
        if self.screen == Screen::GoToPage {
            self.screen_page_jump = None;
            self.show(self.surface_screen());
        }
        self.sync_auto_turn(Instant::now());
        Change::Partial
    }

    fn submit_goto(&mut self, step: Option<isize>) -> Change {
        if let Some(delta) = step
            && !self.goto_can_step(delta > 0)
        {
            return Change::None;
        }
        if self.screen != Screen::GoToPage {
            self.show(Screen::GoToPage);
        }
        self.inline_goto.help = false;
        self.inline_goto.submitted = true;
        self.screen_page_jump = None;
        self.notice = None;
        let result = if let Some(delta) = step {
            self.jump_relative_pages(delta)
        } else if self.fixed.is_some() {
            self.jump_fixed_number(self.editor.string().trim())
        } else {
            self.jump_reflow_number()
        };
        match result {
            Ok(()) => Change::Partial,
            Err(error) => {
                self.inline_goto.submitted = false;
                self.report(self.page_jump_message(&error.to_string()))
            }
        }
    }

    pub(super) fn inline_goto_input(&mut self, input: Input) -> Option<Change> {
        if !self.goto_visible()
            || matches!(input, Input::Sleep | Input::Wake)
            || self.read_alarm.modal()
        {
            return None;
        }
        if self.chapter_navigation_job.is_some() {
            // A cross-chapter jump can temporarily show a progress dialog.
            // Its Cancel control returns to editing. × also dismisses the bar.
            if matches!(input, Input::Tap(x, y) if self.goto_bar().close.contains(x, y)) {
                self.chapter_navigation_job = None;
                return Some(self.close_goto());
            }
            return None;
        }
        Some(self.handle_goto(input))
    }

    fn handle_goto(&mut self, input: Input) -> Change {
        let (x, y) = match input {
            Input::PageForward => return self.submit_goto(Some(1)),
            Input::PageBack => return self.submit_goto(Some(-1)),
            Input::Tap(x, y) => (x, y),
            _ => return Change::None,
        };
        let editing = self.screen == Screen::GoToPage;
        let bar = self.goto_bar();
        if bar.close.contains(x, y) {
            return self.close_goto();
        }
        if bar.options.contains(x, y) {
            self.inline_goto.help = !self.inline_goto.help;
            return Change::Partial;
        }
        if bar.previous.contains(x, y) {
            return self.submit_goto(Some(-1));
        }
        if bar.next.contains(x, y) {
            return self.submit_goto(Some(1));
        }
        if bar.field.contains(x, y) {
            if !editing {
                self.show(Screen::GoToPage);
            }
            self.inline_goto.help = false;
            return Change::Partial;
        }
        if bar.clear.is_some_and(|r| r.contains(x, y)) {
            self.editor = Editor::new(96);
        } else if bar.paste.is_some_and(|r| r.contains(x, y)) {
            self.notice = None;
            self.paste_text();
            if self.notice.is_some() {
                return Change::Partial;
            }
        } else if y < HEIGHT as f32 {
            return Change::None;
        } else if self.inline_goto.help && y < self.goto_header_height() as f32 {
            self.inline_goto.help = false;
            return Change::Partial;
        } else if editing {
            let layout = self.navigation_layout().keyboard();
            let action = self.controls.interface_language.library_view_text("Go");
            if let Some(key) = keyboard_key(&layout, &self.editor, action, x, y) {
                match self.editor.press(key) {
                    Press::Go => return self.submit_goto(None),
                    Press::Nothing => return Change::None,
                    _ => {}
                }
            } else if layout.keyboard_area().contains(x, y) {
                return Change::None;
            } else {
                return self.close_goto();
            }
        } else {
            self.close_goto();
            // Once the keyboard recedes the footer is visible again. Its
            // buttons should act immediately, even while the bar is showing.
            let viewport = self.reading_viewport();
            if viewport.done().contains(x, y) {
                return self.exit();
            }
            if y >= viewport.page_height() as f32 {
                if !self.hidden_overlap_footer()
                    && self.fixed.as_ref().is_some_and(|fixed| {
                        let (minus, plus) = fixed.reading.zoom_buttons();
                        minus.contains(x, y) || plus.contains(x, y)
                    })
                {
                    return match self.handle_fixed(input) {
                        Change::None => Change::Partial,
                        change => change,
                    };
                }
                if let Some(change) = self.tap_footer(x, y)
                    && change != Change::None
                {
                    return change;
                }
            }
            return Change::Partial;
        }
        self.inline_goto = GoTo::default();
        self.screen_page_jump = None;
        self.notice = None;
        Change::Partial
    }
}

#[cfg(test)]
mod tests;
