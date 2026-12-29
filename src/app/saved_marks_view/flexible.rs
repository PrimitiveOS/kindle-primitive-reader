//! Measured bookmark rows shared by drawing, hit testing and page movement.
use primitive_ui::{BLACK, HAIRLINE, PAPER, SECONDARY, chevron};

use crate::highlight_style::HighlightColor;

#[cfg(test)]
use super::super::list_density::LIST_HEIGHT;
use super::super::list_density::{LIST_FOOTER_SPACE, font_pixels, measure_rows, text_line_height};
use super::super::navigation_layout::NavigationLayout;
use super::super::{Action, CAPTION, Canvas, Change, Input, Item, LIST_Y, Reader, Rect};
use super::appearance::draw_caption;
use super::fit::TitleFit;

const ROW_PADDING: i32 = 12;
const MIN_ROW_HEIGHT: i32 = 100;

pub(in crate::app) struct FlexibleMarks {
    items: Vec<Item>,
    pages: Vec<MarkPage>,
    measuring: Option<Canvas>,
    spill: Option<MarkRow>,
    font: u8,
    max_lines: usize,
    layout: NavigationLayout,
}

struct MarkPage {
    first: usize,
    rows: Vec<MarkRow>,
}

impl MarkPage {
    fn end(&self) -> usize {
        self.first + self.rows.len()
    }

    fn hit(&self, x: f32, y: f32) -> Option<usize> {
        self.rows
            .iter()
            .position(|row| row.rect.contains(x, y))
            .map(|offset| self.first + offset)
    }
}

struct MarkRow {
    rect: Rect,
    title: TitleFit,
    normalized_title: Option<String>,
    caption_size: i32,
    caption_height: i32,
}

fn is_saved_mark(action: &Action) -> bool {
    matches!(
        action,
        Action::Bookmark(_)
            | Action::Highlight(_)
            | Action::PdfHighlight(_)
            | Action::BookmarkBrowser(super::super::bookmark_browser::Command::Inspect(_))
    )
}

fn has_inline_icon(action: &Action) -> bool {
    matches!(
        action,
        Action::Bookmark(_) | Action::Highlight(_) | Action::PdfHighlight(_)
    )
}

impl MarkRow {
    fn measure(
        canvas: &mut Canvas,
        item: &Item,
        requested_font: u8,
        max_lines: usize,
        layout: NavigationLayout,
    ) -> Self {
        let is_mark = is_saved_mark(&item.action);
        let icon_space = if has_inline_icon(&item.action) { 56 } else { 0 };
        let font = if is_mark { requested_font } else { 18 };
        let normalized_title = item
            .title
            .contains(['\n', '\r'])
            .then(|| item.title.replace(['\n', '\r'], " "));
        let label = normalized_title.as_deref().unwrap_or(&item.title);
        let caption_size = font_pixels(font.saturating_sub(4)).min(28);
        let caption_height = if item.detail.is_some() {
            text_line_height(canvas, caption_size)
        } else {
            0
        };
        // Reader captions include dates and chapter names. Give them a full
        // line below the bookmark rather than reducing the measured title width.
        let available = layout.height - LIST_Y - LIST_FOOTER_SPACE - ROW_PADDING - caption_height;
        let row = layout.body(0, 0);
        let title = TitleFit::measure_limited(
            canvas,
            label,
            Rect::new(0, 0, row.w - 120 - icon_space, available),
            font,
            if is_mark { max_lines } else { 1 },
        );
        let height = title.height() + caption_height;
        Self {
            rect: Rect {
                h: (height + ROW_PADDING).max(MIN_ROW_HEIGHT),
                ..row
            },
            title,
            normalized_title,
            caption_size,
            caption_height,
        }
    }

