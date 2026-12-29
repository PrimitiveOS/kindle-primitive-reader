use super::*;
use crate::app::tests::{Fixture, capture_test_screen, tap_contents_item};
use crate::app::{
    controls_view::settings_search_button,
    interface_language::InterfaceLanguage,
    online_panel::LanguageField,
    selection_viewport_tests::{adopt, canvas, capture, press},
};
use crate::session::ReadingViewport;
use primitive_app::App;
use primitive_ui::Key;

fn open(fixture: &Fixture) -> Reader {
    Reader::open(
        &fixture.root,
        &fixture.state,
        vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")],
    )
    .unwrap()
}

fn at(rect: Rect) -> (f32, f32) {
    (
        rect.x as f32 + rect.w as f32 / 2.0,
        rect.y as f32 + rect.h as f32 / 2.0,
    )
}

fn tap(app: &mut Reader, rect: Rect) -> Change {
    let (x, y) = at(rect);
    app.input(Input::Tap(x, y))
}

fn start(app: &mut Reader) {
    if app.screen != Screen::ReadingControls {
        app.open_reading_edge(true, 600.0);
        let settings = app.reading_button("Settings");
        assert_eq!(tap(app, settings), Change::Partial);
    }
    assert_eq!(app.screen, Screen::ReadingControls);
    let search = settings_search_button(app.navigation_layout());
    assert_eq!(tap(app, search), Change::Partial);
    assert_eq!(app.screen, Screen::MenuSearch);
}

fn enter(app: &mut Reader, term: &str) {
    let layout = app.navigation_layout().keyboard();
    app.editor.text = term.chars().collect();
    app.editor.caret = app.editor.text.len();
    let go = layout
        .keyboard_keys_with(
            app.editor.layer,
            app.controls.interface_language.text("Search"),
        )
        .into_iter()
        .find(|(key, _)| key.key == Key::Go)
        .unwrap()
        .1;
    assert_eq!(tap(app, go), Change::Partial);
    assert_eq!(app.screen, Screen::MenuSearchResults);
}

#[test]
fn menu_search_previews_and_marks_the_real_settings_row_without_toggling_it() {
    let fixture = Fixture::new();
    let mut app = open(&fixture);
    let font = app.fonts.clone();
    app.open_path(&fixture.book).unwrap();
    app.follow_reflow_page(1, 0).unwrap();
    let position = app.current_history_location();
    let history = app.back.clone();
    start(&mut app);
    let mut frame = canvas(&app, ReadingViewport::PORTRAIT);
    capture(&app, &mut frame, "settings-search-entry.png", false);
    enter(&mut app, "With swipes");
    let hit = app
        .menu_search
        .hits
        .iter()
        .find(|hit| hit.title == "With swipes")
        .unwrap();
    assert_eq!(
        hit.breadcrumb,
        "Settings › Reading › Page turns › With swipes"
    );
    capture_test_screen(&app, &font, "READER_MENU_SEARCH_RESULTS_CAPTURE", false);
    tap_contents_item(&mut app, "With swipes");
    assert!(app.menu_search.preview.is_some());
    capture_test_screen(&app, &font, "READER_MENU_SEARCH_PREVIEW_CAPTURE", false);
    assert_eq!(app.input(Input::PageBack), Change::Partial);
    assert_eq!(app.screen, Screen::MenuSearchResults);
    assert!(app.menu_search.preview.is_none());
    tap_contents_item(&mut app, "With swipes");
    let confirm = app
        .menu_search_sheet()
        .unwrap()
        .button(SheetAction::Confirm);
    assert_eq!(tap(&mut app, confirm), Change::Partial);
    assert_eq!(app.screen, Screen::PageTurns);
    assert!(app.is_settings_child());
    assert!(app.visible_setting("With swipes").is_some());
    assert!(!app.controls.disable_page_swipes);
    assert_eq!(app.current_history_location(), position);
    assert_eq!(app.back, history);
    let ordinal = app.menu_search.focused_list(Screen::PageTurns).unwrap();
    assert_eq!(app.items()[ordinal].title, "With swipes");
    capture_test_screen(&app, &font, "READER_MENU_SEARCH_TARGET_CAPTURE", false);
    tap_contents_item(&mut app, "With swipes");
    assert!(app.controls.disable_page_swipes);
    let back = app.navigation_layout().back();
    assert_eq!(tap(&mut app, back), Change::Partial);
    assert_eq!(app.screen, Screen::ReadingControls);
    assert!(app.visible_setting("Page turns").is_some());
    assert_eq!(app.current_history_location(), position);

    drop(app);
    let mut reopened = open(&fixture);
    reopened.open_path(&fixture.book).unwrap();
    start(&mut reopened);
    assert_eq!(reopened.editor.string(), "With swipes");
}

