//! Transient actions for the open document. Persistent choices live in Settings.
use primitive_app::Change;
use primitive_ui::{Canvas, HAIRLINE, Icon, Input, Rect, TextStyle};

use super::{
    Action, BarPanel, Reader, Screen, TopGroup, bar_icons as icons,
    interface_language::InterfaceLanguage, reading_history,
};

pub(super) fn more_label(language: InterfaceLanguage) -> &'static str {
    match language {
        InterfaceLanguage::English => "More",
        InterfaceLanguage::Vietnamese => "Thêm",
        InterfaceLanguage::Spanish => "Más",
        InterfaceLanguage::Catalan => "Més",
        InterfaceLanguage::Arabic => "المزيد",
        InterfaceLanguage::Japanese => "その他",
    }
}

/// While a child screen is open, keep the bar configuration that More covered.
/// Going back to the document itself discards this state in Reader::show.
pub(super) struct Origin {
    bottom: bool,
    panel: Option<BarPanel>,
    first_row: usize,
}

struct Shortcut {
    label: &'static str,
    action: Action,
    icon: Icon,
    rect: Rect,
}

struct Sheet {
    bounds: Rect,
    close: Rect,
    divider_y: i32,
    shortcuts: Vec<Shortcut>,
    groups: [(TopGroup, Rect); 4],
}

impl Reader {
    pub(super) fn book_actions_open(&self) -> bool {
        self.book_actions.is_some() && matches!(self.screen, Screen::BookTools | Screen::FixedTools)
    }

    pub(super) fn open_book_actions(&mut self) -> Change {
        if self.active.is_none() && self.fixed.is_none() {
            return Change::None;
        }
        self.menu_search.clear_overlays();
        let origin = self.book_actions.take();
        if self.screen != self.tools_screen() {
            self.show(self.tools_screen());
        }
        let origin = origin.unwrap_or(Origin {
            bottom: self.reading_bottom,
            panel: self.reading_panel,
            first_row: self.page_menu_row,
        });
        self.reading_bottom = origin.bottom;
        self.reading_panel = None;
        self.page_menu_row = 0;
        self.book_actions = Some(origin);
        Change::Partial
    }

    fn book_actions_sheet(&self) -> Sheet {
        let language = self.controls.interface_language;
        let (width, _) = self.reading_viewport().dimensions();
        let width = width as i32;
        let large = self.controls.large_toolbar;
        let tile_height = if large { 172 } else { 156 };
        let group_height = if large { 120 } else { 108 };
        let panel_width = (width - 96).min(1164);
        let bounds = Rect::new(
            (width - panel_width) / 2,
            if large { 148 } else { 136 },
            panel_width,
            168 + 2 * (tile_height + group_height),
        );
        let place =
            |x: i32, y, w, h| Rect::new(if language.is_rtl() { width - x - w } else { x }, y, w, h);
        let close = place(bounds.right() - 116, bounds.y + 4, 104, 104);
        let grid = bounds.inset(24);
        let top = bounds.y + 112;
        let divider_y = top + 2 * tile_height + 8;
        let mut shortcuts = Vec::with_capacity(6);
        let mut add = |label, action| {
            let i = shortcuts.len() as i32;
            let rect = place(
                grid.x + i % 3 * (grid.w / 3),
                top + i / 3 * tile_height,
                grid.w / 3,
                tile_height,
            );
            shortcuts.push(Shortcut {
                label,
                icon: icons::action_icon(&action),
                action,
                rect,
            });
        };
        add(
            language.library_title("Book details"),
            Action::OrganizeCurrent,
        );
        add(
            language.navigation_title("Book map"),
            Action::Show(Screen::BookMap),
        );
        add(language.top_control_title("Read timer"), Action::ReadAlarm);
        add(
            language.top_control_title("Reading statistics"),
            Action::ReadingHistory(reading_history::Command::Open(self.open_book_id())),
        );
        add(
            language.search_title("Dictionary lookup"),
            Action::Show(Screen::DictionaryEntry),
        );
        if self.searchable_document() {
            add(
                language.search_title("Translate page"),
                Action::TranslatePage,
            );
        } else {
            add(language.navigation_title("Page browser"), Action::Overview);
        }
        let groups = std::array::from_fn(|i| {
            let index = i as i32;
            (
                TopGroup::ALL[i],
                place(
                    grid.x + index % 2 * (grid.w / 2),
                    divider_y + 16 + index / 2 * group_height,
                    grid.w / 2,
                    group_height,
                ),
            )
        });
        Sheet {
            bounds,
            close,
            divider_y,
            shortcuts,
            groups,
        }
    }

