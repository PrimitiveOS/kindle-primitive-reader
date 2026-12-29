use super::*;
use crate::app::tests::{Fixture, capture_test_screen, tap_contents_item};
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
    app.open_reading_edge(true, 600.0);
    let search = app.reading_button("Search");
    if app.top_group != Some(TopGroup::Search) {
        assert_eq!(tap(app, search), Change::Partial);
    }
    let search = app.reading_button("Menu search");
    assert_eq!(tap(app, search), Change::Partial);
    assert_eq!(app.screen, Screen::MenuSearch);
}

fn enter(app: &mut Reader, term: &str) {
    let layout = app.navigation_layout().keyboard();
    app.editor.text = term.chars().collect();
    app.editor.caret = app.editor.text.len();
    let go = layout
        .keyboard_keys_with(app.editor.layer, "Search")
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
    enter(&mut app, "wItH sWiPeS");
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
    assert_eq!(reopened.editor.string(), "wItH sWiPeS");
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
    assert_eq!(app.screen, Screen::FixedTools);
    assert_eq!(app.top_group, Some(TopGroup::Appearance));
    assert!(app.menu_search.focused_top(TopGroup::Appearance).is_some());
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
            .skip(index + 1)
            .any(|hit| { matches!(hit.destination.menu, Menu::List(Screen::GestureBinding(_))) }),
        "keep matching gesture assignments available"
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
    assert_eq!(app.screen, Screen::BookTools);
    assert_eq!(app.top_group, Some(TopGroup::Search));

    start(&mut app);
    enter(&mut app, "word expansion");
    let index = app
        .menu_search
        .hits
        .iter()
        .position(|hit| hit.destination.menu == Menu::Bottom(BarPanel::TextSpacing))
        .unwrap();
    app.open_menu_search_hit(index).unwrap();
    assert!(app.reading_bottom);
    assert!(app.reading_panel.is_some());
    assert!(
        app.menu_search
            .focused_bottom(app.reading_panel.unwrap())
            .is_some()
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
