//! Documents keeps its folder, committed query and scroll position while the
//! keyboard previews a draft. Cancel leaves the browser unchanged.
use super::*;
use crate::app::file_search::Command;
use primitive_ui::{Press, keyboard_key};

// Distinguish file filters from the Settings sliders directly below.
const FILTER: Icon = Icon {
    stroke: &["M3 5 H21 L14 13 V18 L10 20 V13 Z"],
    fill: &[],
};

const BAR_Y: i32 = 150;
const BAR_HEIGHT: i32 = 100;
const TEXT_SIZE: i32 = 40;
pub(super) const RESULTS_Y: i32 = BAR_Y + BAR_HEIGHT + 10;

pub(super) struct SearchBar {
    pub(super) field: Rect,
    pub(super) clear: Option<Rect>,
    pub(super) options: Rect,
    paste: Rect,
}

impl SearchBar {
    pub(super) fn new(layout: NavigationLayout, has_text: bool, can_paste: bool) -> Self {
        let area = layout.body(BAR_Y, BAR_HEIGHT);
        let button = |x, w| layout.chrome_horizontal(Rect::new(x, area.y, w, area.h));
        let options_x = area.right() - 100;
        let clear_x = options_x - 112;
        let paste_x = (if has_text { clear_x } else { options_x }) - 180;
        let end = if can_paste {
            paste_x
        } else if has_text {
            clear_x
        } else {
            options_x
        };
        Self {
            field: button(area.x, end - area.x - 12),
            clear: has_text.then(|| button(clear_x, 100)),
            options: button(options_x, 100),
            paste: button(paste_x, 168),
        }
    }
}

// Keep the end visible after dismissing the keyboard, just as the shared
// single-line editor keeps the insertion point visible while typing.
fn visible_query(canvas: &mut Canvas, query: &str, width: i32) -> String {
    let text = query.replace(['\r', '\n', '\u{2028}', '\u{2029}'], " ");
    if canvas.measure(&text, TEXT_SIZE) <= width {
        return text;
    }
    let offsets: Vec<_> = text.char_indices().map(|(index, _)| index).collect();
    let start = offsets.partition_point(|&index| {
        canvas.measure(&format!("…{}", &text[index..]), TEXT_SIZE) > width
    });
    format!(
        "…{}",
        &text[offsets.get(start).copied().unwrap_or(text.len())..]
    )
}

impl Reader {
    pub(in crate::app) fn inline_library_search(&self) -> bool {
        self.screen == Screen::LibraryFind
            && !self.book_list_find
            && !self.library_goto
            && !self.book_list_goto
    }

    fn library_search_bar(&self, layout: NavigationLayout) -> SearchBar {
        let editing = self.inline_library_search();
        SearchBar::new(
            layout,
            if editing {
                !self.editor.text.is_empty()
            } else {
                !self.library_query.is_empty()
            },
            editing && self.can_paste_text(),
        )
    }

    pub(in crate::app) fn library_search_clear(&self) -> Option<Rect> {
        self.library_search_bar(self.navigation_layout()).clear
    }

    pub(in crate::app) fn library_search_paste(&self) -> Rect {
        self.library_search_bar(self.navigation_layout()).paste
    }