    pub(super) fn book_actions_input(&mut self, input: Input) -> Change {
        let dismissed = match input {
            Input::Tap(x, y) | Input::LongTap(x, y) => {
                let sheet = self.book_actions_sheet();
                if let Some(button) = sheet.shortcuts.into_iter().find(|b| b.rect.contains(x, y)) {
                    if matches!(input, Input::LongTap(..)) {
                        return self.reading_action_hold(&button.action);
                    }
                    return match self.activate(button.action) {
                        Ok(()) => self.applied_change(),
                        Err(error) => self.report(error),
                    };
                }
                if matches!(input, Input::Tap(..))
                    && let Some((group, _)) =
                        sheet.groups.into_iter().find(|(_, r)| r.contains(x, y))
                {
                    self.show(Screen::ReadingActions(group));
                    return Change::Partial;
                }
                sheet.close.contains(x, y) || !sheet.bounds.contains(x, y)
            }
            Input::PageBack | Input::PageForward => true,
            Input::Swipe { dx, dy, .. } => dy.abs() > dx.abs(),
            _ => false,
        };
        if dismissed && let Some(origin) = self.book_actions.take() {
            self.set_bottom_panel(origin.panel);
            self.page_menu_row = origin.first_row;
            Change::Partial
        } else {
            Change::None
        }
    }

    pub(super) fn draw_book_actions(&self, canvas: &mut Canvas) {
        let Sheet {
            bounds,
            close,
            divider_y,
            shortcuts,
            groups,
        } = self.book_actions_sheet();
        let language = self.controls.interface_language;
        let rtl = language.is_rtl();
        let large = self.controls.large_toolbar;
        canvas.popup(bounds);
        let title = Rect::new(
            if rtl { close.right() } else { bounds.x + 40 },
            bounds.y + 30,
            bounds.w - 156,
            60,
        );
        let style = TextStyle::new(if large { 44 } else { 40 }).bold();
        canvas.text(
            title,
            language.screen_title("Book actions"),
            if rtl { style.right() } else { style },
        );
        let ink = pressed_ink(canvas, close, false);
        canvas.icon(close.inset(28), icons::CLOSE, ink);
        for y in [bounds.y + 108, divider_y] {
            canvas.fill(Rect::new(bounds.x + 30, y, bounds.w - 60, 2), HAIRLINE);
        }
        for button in shortcuts {
            let rect = button.rect;
            let ink = pressed_ink(canvas, rect, false);
            let bounds = rect.inset(10);
            let mut size = if large { 36 } else { 30 };
            let (style, height) = loop {
                let style = TextStyle::new(size)
                    .bold()
                    .center()
                    .ink(ink)
                    .break_long_words();
                let lines = canvas.text_pages(bounds, button.label, style).len().max(1);
                let height = (5 * size * lines as i32 + 3) / 4;
                if height <= bounds.h - 58 || size <= 24 {
                    break (style.lines(lines), height);
                }
                size -= 2;
            };
            let y = rect.y + (rect.h - 60 - height) / 2;
            canvas.icon(
                Rect::new(rect.x + (rect.w - 52) / 2, y, 52, 52),
                button.icon,
                ink,
            );
            canvas.text(
                Rect::new(bounds.x, y + 60, bounds.w, height + 6),
                button.label,
                style,
            );
        }
        for (group, rect) in groups {
            let ink = pressed_ink(canvas, rect, true);
            let icon_x = if rtl { rect.right() - 76 } else { rect.x + 32 };
            let arrow_x = if rtl { rect.x + 26 } else { rect.right() - 58 };
            let center = rect.y + rect.h / 2;
            canvas.icon(
                Rect::new(icon_x, center - 22, 44, 44),
                icons::group_icon(group),
                ink,
            );
            canvas.icon(
                Rect::new(arrow_x, center - 16, 32, 32),
                if rtl {
                    icons::PREVIOUS_PAGE
                } else {
                    icons::NEXT_PAGE
                },
                ink,
            );
            let label = language.text(group.label());
            let text = Rect::new(
                rect.x + if rtl { 72 } else { 100 },
                center - 25,
                rect.w - 172,
                54,
            );
            let style = TextStyle::new(if large { 36 } else { 32 }).bold().ink(ink);
            canvas.text(text, label, if rtl { style.right() } else { style });
        }
    }