    fn draw(
        &self,
        canvas: &mut Canvas,
        item: &Item,
        has_separator: bool,
        color: Option<HighlightColor>,
        icon: Option<primitive_ui::Icon>,
    ) {
        let row = self.rect;
        let pressed = canvas.control_pressed(row, false);
        if pressed {
            canvas.panel(row.inset(6), 16, 2, BLACK);
        }
        let ink = if pressed { PAPER } else { BLACK };
        let detail_ink = if pressed { PAPER } else { SECONDARY };
        let icon_space = if icon.is_some() { 56 } else { 0 };
        let text_x = row.x + 32 + icon_space;
        if let Some(icon) = icon {
            canvas.icon(
                Rect::new(row.x + 32, row.y + (row.h - 40) / 2, 40, 40),
                icon,
                ink,
            );
        }
        let title_height = self.title.height();
        let title_y = row.y + (row.h - title_height - self.caption_height) / 2;
        self.title.draw(
            canvas,
            Rect::new(text_x, title_y, row.w - 120 - icon_space, title_height),
            self.normalized_title.as_deref().unwrap_or(&item.title),
            ink,
        );
        if let Some(caption) = &item.detail {
            draw_caption(
                canvas,
                Rect::new(
                    text_x,
                    title_y + title_height,
                    row.w - 120 - icon_space,
                    self.caption_height,
                ),
                caption,
                self.caption_size,
                detail_ink,
                color,
            );
        }
        chevron(
            canvas,
            Rect::new(row.right() - 72, row.y + (row.h - 40) / 2, 40, 40),
            ink,
        );
        if has_separator {
            canvas.fill(
                Rect::new(text_x, row.bottom() - 2, row.w - 64 - icon_space, 2),
                HAIRLINE,
            );
        }
    }
}

impl FlexibleMarks {
    fn new(
        items: Vec<Item>,
        fonts: &[String],
        font: u8,
        max_lines: u8,
        layout: NavigationLayout,
    ) -> Result<Self, String> {
        // Only a line of backing pixels is needed to shape text at the real
        // canvas width. No full-screen pixel buffer is retained for this view.
        let measuring = if items.is_empty() {
            None
        } else {
            Some(Canvas::new_viewport(
                layout.width as u32,
                1,
                primitive_app::WIDTH.min(primitive_app::HEIGHT),
                fonts,
            )?)
        };
        let mut view = Self {
            items,
            pages: Vec::new(),
            measuring,
            spill: None,
            font,
            max_lines: usize::from(max_lines),
            layout,
        };
        view.append_page();
        Ok(view)
    }

    fn append_page(&mut self) -> bool {
        let Some(canvas) = self.measuring.as_mut() else {
            return false;
        };
        let first = self.pages.last().map_or(0, MarkPage::end);
        let (rows, spill) = measure_rows(
            first,
            self.items.len(),
            self.layout.height - LIST_FOOTER_SPACE,
            self.spill.take(),
            |index| {
                MarkRow::measure(
                    canvas,
                    &self.items[index],
                    self.font,
                    self.max_lines,
                    self.layout,
                )
            },
            |row| &mut row.rect,
        );
        self.spill = spill;
        if rows.is_empty() {
            return false;
        }
        let page = MarkPage { first, rows };
        if page.end() == self.items.len() {
            self.measuring = None;
        }
        self.pages.push(page);
        true
    }

    fn has_next(&self, page: usize) -> bool {
        self.pages
            .get(page)
            .is_some_and(|plan| plan.end() < self.items.len())
    }
}

impl Reader {
    pub(in crate::app) fn prepare_flexible_marks(&mut self) {
        self.flexible_marks = match self.build_flexible_marks() {
            Ok(view) => view,
            Err(error) => {
                self.report(error);
                None
            }
        };
    }

    fn build_flexible_marks(&self) -> Result<Option<FlexibleMarks>, String> {
        let browser_results = self.screen
            == super::super::Screen::BookmarkBrowser(super::super::bookmark_browser::Page::Results);
        if !self.screen.is_bookmark_list() && !browser_results {
            return Ok(None);
        }
        let Some(max_lines) = self.controls.bookmark_max_lines() else {
            return Ok(None);
        };
        let fonts = self
            .fonts
            .iter()
            .map(|font| font.display().to_string())
            .collect::<Vec<_>>();
        let items = if browser_results {
            let (count, _) =
                self.bookmark_window(super::super::bookmark_browser::Page::Results, 0, 0);
            // Keep the lazy fixed-row view available for very large libraries.
            if count > 512 {
                return Ok(None);
            }
            let (_, items) =
                self.bookmark_window(super::super::bookmark_browser::Page::Results, 0, count);
            if items.len() != count
                || items
                    .iter()
                    .map(|item| item.title.len() + item.detail.as_ref().map_or(0, String::len))
                    .sum::<usize>()
                    > 2 * 1024 * 1024
            {
                return Ok(None);
            }
            items
        } else {
            self.items()
        };
        FlexibleMarks::new(
            items,
            &fonts,
            self.controls.bookmark_density.font(),
            max_lines,
            self.navigation_layout(),
        )
        .map(Some)
    }