    pub(super) fn draw_library_search_bar(&self, canvas: &mut Canvas, layout: NavigationLayout) {
        let language = self.controls.interface_language;
        let hint = language.library_view_text("Title, author or filename");
        let bar = self.library_search_bar(layout);
        let editing = self.inline_library_search();
        let rtl = layout.chrome_is_rtl();
        let query = if editing {
            self.editor.string()
        } else {
            self.library_query.clone()
        };
        if editing && self.can_paste_text() {
            canvas.button(bar.paste, "Paste", false, false);
        }
        // The shared editor handles shaped runs and scrolling to a moved
        // caret. Keep the same baseline and icon when the field gains focus.
        if editing
            && !query.is_empty()
            && (rtl || self.editor.caret != self.editor.text.len() || !query.is_ascii())
        {
            canvas.single_line_field(bar.field, &self.editor, hint, false);
        } else {
            let pressed = !editing && canvas.control_pressed(bar.field, false);
            let background = if pressed { BLACK } else { PAPER };
            let ink = if pressed {
                PAPER
            } else if query.is_empty() {
                SECONDARY
            } else {
                BLACK
            };
            let logical = layout.chrome_horizontal(bar.field);
            let center = logical.y + logical.h / 2;
            canvas.panel(bar.field, 20, 3, background);
            canvas.icon(
                layout.chrome_horizontal(Rect::new(logical.x + 23, center - 28, 54, 54)),
                bar_icons::SEARCH,
                ink,
            );
            // Noto Sans at 40 px has a 54 px line box. Center it, including
            // the descenders in the placeholder, within the 100 px field.
            let inset = (logical.h - canvas.px(TEXT_SIZE) * 27 / 20) / 2;
            let text = layout.chrome_horizontal(Rect::new(
                logical.x + 96,
                logical.y + inset,
                logical.w - 124,
                logical.h - inset,
            ));
            let visible = visible_query(canvas, &query, text.w - 8);
            canvas.text(
                text,
                if visible.is_empty() { hint } else { &visible },
                aligned(TextStyle::new(TEXT_SIZE).ink(ink).lines(1), rtl),
            );
            if editing {
                let caret = if rtl {
                    text.right() + 3
                } else if visible.is_empty() {
                    text.x - 6
                } else {
                    text.x + canvas.measure(&visible, TEXT_SIZE) + 2
                };
                canvas.fill(Rect::new(caret, center - 26, 3, 52), BLACK);
            }
        }
        if let Some(clear) = bar.clear {
            let ink = control_ink(canvas, clear);
            canvas.icon(clear.inset(24), bar_icons::CLOSE, ink);
        }
        let ink = control_ink(canvas, bar.options);
        canvas.icon(bar.options.inset(22), FILTER, ink);
    }

    pub(in crate::app) fn reset_library_preview_page(&mut self) {
        self.library_navigation.draft_first = 0;
    }

    pub(super) fn commit_library_search(&mut self) {
        let query = self.editor.string().trim().to_owned();
        self.remember_library_query(&query);
        self.library_query = query;
        self.browser.first_item = self.library_navigation.draft_first;
        self.show(Screen::Library);
    }

    pub(super) fn library_search_bar_tap(
        &mut self,
        layout: NavigationLayout,
        x: f32,
        y: f32,
    ) -> Option<Change> {
        let bar = self.library_search_bar(layout);
        let editing = self.inline_library_search();
        let result = if bar.clear.is_some_and(|rect| rect.contains(x, y)) {
            if editing {
                self.editor.text.clear();
                self.editor.caret = 0;
                self.reset_library_preview_page();
                self.notice = None;
                Ok(())
            } else {
                self.activate(Action::ClearLibraryFilter)
            }
        } else if bar.options.contains(x, y) {
            if editing {
                self.commit_library_search();
            }
            self.file_search_command(Command::Open)
        } else if !editing && bar.field.contains(x, y) {
            self.show(Screen::LibraryFind);
            Ok(())
        } else {
            return None;
        };
        Some(match result {
            Ok(()) => Change::Partial,
            Err(error) => self.report(error),
        })
    }

