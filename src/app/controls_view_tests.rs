use super::*;
use crate::app::{
    Reader,
    selection_viewport_tests::{adopt, canvas, capture, press, tap},
    tests::{Fixture, tap_contents_item, tap_reading_control},
};
use crate::session::ReadingViewport;
use primitive_app::{App, Change};
use primitive_ui::Input;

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
fn categories_cover_the_entire_catalog_and_preserve_the_reading_position() {
    let fixture = Fixture::new();
    let mut app = reader(&fixture);
    app.open_path(&fixture.book).unwrap();
    let before = app.current_position();
    app.show(Screen::ReadingControls);
    let layout = app.navigation_layout();
    let mut frame = canvas(&app, ReadingViewport::PORTRAIT);
    capture(&app, &mut frame, "controls.png", false);
    let mut all: Vec<_> = app.items().into_iter().map(|i| i.title).collect();
    assert!(all.contains(&"Page turns".to_string()));
    let mut grouped = vec![];
    assert_eq!(app.input(Input::PageForward), Change::Partial);
    for tab in Tab::TABS.into_iter().skip(1) {
        let rect = tab.bounds(layout);
        assert!(rect.h >= 100 && rect.bottom() <= app.list_geometry().row(0).y);
        press(&app, &mut frame, rect, false);
        tap(&mut app, rect);
        assert_eq!(app.controls_view.selected, tab);
        assert_eq!(app.list_page, 0);
        let rows = app.items();
        assert!(!rows.is_empty());
        grouped.extend(rows.into_iter().map(|i| i.title));
    }
    all.sort();
    grouped.sort();
    assert_eq!(grouped, all);
    tap(&mut app, Tab::Reading.bounds(layout));
    tap_contents_item(&mut app, "Page turns");
    assert_eq!(app.screen, Screen::PageTurns);
    tap(&mut app, layout.back());
    assert_eq!(app.screen, Screen::ReadingControls);
    assert_eq!(app.controls_view.selected, Tab::Reading);
    tap(&mut app, Tab::Display.bounds(layout));
    capture(&app, &mut frame, "display-dark.png", true);
    tap(&mut app, layout.back());
    assert_eq!(app.screen, Screen::BookTools);
    assert_eq!(app.controls_view.selected, Tab::All);
    assert_eq!(app.current_position(), before);
}

#[test]
fn the_mirrored_landscape_tabs_and_list_share_touch_geometry() {
    let fixture = Fixture::new();
    let mut app = reader(&fixture);
    app.open_path(&fixture.book).unwrap();
    let mut frame = adopt(&mut app, ReadingViewport::LANDSCAPE, 2);
    app.controls.interface_language = InterfaceLanguage::Arabic;
    app.show(Screen::ReadingControls);
    let layout = app.navigation_layout();
    assert!(Tab::All.bounds(layout).x > Tab::General.bounds(layout).x);
    tap(&mut app, Tab::Marks.bounds(layout));
    assert_eq!(app.controls_view.selected, Tab::Marks);
    capture(&app, &mut frame, "marks-rtl.png", false);
    press(&app, &mut frame, app.list_geometry().row(0), false);
    let first = app.list_geometry().row(0);
    tap(&mut app, first);
    assert_eq!(app.screen, Screen::BookmarkListSettings);
}