    pub(in crate::app) fn resize_flexible_marks(
        &self,
    ) -> Result<Option<(FlexibleMarks, usize)>, String> {
        let Some(previous) = &self.flexible_marks else {
            return Ok(None);
        };
        let first = previous
            .pages
            .get(self.list_page)
            .map_or(0, |page| page.first);
        let Some(mut next) = self.build_flexible_marks()? else {
            return Ok(None);
        };
        while next.pages.last().is_some_and(|page| page.end() <= first) && next.append_page() {}
        let page = next.pages.len().saturating_sub(1);
        Ok(Some((next, page)))
    }

    pub(in crate::app) fn draw_flexible_marks(&self, canvas: &mut Canvas) -> bool {
        let language = self.controls.interface_language;
        let Some(view) = &self.flexible_marks else {
            return false;
        };
        if self.screen
            == super::super::Screen::BookmarkBrowser(super::super::bookmark_browser::Page::Results)
        {
            self.draw_bookmark_browser_controls(
                canvas,
                super::super::bookmark_browser::Page::Results,
            );
        }
        let Some(page) = view.pages.get(self.list_page) else {
            let empty = if self.screen
                == super::super::Screen::BookmarkBrowser(
                    super::super::bookmark_browser::Page::Results,
                ) {
                language.bookmark_text("No matching marks")
            } else {
                language.bookmark_list_settings_text("No saved marks in this book")
            };
            super::super::navigation_view::empty_state(
                canvas,
                view.layout,
                self.screen,
                empty,
                language == super::super::interface_language::InterfaceLanguage::English,
            );
            return true;
        };
        canvas.fill(view.layout.body(LIST_Y, 2), HAIRLINE);
        for (index, row) in page.rows.iter().enumerate() {
            let item = &view.items[page.first + index];
            row.draw(
                canvas,
                item,
                self.controls.bookmark_list_separators && index + 1 < page.rows.len(),
                self.bookmark_row_color(&item.action),
                self.saved_mark_icon(&item.action),
            );
        }
        let previous = self.list_page > 0;
        let next = view.has_next(self.list_page);
        if previous {
            pager_button(
                canvas,
                view.layout.previous(),
                language.bookmark_list_settings_text("Previous"),
            );
        }
        if next {
            pager_button(
                canvas,
                view.layout.next(),
                language.bookmark_list_settings_text("Next"),
            );
        }
        let label = self.notice.clone().or_else(|| {
            if view.measuring.is_some() {
                Some(if language.uses_english_fallback() {
                    format!("Page {}", self.list_page + 1)
                } else {
                    format!("Trang {}", self.list_page + 1)
                })
            } else if view.pages.len() > 1 {
                Some(format!("{} / {}", self.list_page + 1, view.pages.len()))
            } else {
                None
            }
        });
        if let Some(label) = label {
            canvas.text(
                view.layout.footer_text(310, 93, 50),
                &label,
                CAPTION.center(),
            );
        }
        true
    }