    pub(in crate::app) fn library_search_input(&mut self, input: Input) -> Change {
        let layout = self.navigation_layout();
        if matches!(input, Input::Tap(x, y) if layout.back().contains(x,y)) {
            self.show(Screen::Library);
            return Change::Partial;
        }
        let Input::Tap(x, y) = input else {
            return self.library_input(input);
        };
        if y < layout.keyboard().keyboard_area().y as f32 {
            return self.library_input(input);
        }
        let action = self.controls.interface_language.library_view_text("Find");
        let Some(key) = keyboard_key(&layout.keyboard(), &self.editor, action, x, y) else {
            return Change::None;
        };
        self.notice = None;
        match self.editor.press(key) {
            Press::Go => self.commit_library_search(),
            Press::Nothing => return Change::None,
            Press::Edited => self.reset_library_preview_page(),
            _ => {}
        }
        Change::Partial
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{
        selection_viewport_tests::{adopt, canvas, capture, key, press, tap},
        tests::Fixture,
    };
    use crate::session::ReadingViewport;
    use primitive_app::App;
    use primitive_ui::Key;

    fn documents(fixture: &Fixture) -> Reader {
        let root = fixture.root.join("Documents");
        fs::create_dir_all(root.join("Reference")).unwrap();
        fs::create_dir_all(root.join("Reading list")).unwrap();
        for (source, destination) in [
            ("field-notes-epub3.epub", "Field Notes.epub"),
            ("beacon-atlas.djvu", "Beacon Atlas.djvu"),
            ("harbor-signals.cbz", "Harbor Signals.cbz"),
            ("harbor-survey.fb3", "Reference/Harbor Survey.fb3"),
            ("gray-background-scan.pdf", "Soundings.pdf"),
            ("gif-signals.epub", "Reference/Signals.epub"),
        ] {
            fs::copy(crate::test_fixture(source), root.join(destination)).unwrap();
        }
        let fonts = ["NotoSans-Regular.ttf", "NotoSans-Bold.ttf"]
            .map(|name| crate::test_fixture(&format!("fonts/{name}")));
        Reader::open(&root, &fixture.state, fonts.to_vec()).unwrap()
    }

    fn type_query(app: &mut Reader, query: &str) {
        for ch in query.chars() {
            let rect = key(app, Key::Char(ch), "Find");
            tap(app, rect);
        }
    }

    #[test]
    fn documents_search_previews_then_cancels_or_submits_without_losing_the_folder() {
        let fixture = Fixture::new();
        let mut app = documents(&fixture);
        let layout = app.navigation_layout();
        let field = app.library_search_bar(layout).field;
        let mut frame = canvas(&app, ReadingViewport::PORTRAIT);
        press(&app, &mut frame, field, false);
        tap(&mut app, field);
        assert!(app.inline_library_search());
        type_query(&mut app, "harbor");
        assert!(app.library_query.is_empty());
        assert_eq!(app.library_items_for(&app.editor.string()).count(), 2);
        capture(&app, &mut frame, "library-search.png", false);
        let live = primitive_app::frame(&app, &mut frame, false);
        let go = key(&app, Key::Go, "Find");
        tap(&mut app, go);
        assert_eq!(app.screen, Screen::Library);
        assert_eq!(app.library_query, "harbor");
        assert_eq!(app.library_items().count(), 2);
        capture(&app, &mut frame, "library-results.png", false);
        let submitted = primitive_app::frame(&app, &mut frame, false);
        let rows = (RESULTS_Y * layout.width) as usize
            ..((RESULTS_Y + ROW_HEIGHT * 2) * layout.width) as usize;
        assert!(
            live[rows.clone()] == submitted[rows],
            "Find must keep the visible book rows and their action buttons in place"
        );
        let bar = app.library_search_bar(layout);
        tap(&mut app, bar.field);
        let clear = app.library_search_clear().unwrap();
        press(&app, &mut frame, clear, false);
        tap(&mut app, clear);
        assert!(app.editor.text.is_empty());
        type_query(&mut app, "zzz");
        assert_eq!(app.library_items_for(&app.editor.string()).count(), 0);
        capture(&app, &mut frame, "library-search-empty.png", false);
        tap(&mut app, layout.back());
        assert_eq!(app.library_query, "harbor");
        assert_eq!(app.screen, Screen::Library);
        tap(&mut app, bar.clear.unwrap());
        assert_eq!(app.browser.directory(), Path::new(""));
        assert!(app.library_query.is_empty());
        tap(&mut app, field);
        assert!(app.editor.text.is_empty());
        assert_eq!(app.input(Input::PageBack), Change::Partial);
        assert_eq!(app.browser.directory(), Path::new(""));
        assert_eq!(app.screen, Screen::Library);
        tap(&mut app, bar.options);
        assert_eq!(app.screen, Screen::FileSearchOptions);
        app.file_search_command(Command::LastResults).unwrap();
        assert_eq!(app.library_query, "harbor");
        tap(&mut app, bar.clear.unwrap());
        app.browse_to(PathBuf::from("Reference")).unwrap();
        tap(&mut app, field);
        type_query(&mut app, "harbor");
        assert_eq!(
            app.library_heading(),
            ("Reference".into(), "Documents".into())
        );
        assert_eq!(app.library_items_for(&app.displayed_query()).count(), 1);
        capture(&app, &mut frame, "library-search-folder.png", false);
        let go = key(&app, Key::Go, "Find");
        tap(&mut app, go);
        assert_eq!(app.library_items().count(), 1);
        assert!(
            matches!(app.library_items().next().unwrap().action,Action::Open(book) if book.path == Path::new("Reference/Harbor Survey.fb3"))
        );
        capture(&app, &mut frame, "library-results-folder.png", false);
        tap(&mut app, bar.options);
        assert_eq!(app.file_search_checked(Command::CurrentFolder), Some(true));
        app.file_search_command(Command::CurrentFolder).unwrap();
        app.show(Screen::Library);
        assert_eq!(app.library_items().count(), 2);
        tap(&mut app, bar.field);
        tap(&mut app, layout.back());
        assert_eq!(app.browser.directory(), Path::new("Reference"));
        assert_eq!(app.file_search_checked(Command::CurrentFolder), Some(false));
        assert_eq!(app.library_items().count(), 2);
    }

    #[test]
    fn documents_search_keeps_long_text_on_one_line_and_its_tail_visible() {
        let fixture = Fixture::new();
        let mut app = documents(&fixture);
        let layout = app.navigation_layout();
        let mut frame = canvas(&app, ReadingViewport::PORTRAIT);
        let field = app.library_search_bar(layout).field;
        tap(&mut app, field);
        let query = "the complete illustrated field guide to lighthouses and harbor signals";
        app.editor.text = query.chars().collect();
        app.editor.caret = app.editor.text.len();
        capture(&app, &mut frame, "library-search-long.png", false);
        let go = key(&app, Key::Go, "Find");
        tap(&mut app, go);
        let bar = app.library_search_bar(layout);
        assert_eq!(bar.options.y, bar.field.y);
        assert_eq!(bar.clear.unwrap().y, bar.field.y);
        assert_eq!(app.library_query, query);
        let width = bar.field.w - 120;
        let tail = visible_query(&mut frame, query, width);
        assert!(tail.starts_with('…') && tail.ends_with("signals"));
        assert!(frame.measure(&tail, TEXT_SIZE) <= width);
        assert_eq!(
            visible_query(&mut frame, "first\nsecond", width),
            "first second"
        );
        capture(&app, &mut frame, "library-results-long.png", false);
    }

    #[test]
    fn documents_search_pages_real_matches_above_keyboard_and_pastes_in_both_orientations() {
        let fixture = Fixture::new();
        fs::create_dir_all(fixture.root.join("Documents")).unwrap();
        for n in 1..=16 {
            fs::write(
                fixture.root.join(format!("Documents/Tidewatch {n}.txt")),
                "An essay.",
            )
            .unwrap();
        }
        let mut app = documents(&fixture);
        app.clipboard_text = Some("Tidewatch".into());
        for (i, viewport) in [ReadingViewport::PORTRAIT, ReadingViewport::LANDSCAPE]
            .into_iter()
            .enumerate()
        {
            let mut frame = adopt(&mut app, viewport, i as u64 + 1);
            let layout = app.navigation_layout();
            let field = app.library_search_bar(layout).field;
            tap(&mut app, field);
            let paste = app.library_search_paste();
            press(&app, &mut frame, paste, false);
            tap(&mut app, paste);
            assert_eq!(app.editor.string(), "Tidewatch");
            assert!(app.library_query.is_empty());
            let titles = app
                .library_items_for("Tidewatch")
                .map(|item| item.title)
                .collect::<Vec<_>>();
            assert_eq!(titles.len(), 16);
            assert_eq!(&titles[..3], ["Tidewatch 1", "Tidewatch 2", "Tidewatch 3"]);
            let list = app.document_list(layout, titles.len());
            assert!(list.slot(layout, list.page_size - 1).bottom() <= list.pager.1.y);
            assert!(list.pager.1.bottom() <= layout.keyboard().keyboard_area().y);
            tap(&mut app, list.pager.1);
            assert_eq!(app.library_navigation.draft_first, list.page_size);
            assert_eq!(app.input(Input::PageBack), Change::Partial);
            assert_eq!(app.library_navigation.draft_first, 0);
            assert_eq!(
                app.input(Input::Swipe {
                    dx: 0.,
                    dy: -160.,
                    start_y: 311.
                }),
                Change::Partial
            );
            assert_eq!(app.library_navigation.draft_first, list.page_size);
            capture(
                &app,
                &mut frame,
                if i == 0 {
                    "library-search-paste.png"
                } else {
                    "library-search-paste-landscape.png"
                },
                false,
            );
            tap(&mut app, layout.back());
            assert_eq!(app.browser.first_item, 0);
            assert!(app.library_query.is_empty());
        }
    }

    #[test]
    fn documents_search_can_open_the_live_result_above_the_landscape_keyboard() {
        let fixture = Fixture::new();
        let mut app = documents(&fixture);
        let mut frame = adopt(&mut app, ReadingViewport::LANDSCAPE, 2);
        let layout = app.navigation_layout();
        let field = app.library_search_bar(layout).field;
        tap(&mut app, field);
        type_query(&mut app, "field");
        capture(&app, &mut frame, "library-search-landscape.png", false);
        let result = app.document_list(layout, 1).slot(layout, 0);
        assert!(result.bottom() <= layout.keyboard().keyboard_area().y);
        press(&app, &mut frame, result, false);
        tap(&mut app, result);
        assert_eq!(app.screen, Screen::Book);
        assert!(app.open_book_id().is_some());
    }

    #[test]
    fn documents_search_hint_is_one_line_centered_in_both_focus_states() {
        let fixture = Fixture::new();
        let mut app = documents(&fixture);
        let mut frame = canvas(&app, ReadingViewport::PORTRAIT);
        for focused in [false, true] {
            let field = app.library_search_bar(app.navigation_layout()).field;
            if focused {
                tap(&mut app, field);
                capture(&app, &mut frame, "library-search-focused.png", false);
            }
            assert_eq!(app.inline_library_search(), focused);
            let pixels = primitive_app::frame(&app, &mut frame, false);
            let w = frame.bounds().w as usize;
            let ink = |y: i32| {
                pixels[y as usize * w + (field.x + 96) as usize
                    ..y as usize * w + (field.right() - 26) as usize]
                    .iter()
                    .any(|value| *value < 190)
            };
            let mut range = (field.y + 5..field.bottom() - 5).filter(|&y| ink(y));
            let first = range.next().expect("visible placeholder");
            let last = range.next_back().unwrap();
            let above = first - field.y;
            let below = field.bottom() - last - 1;
            assert!(
                (above - below).abs() <= 2,
                "unbalanced field padding {above} vs {below}"
            );
            assert!(last - first < TEXT_SIZE + 6);
        }
    }
}