    #[cfg(test)]
    pub(super) fn book_action_button(&self, label: &str) -> Option<Rect> {
        let sheet = self.book_actions_sheet();
        sheet
            .shortcuts
            .iter()
            .find(|b| b.label == label)
            .map(|b| b.rect)
            .or_else(|| {
                sheet
                    .groups
                    .into_iter()
                    .find(|(group, _)| {
                        self.controls.interface_language.text(group.label()) == label
                    })
                    .map(|(_, rect)| rect)
            })
    }
}

fn pressed_ink(canvas: &mut Canvas, rect: Rect, outline: bool) -> u8 {
    let pressed = canvas.control_pressed(rect, false);
    if outline || pressed {
        canvas.panel(rect.inset(6), 18, 2, if pressed { 0 } else { 255 });
    }
    if pressed { 255 } else { 0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{
        online_panel,
        selection_viewport_tests::{adopt, capture, press, tap},
        tests::{Fixture, tap_reading_control},
    };
    use crate::session::ReadingViewport;
    use primitive_app::App;
    use std::fs;

    fn reader(fixture: &Fixture) -> Reader {
        let fonts = [
            "NotoSans-Regular.ttf",
            "NotoSans-Bold.ttf",
            "NotoSansArabic-Regular.ttf",
        ]
        .map(|name| crate::test_fixture(&format!("fonts/{name}")));
        Reader::open(&fixture.root, &fixture.state, fonts.to_vec()).unwrap()
    }

    #[test]
    fn shortcuts_open_the_current_book_and_back_restores_the_sheet() {
        let fixture = Fixture::new();
        let mut app = reader(&fixture);
        assert_eq!(app.open_book_actions(), Change::None);
        let pdf = fixture.root.join("Harbor chart.pdf");
        fs::write(&pdf, crate::fixed::tests::document()).unwrap();
        for path in [&fixture.book, &pdf] {
            app.open_path(path).unwrap();
            let start = app.current_history_location();
            app.show(app.tools_screen());
            assert_eq!(tap_reading_control(&mut app, "More"), Change::Partial);
            for (name, destination) in [
                ("Book details", Screen::BookDetails),
                ("Book map", Screen::BookMap),
                (
                    "Reading statistics",
                    Screen::ReadingHistory(reading_history::Page::Summary),
                ),
                ("Dictionary lookup", Screen::DictionaryEntry),
                ("Translate page", Screen::OnlineLookup),
            ] {
                assert!(app.book_actions_open(), "{name}");
                tap_reading_control(&mut app, name);
                assert_eq!(app.screen, destination, "{name}");
                assert!(!app.book_actions_open());
                let back = if destination == Screen::OnlineLookup {
                    online_panel::CLOSE
                } else {
                    app.list_navigation().back()
                };
                tap(&mut app, back);
                assert!(
                    app.book_actions_open(),
                    "Back from {name} landed on {:?}",
                    app.screen
                );
                assert_eq!(app.current_history_location(), start);
            }
            tap_reading_control(&mut app, "Read timer");
            assert!(app.read_alarm.modal());
            assert!(!app.book_actions_open());
            assert_eq!(app.screen, app.surface_screen());
            assert_eq!(app.current_history_location(), start);
            app.input(Input::PageBack);
            assert!(!app.read_alarm.modal());
        }
    }

    #[test]
    fn sheet_blocks_page_turns_and_uses_page_browser_in_image_books() {
        let fixture = Fixture::new();
        let comic = fixture.root.join("Harbor.cbz");
        fs::copy(crate::test_fixture("harbor-signals.cbz"), &comic).unwrap();
        let mut app = reader(&fixture);
        app.open_path(&comic).unwrap();
        let start = app.current_history_location();
        app.show(app.tools_screen());
        for input in [
            Input::Tap(12., 1120.),
            Input::PageForward,
            Input::PageBack,
            Input::Swipe {
                dx: 0.,
                dy: 425.,
                start_y: 220.,
            },
        ] {
            tap_reading_control(&mut app, "More");
            assert!(app.book_actions_open());
            assert_eq!(app.input(input), Change::Partial);
            assert!(!app.book_actions_open());
            assert_eq!(app.screen, Screen::FixedTools);
            assert_eq!(app.current_history_location(), start);
        }
        tap_reading_control(&mut app, "More");
        assert!(app.book_action_button("Translate page").is_none());
        tap_reading_control(&mut app, "Page browser");
        assert_eq!(app.screen, Screen::PageOverview);
        let back = app.navigation_layout().back();
        tap(&mut app, back);
        assert!(app.book_actions_open());
        let close = app.book_actions_sheet().close;
        tap(&mut app, close);
        assert!(!app.book_actions_open());
        assert_eq!(app.current_history_location(), start);
    }

    #[test]
    fn dismissing_more_restores_top_only_and_the_current_text_panel() {
        let fixture = Fixture::new();
        let mut app = reader(&fixture);
        app.open_path(&fixture.book).unwrap();
        app.controls.auto_show_bottom_menu = Some(false);
        app.open_reading_edge(true, 600.);
        assert!(!app.reading_bottom);
        tap_reading_control(&mut app, "More");
        tap_reading_control(&mut app, "Navigation");
        let back = app.navigation_layout().back();
        tap(&mut app, back);
        assert!(app.book_actions_open());
        tap_reading_control(&mut app, "More");
        assert!(app.reading_top && !app.reading_bottom);
        app.show(app.tools_screen());
        tap_reading_control(&mut app, "Text");
        assert_eq!(app.reading_panel, Some(BarPanel::Text));
        tap_reading_control(&mut app, "More");
        assert!(app.book_actions_open());
        assert!(app.reading_panel.is_none());
        let close = app.book_actions_sheet().close;
        tap(&mut app, close);
        assert_eq!(app.reading_panel, Some(BarPanel::Text));
        assert!(app.reading_top && app.reading_bottom);
        assert!(!app.book_actions_open());
    }

    #[test]
    fn landscape_and_large_right_to_left_actions_are_distinct_and_reachable() {
        let fixture = Fixture::new();
        let mut app = reader(&fixture);
        let path = fixture.root.join("A Long Walk by the Shore.epub");
        fs::copy(crate::test_fixture("long-chapter.epub"), &path).unwrap();
        app.open_path(&path).unwrap();
        let mut frame = adopt(&mut app, ReadingViewport::LANDSCAPE, 1);
        app.open_book_actions();
        capture(&app, &mut frame, "book-actions-landscape.png", true);
        for (generation, viewport) in [
            (2, ReadingViewport::PORTRAIT),
            (3, ReadingViewport::LANDSCAPE),
        ] {
            let mut frame = adopt(&mut app, viewport, generation);
            app.controls.large_toolbar = true;
            app.controls.interface_language = InterfaceLanguage::Arabic;
            app.open_book_actions();
            let sheet = app.book_actions_sheet();
            let (width, height) = viewport.dimensions();
            assert!(sheet.bounds.y > 112 && sheet.bounds.bottom() < height as i32 - 112);
            assert!(sheet.bounds.x > 0 && sheet.bounds.right() < width as i32);
            assert!(sheet.close.x < sheet.shortcuts[0].rect.x);
            assert!(sheet.groups[0].1.x > sheet.groups[1].1.x);
            let controls: Vec<_> = sheet
                .shortcuts
                .iter()
                .map(|s| s.rect)
                .chain(sheet.groups.iter().map(|g| g.1))
                .chain([sheet.close])
                .collect();
            assert_eq!(controls.len(), 11);
            for (i, r) in controls.iter().enumerate() {
                assert!(r.h >= 100 && r.w >= 100);
                assert!(controls[..i].iter().all(|a| a.right() <= r.x
                    || r.right() <= a.x
                    || a.bottom() <= r.y
                    || r.bottom() <= a.y));
            }
            press(&app, &mut frame, sheet.shortcuts[0].rect, true);
            tap(&mut app, sheet.close);
            assert!(!app.book_actions_open());
        }
    }
}