#[test]
fn menu_search_matches_only_available_fixed_controls_and_supports_direct_jump() {
    let fixture = Fixture::new();
    let file = fixture.root.join("Chart.pdf");
    std::fs::write(&file, crate::fixed::tests::document()).unwrap();
    let mut app = open(&fixture);
    app.open_path(&file).unwrap();
    let position = app.current_history_location();
    start(&mut app);
    enter(&mut app, "line spacing");
    assert!(app.menu_search.hits.is_empty());
    let back = app.navigation_layout().back();
    assert_eq!(tap(&mut app, back), Change::Partial);
    assert_eq!(app.screen, Screen::MenuSearch);
    enter(&mut app, "fit width");
    let index = app
        .menu_search
        .hits
        .iter()
        .position(|hit| hit.title == "Fit width")
        .unwrap();
    let geometry = app.list_geometry();
    let (x, y) = at(geometry.row(index));
    assert_eq!(app.input(Input::LongTap(x, y)), Change::Partial);
    assert_eq!(app.screen, Screen::FixedViewSettings);
    assert!(app.is_settings_child());
    let ordinal = app.menu_search.focused_list(app.screen).unwrap();
    assert_eq!(app.items()[ordinal].title, "Fit width");
    assert_eq!(app.current_history_location(), position);
}

#[test]
fn menu_search_reveals_a_nested_footnote_option_without_applying_it() {
    let fixture = Fixture::new();
    let mut app = open(&fixture);
    app.open_path(&fixture.book).unwrap();
    let position = app.current_history_location();
    start(&mut app);
    enter(&mut app, "Regularize footnote");
    let index = app
        .menu_search
        .hits
        .iter()
        .position(|hit| {
            hit.breadcrumb
                .ends_with("More footnote options › Regularize footnote text")
        })
        .unwrap();
    assert!(
        index < app.list_geometry().rows,
        "the actual control belongs on the first page"
    );
    assert!(
        app.menu_search
            .hits
            .iter()
            .all(|hit| !matches!(hit.destination.screen, Screen::GestureBinding(_)))
    );
    let (x, y) = at(app.list_geometry().row(index));
    assert_eq!(app.input(Input::LongTap(x, y)), Change::Partial);
    assert_eq!(app.screen, Screen::FootnoteTweaks);
    let focused = app
        .menu_search
        .focused_list(Screen::FootnoteTweaks)
        .unwrap();
    assert_eq!(app.items()[focused].title, "Regularize footnote text");
    let book = app.open_book_id().unwrap();
    assert!(
        !app.style_store
            .data
            .enabled(book, crate::user_styles::NOTE_INLINE_SIZING)
    );
    assert_eq!(app.current_history_location(), position);
}

#[test]
fn menu_search_keeps_literal_punctuation_and_restores_the_origin_on_cancel() {
    let fixture = Fixture::new();
    let mut app = open(&fixture);
    app.open_path(&fixture.book).unwrap();
    start(&mut app);
    enter(&mut app, ".*");
    assert!(app.menu_search.hits.is_empty());
    let back = app.navigation_layout().back();
    assert_eq!(tap(&mut app, back), Change::Partial);
    assert_eq!(tap(&mut app, back), Change::Partial);
    assert_eq!(app.screen, Screen::ReadingControls);
    start(&mut app);
    enter(&mut app, "Add bookmark");
    assert!(
        app.menu_search
            .hits
            .iter()
            .all(|hit| hit.title != "Add bookmark")
    );
    assert!(
        app.menu_search
            .hits
            .iter()
            .all(|hit| hit.breadcrumb.starts_with("Settings › "))
    );
}

#[test]
fn menu_search_opens_a_settings_section_or_its_last_row_without_applying_it() {
    let fixture = Fixture::new();
    let mut app = open(&fixture);
    app.open_path(&fixture.book).unwrap();
    let origin = app.current_history_location();
    let original_refresh = app.controls.custom_refresh_rates;
    start(&mut app);
    enter(&mut app, "screen refresh");
    let index = app
        .menu_search
        .hits
        .iter()
        .position(|hit| hit.breadcrumb == "Settings › Display › Screen refresh")
        .unwrap();
    app.open_menu_search_hit(index).unwrap();
    assert_eq!(app.screen, Screen::ReadingControls);
    assert!(app.visible_setting("Refresh screen now").is_some());
    let back = app.navigation_layout().back();
    tap(&mut app, back);
    start(&mut app);
    enter(&mut app, "Custom 3 night interval");
    assert_eq!(
        app.menu_search.hits[0].breadcrumb,
        "Settings › Display › Screen refresh › Custom 3 night interval"
    );
    app.open_menu_search_hit(0).unwrap();
    assert_eq!(app.screen, Screen::ReadingControls);
    assert!(app.visible_setting("Custom 3 night interval").is_some());
    assert!(app.controls.custom_refresh_rates == original_refresh);
    assert_eq!(app.current_history_location(), origin);
}