#[test]
fn reading_tools_and_find_keep_the_current_passage() {
    let fixture = Fixture::new();
    let mut app = reader(&fixture);
    let path = fixture.root.join("A Long Walk by the Shore.epub");
    std::fs::copy(crate::test_fixture("long-chapter.epub"), &path).unwrap();
    app.open_path(&path).unwrap();
    let mut frame = canvas(&app, ReadingViewport::PORTRAIT);
    capture(&app, &mut frame, "reading.png", false);
    let origin = app.current_history_location();
    assert_eq!(app.input(Input::Tap(630., 44.)), Change::Partial);
    capture(&app, &mut frame, "reading-controls.png", false);
    if app.top_group != Some(crate::app::TopGroup::Navigation) {
        assert_eq!(tap_reading_control(&mut app, "Navigation"), Change::Partial);
    }
    capture(&app, &mut frame, "navigation.png", false);
    for (label, name) in [
        ("Pages", "pages.png"),
        ("Back", "navigation-return.png"),
        ("Appearance", "appearance.png"),
        ("Tools", "tools.png"),
        ("Search", "search-tools.png"),
        ("Library", "library-tools.png"),
        ("Settings", "settings.png"),
        ("Gestures & buttons", "gestures-buttons.png"),
        ("Back", "settings-return.png"),
        ("Selection & notes", "selection-settings.png"),
        ("Back", "settings-return.png"),
        ("Screen refresh", "refresh.png"),
    ] {
        let rect = app.reading_button(label);
        tap(&mut app, rect);
        capture(&app, &mut frame, name, false);
        assert_eq!(app.current_history_location(), origin);
    }
    assert_eq!(tap_reading_control(&mut app, "Done"), Change::Partial);
    assert_eq!(app.screen, Screen::Book);
    assert_eq!(app.input(Input::Tap(630., 1440.)), Change::Partial);
    if app.reading_panel.is_none() {
        assert_eq!(tap_reading_control(&mut app, "Text"), Change::Partial);
    }
    capture(&app, &mut frame, "page-settings.png", false);
    assert_eq!(tap_reading_control(&mut app, "Done"), Change::Partial);
    assert_eq!(app.screen, Screen::Book);
    app.show(Screen::Find);
    app.editor.text = "changing wind".chars().collect();
    app.editor.caret = app.editor.text.len();
    let search = app.search_layout();
    let help = search.find_option(crate::app::FIND_PATTERN_HELP);
    let pattern = search.find_option(crate::app::FIND_PATTERN);
    assert!(help.x > pattern.right());
    assert!(app.clear_query_button().unwrap().bottom() < pattern.y);
    capture(&app, &mut frame, "find.png", false);
    press(&app, &mut frame, help, false);
    tap(&mut app, help);
    assert!(app.help_popup.is_some());
    assert!(!app.find_regex);
    app.input(Input::Tap(600., 600.));
    assert!(app.help_popup.is_none());
    tap(&mut app, pattern);
    assert!(app.find_regex);
    let clear = app.clear_query_button().unwrap();
    press(&app, &mut frame, clear, false);
    tap(&mut app, clear);
    assert!(app.editor.text.is_empty());
    assert_eq!(app.editor.caret, 0);
    assert!(app.clear_query_button().is_none());
    assert!(app.find_regex);
    app.show(Screen::Book);
    assert_eq!(app.current_history_location(), origin);
}

#[test]
fn clear_last_night_override_keeps_the_last_display_page_reachable() {
    let fixture = Fixture::new();
    let mut app = reader(&fixture);
    app.open_path(&fixture.book).unwrap();
    let _frame = adopt(&mut app, ReadingViewport::LANDSCAPE, 2);
    app.show(Screen::ReadingControls);
    app.quick_display = Default::default();
    app.controls.custom_refresh_rates.set(2, true, 27).unwrap();
    let display = Tab::Display.bounds(app.navigation_layout());
    tap(&mut app, display);
    tap_contents_item(&mut app, "Use regular custom rates at night");
    assert!(!app.controls.custom_refresh_rates.has_night_overrides());
    assert!(!app.list_window().1.is_empty());
    assert_eq!(app.controls_view.selected, Tab::Display);
}

#[test]
fn mirrored_back_works_when_organizing_documents() {
    let fixture = Fixture::new();
    let mut app = reader(&fixture);
    app.controls.interface_language = InterfaceLanguage::Arabic;
    app.show(Screen::OrganizeLibrary);
    let back = app.list_navigation().back();
    assert_eq!(back.x, LIST_X);
    let mut frame = canvas(&app, ReadingViewport::PORTRAIT);
    press(&app, &mut frame, back, false);
    tap(&mut app, back);
    assert_eq!(app.screen, Screen::Library);
}

#[test]
fn back_from_a_setting_restores_its_actual_parent_and_dismiss_does_not_turn_a_page() {
    let fixture = Fixture::new();
    let mut app = reader(&fixture);
    app.open_path(&fixture.book).unwrap();
    let origin = app.current_history_location();
    app.input(Input::Tap(630., 44.));
    for label in ["Settings", "Gestures & buttons", "Page turns"] {
        let rect = app.reading_button(label);
        tap(&mut app, rect);
    }
    assert_eq!(app.screen, Screen::PageTurns);
    let back = app.navigation_layout().back();
    tap(&mut app, back);
    for label in ["Reading gestures", "Back"] {
        assert!(app.reading_button(label).h >= 100);
    }
    for label in ["Back", "All settings"] {
        let rect = app.reading_button(label);
        tap(&mut app, rect);
    }
    assert_eq!(app.screen, Screen::ReadingControls);
    tap(&mut app, back);
    assert!(app.reading_button("Gestures & buttons").h >= 100);
    tap_reading_control(&mut app, "Done");
    app.input(Input::Tap(630., 1440.));
    assert!(app.reading_panel.is_some());
    app.swipe(
        Input::Swipe {
            dx: 0.,
            dy: 150.,
            start_y: 1400.,
        },
        610.,
    );
    assert_eq!(app.screen, Screen::Book);
    assert_eq!(app.current_history_location(), origin);
}