    pub(in crate::app) fn flexible_mark_input(&mut self, input: Input) -> Change {
        let layout = self.navigation_layout();
        match input {
            Input::PageBack => return self.turn_flexible_bookmark_page(-1),
            Input::PageForward => return self.turn_flexible_bookmark_page(1),
            Input::Swipe { dx, dy, .. } if dy.abs() > dx.abs() => {
                return self.turn_flexible_bookmark_page(if dy < 0.0 { 1 } else { -1 });
            }
            Input::Tap(x, y) if layout.back().contains(x, y) => {
                if !self.return_to_reading_menu() {
                    self.show(self.tools_screen());
                }
                return Change::Partial;
            }
            Input::Tap(x, y) if pager_hit(layout.previous()).contains(x, y) => {
                return self.turn_flexible_bookmark_page(-1);
            }
            Input::Tap(x, y) if pager_hit(layout.next()).contains(x, y) => {
                return self.turn_flexible_bookmark_page(1);
            }
            _ => {}
        }
        let (x, y, hold) = match input {
            Input::Tap(x, y) => (x, y, false),
            Input::LongTap(x, y) => (x, y, true),
            _ => return Change::None,
        };
        let Some(view) = &mut self.flexible_marks else {
            return Change::None;
        };
        let Some(index) = view
            .pages
            .get(self.list_page)
            .and_then(|page| page.hit(x, y))
        else {
            return Change::None;
        };
        let action = if hold {
            match view.items[index].action {
                Action::Highlight(index) | Action::PdfHighlight(index) => {
                    Action::ManageHighlight(index)
                }
                _ => return Change::None,
            }
        } else {
            std::mem::replace(&mut view.items[index].action, Action::Heading)
        };
        let result = self.activate(action);
        if !hold {
            self.restore_flexible_action(index);
        }
        match result {
            Ok(()) => self.applied_change(),
            Err(error) => self.report(error),
        }
    }

    fn restore_flexible_action(&mut self, index: usize) {
        // Exports and failed actions can stay on the same screen. Restore the
        // consumed action while keeping the cached page if its rows still match.
        if !self.flexible_marks.as_ref().is_some_and(|view| {
            view.items
                .get(index)
                .is_some_and(|item| matches!(item.action, Action::Heading))
        }) {
            return;
        }
        let items = if self.screen
            == super::super::Screen::BookmarkBrowser(super::super::bookmark_browser::Page::Results)
        {
            self.bookmark_window(
                super::super::bookmark_browser::Page::Results,
                0,
                self.flexible_marks
                    .as_ref()
                    .map_or(0, |view| view.items.len()),
            )
            .1
        } else {
            self.items()
        };
        let view = self.flexible_marks.as_mut().unwrap();
        let same_rows = items.len() == view.items.len()
            && items
                .iter()
                .zip(&view.items)
                .all(|(a, b)| a.title == b.title && a.detail == b.detail);
        if same_rows {
            view.items = items;
        } else {
            self.list_page = 0;
            self.prepare_flexible_marks();
        }
    }

    fn turn_flexible_bookmark_page(&mut self, direction: isize) -> Change {
        let Some(page) = self.list_page.checked_add_signed(direction) else {
            return Change::None;
        };
        let Some(view) = &mut self.flexible_marks else {
            return Change::None;
        };
        if page < view.pages.len() || (view.has_next(self.list_page) && view.append_page()) {
            self.list_page = page;
            if self.screen
                == super::super::Screen::BookmarkBrowser(
                    super::super::bookmark_browser::Page::Results,
                )
            {
                self.bookmark_browser.reset_list_anchor();
            }
            Change::Partial
        } else {
            Change::None
        }
    }

    pub(in crate::app) fn flexible_mark_first(&self) -> Option<usize> {
        self.flexible_marks
            .as_ref()?
            .pages
            .get(self.list_page)
            .map(|page| page.first)
    }

    pub(in crate::app) fn flexible_mark_page_for(&mut self, ordinal: usize) -> Option<usize> {
        let view = self.flexible_marks.as_mut()?;
        if ordinal >= view.items.len() {
            return None;
        }
        while view.pages.last().is_some_and(|page| page.end() <= ordinal) && view.append_page() {}
        view.pages
            .iter()
            .position(|page| page.first <= ordinal && ordinal < page.end())
    }
}

fn pager_hit(face: Rect) -> Rect {
    face.inset(-14)
}

fn pager_button(canvas: &mut Canvas, face: Rect, label: &str) {
    let pressed = canvas.control_pressed(pager_hit(face), false);
    canvas.button(face, label, false, pressed);
}

#[cfg(test)]
mod appearance_tests;
#[cfg(test)]
mod tests;