#[test]
fn settings_search_from_documents_accepts_a_nested_control_without_a_book() {
    let fixture = Fixture::new();
    let mut app = open(&fixture);
    app.show(Screen::Library);
    assert_eq!(app.input(Input::Tap(1102., 312.)), Change::Partial);
    assert_eq!(app.screen, Screen::ReadingControls);
    assert!(app.open_book_id().is_none());
    let mut frame = canvas(&app, ReadingViewport::PORTRAIT);
    let layout = app.navigation_layout();
    press(&app, &mut frame, settings_search_button(layout), false);
    start(&mut app);
    enter(&mut app, "wItH sWiPeS");
    let index = app
        .menu_search
        .hits
        .iter()
        .position(|h| h.title == "With swipes")
        .unwrap();
    app.open_menu_search_hit(index).unwrap();
    assert_eq!(app.screen, Screen::PageTurns);
    assert!(app.is_settings_child());
    assert!(app.visible_setting("With swipes").is_some());
    assert!(!app.controls.disable_page_swipes);
    tap(&mut app, layout.back());
    assert_eq!(app.screen, Screen::ReadingControls);
    tap(&mut app, layout.back());
    assert_eq!(app.screen, Screen::Library);
}

#[test]
fn settings_search_mirrors_the_header_and_keeps_a_scrolled_position_on_cancel() {
    let fixture = Fixture::new();
    let fonts = [
        "NotoSans-Regular.ttf",
        "NotoSans-Bold.ttf",
        "NotoSansArabic-Regular.ttf",
    ]
    .map(|name| crate::test_fixture(&format!("fonts/{name}")));
    let mut app = Reader::open(&fixture.root, &fixture.state, fonts.to_vec()).unwrap();
    app.controls.interface_language = InterfaceLanguage::Arabic;
    app.show(Screen::ReadingControls);
    let mut frame = adopt(&mut app, ReadingViewport::LANDSCAPE, 1);
    app.input(Input::PageForward);
    let offset = (app.list_page, app.settings_offset());
    assert_ne!(offset, (0, 0));
    let layout = app.navigation_layout();
    let search = settings_search_button(layout);
    assert!(search.w >= 100 && search.h >= 100);
    assert!(search.x > layout.back().x);
    press(&app, &mut frame, search, true);
    start(&mut app);
    capture(&app, &mut frame, "settings-search-rtl.png", true);
    enter(&mut app, "With swipes");
    assert!(
        app.menu_search
            .hits
            .iter()
            .any(|h| h.destination.screen == Screen::PageTurns)
    );
    tap(&mut app, layout.back());
    tap(&mut app, layout.back());
    assert_eq!(app.screen, Screen::ReadingControls);
    assert_eq!(offset, (app.list_page, app.settings_offset()));
}

#[test]
fn settings_search_keeps_english_aliases_for_moved_groups_and_excludes_book_commands() {
    let fixture = Fixture::new();
    let mut app = open(&fixture);
    app.open_path(&fixture.book).unwrap();
    for language in [
        InterfaceLanguage::English,
        InterfaceLanguage::Vietnamese,
        InterfaceLanguage::Spanish,
        InterfaceLanguage::Catalan,
        InterfaceLanguage::Arabic,
        InterfaceLanguage::Japanese,
    ] {
        app.controls.interface_language = language;
        app.show(Screen::ReadingControls);
        app.begin_menu_search();
        for (query, target) in [
            ("Translation settings", Screen::TranslationSettings),
            ("Contents settings", Screen::ContentsSettings),
            ("Text settings", Screen::Typography),
            ("Back and opening position", Screen::NavigationSettings),
        ] {
            app.submit_menu_search(query).unwrap();
            assert!(
                app.menu_search.hits.iter().any(|hit| {
                    hit.destination.screen == Screen::ReadingControls
                        && matches!(
                            app.items_for(Screen::ReadingControls)[hit.destination.ordinal].action,
                            Action::Show(screen) if screen == target
                        )
                }),
                "missing {query} for {language:?}"
            );
        }
        for group in TopGroup::ALL {
            let label = language.text(group.label());
            app.submit_menu_search(label).unwrap();
            assert!(
                app.menu_search.hits.iter().all(|hit| {
                    !matches!(hit.destination.screen, Screen::ReadingActions(_))
                        && !matches!(
                            app.items_for(hit.destination.screen)[hit.destination.ordinal].action,
                            Action::Show(Screen::ReadingActions(_)) | Action::ToggleBookmark
                        )
                }),
                "book actions in {language:?} search for {label}"
            );
        }
        app.leave_menu_search();
    }
}

#[test]
fn language_picker_reuses_the_editor_without_polluting_settings_results_or_history() {
    let fixture = Fixture::new();
    let mut app = open(&fixture);
    app.open_path(&fixture.book).unwrap();
    start(&mut app);
    enter(&mut app, "Page turns");
    app.leave_menu_search();
    app.open_translation_language_picker(LanguageField::Target, Screen::TranslationSettings);
    tap_contents_item(&mut app, "Search languages");
    assert!(app.editor.string().is_empty());
    enter(&mut app, "Vietnamese");
    assert!(!app.menu_search.hits.is_empty());
    assert!(
        app.menu_search
            .hits
            .iter()
            .all(|h| h.destination.screen == Screen::TranslationSettings)
    );
    app.open_menu_search_hit(0).unwrap();
    assert_eq!(app.screen, Screen::TranslationSettings);
    assert!(app.translation_language_picker.is_some());
    assert_eq!(app.menu_search.query(), "Page turns");
}
