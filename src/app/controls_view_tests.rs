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

fn reveal(app: &mut Reader, title: &str) -> Rect {
    let items = app.items();
    let index = items
        .iter()
        .position(|item| item.title == title)
        .unwrap_or_else(|| panic!("Missing setting {title} in {:?}", app.screen));
    app.reveal_setting(index, items.len());
    app.visible_setting(title)
        .expect("setting should be in the revealed card")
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
    let items = app.items();
    let mut categories: Vec<_> = items
        .iter()
        .map(|item| Category::category(item, &app.controls))
        .collect();
    categories.dedup();
    assert_eq!(
        categories,
        [
            Category::Reading,
            Category::Appearance,
            Category::Navigation,
            Category::Lookup,
            Category::Display,
            Category::Marks,
            Category::Books,
            Category::General
        ]
    );
    let all: Vec<_> = items.iter().map(|row| row.title.as_str()).collect();
    let mut seen = Vec::new();
    loop {
        let window = app.settings_window();
        assert!(
            window.first <= seen.len(),
            "hardware paging skipped a setting"
        );
        for (index, row) in window.items.iter().enumerate() {
            let ordinal = window.first + index;
            assert_eq!(row.title, all[ordinal]);
            if ordinal == seen.len() {
                seen.push(row.title.clone());
            }
        }
        if seen.len() == all.len() {
            break;
        }
        assert_eq!(app.input(Input::PageForward), Change::Partial);
        assert!(app.settings_window().first > window.first);
    }
    assert_eq!(seen, all);
    let row = reveal(&mut app, "Page turns");
    press(&app, &mut frame, row, false);
    tap(&mut app, row);
    assert_eq!(app.screen, Screen::PageTurns);
    tap(&mut app, layout.back());
    assert_eq!(app.screen, Screen::ReadingControls);
    assert_eq!(app.visible_setting("Page turns"), Some(row));
    reveal(&mut app, "Reading status bar");
    capture(&app, &mut frame, "display-dark.png", true);
    tap(&mut app, layout.back());
    assert_eq!(app.screen, Screen::BookTools);
    assert_eq!(app.current_position(), before);
}

#[test]
fn document_preferences_live_in_settings_and_back_keeps_their_position() {
    let fixture = Fixture::new();
    let pdf = fixture.root.join("Survey.pdf");
    std::fs::copy(crate::test_fixture("scan-reflow/vector.pdf"), &pdf).unwrap();
    for book in [&fixture.book, &pdf] {
        let mut app = reader(&fixture);
        app.open_path(book).unwrap();
        let mut preferences = vec![
            ("Reading guides", Screen::ReadingGuides),
            ("Contents settings", Screen::ContentsSettings),
            ("Chapter navigation", Screen::ChapterNavigation),
            ("Search settings", Screen::SearchSettings),
            ("Translation settings", Screen::TranslationSettings),
            ("Wikipedia settings", Screen::WikipediaSettings),
        ];
        if app.active.is_some() {
            preferences.extend([
                ("Text settings", Screen::Typography),
                ("Typography rules", Screen::TypographyRules),
                ("Page numbering", Screen::PageNumbering),
                ("Style tweaks", Screen::StyleTweaks),
            ]);
        } else {
            preferences.push(("View settings", Screen::FixedViewSettings));
        }
        for group in TopGroup::ALL {
            for item in app.top_config_items(group) {
                assert!(
                    !matches!(
                        item.action,
                        Action::SetReadingControls(_)
                            | Action::ShowFonts
                            | Action::ShowDictionaries
                            | Action::Show(Screen::OcrLanguage)
                    ),
                    "misplaced preference: {}",
                    item.title
                );
                assert!(
                    !preferences.iter().any(|(_, screen)| {
                        matches!(item.action, Action::Show(destination) if destination == *screen)
                    }),
                    "misplaced preference: {}",
                    item.title
                );
            }
        }
        app.open_reading_edge(true, 200.);
        tap_reading_control(&mut app, "Settings");
        let back = app.navigation_layout().back();
        for (label, screen) in preferences {
            assert_eq!(
                app.items()
                    .iter()
                    .filter(|item| item.title == label)
                    .count(),
                1,
                "{label}"
            );
            let row = reveal(&mut app, label);
            tap(&mut app, row);
            assert_eq!(app.screen, screen, "{label}");
            assert!(app.is_settings_child(), "{label}");
            assert!(!app.items().is_empty(), "{label}");
            if screen == Screen::Typography {
                assert!(app.items().iter().all(|item| !matches!(
                    item.action,
                    Action::ShowFonts | Action::Show(Screen::ReadingProfiles)
                )));
            }
            tap(&mut app, back);
            assert_eq!(app.screen, Screen::ReadingControls, "{label}");
            assert_eq!(app.visible_setting(label), Some(row), "{label}");
        }
    }
}

#[test]
fn mirrored_landscape_cards_and_list_share_touch_geometry() {
    let fixture = Fixture::new();
    let mut app = reader(&fixture);
    app.open_path(&fixture.book).unwrap();
    let mut frame = adopt(&mut app, ReadingViewport::LANDSCAPE, 2);
    let language = InterfaceLanguage::Arabic;
    app.controls.interface_language = language;
    app.open_book_actions();
    let layout = app.navigation_layout();
    tap_reading_control(&mut app, language.text("Navigation"));
    assert_eq!(app.screen, Screen::ReadingActions(TopGroup::Navigation));
    capture(&app, &mut frame, "navigation-arabic.png", false);
    tap(&mut app, layout.back());
    assert_eq!(app.screen, Screen::BookTools);
    app.show(Screen::ReadingControls);
    let row = reveal(&mut app, language.top_control_title("Bookmarks and notes"));
    assert_eq!(row.x, LIST_X);
    assert_eq!(row.right(), layout.width - LIST_X);
    capture(&app, &mut frame, "marks-rtl.png", false);
    press(&app, &mut frame, row, false);
    tap(&mut app, row);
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
    assert_eq!(tap_reading_control(&mut app, "More"), Change::Partial);
    let layout = app.navigation_layout();
    capture(&app, &mut frame, "book-actions-sheet.png", false);
    for (group, name) in [
        (TopGroup::Navigation, "navigation.png"),
        (TopGroup::Tools, "tools.png"),
        (TopGroup::Search, "search-tools.png"),
        (TopGroup::Library, "library-tools.png"),
    ] {
        assert_eq!(
            tap_reading_control(&mut app, group.label()),
            Change::Partial
        );
        assert_eq!(app.screen, Screen::ReadingActions(group));
        assert!(app.is_settings_child());
        capture(&app, &mut frame, name, false);
        if group == TopGroup::Navigation {
            tap_contents_item(&mut app, "Pages");
            capture(&app, &mut frame, "pages.png", false);
            tap_reading_control(&mut app, "Back");
            assert_eq!(app.screen, Screen::ReadingActions(group));
            capture(&app, &mut frame, "navigation-return.png", false);
        }
        tap(&mut app, layout.back());
        assert_eq!(app.screen, Screen::BookTools);
        assert!(app.controls_view.path.is_empty());
        assert_eq!(app.current_history_location(), origin);
    }
    assert_eq!(tap_reading_control(&mut app, "More"), Change::Partial);
    assert_eq!(tap_reading_control(&mut app, "Settings"), Change::Partial);
    assert_eq!(app.screen, Screen::ReadingControls);
    capture(&app, &mut frame, "settings.png", false);
    for (title, name) in [
        ("Reading font", "appearance.png"),
        ("Page turns", "gestures-buttons.png"),
        ("Bookmarks and notes", "selection-settings.png"),
        ("Document defaults", "settings-books.png"),
        ("Interface language", "settings-general.png"),
        ("Reading status bar", "settings-display.png"),
    ] {
        reveal(&mut app, title);
        capture(&app, &mut frame, name, false);
    }
    reveal(&mut app, "Full screen refresh");
    capture(&app, &mut frame, "refresh.png", false);
    tap(&mut app, layout.back());
    assert_eq!(app.screen, Screen::BookTools);
    capture(&app, &mut frame, "settings-return.png", false);
    assert_eq!(app.input(Input::Tap(630., 1350.)), Change::Partial);
    assert_eq!(app.screen, Screen::Book);
    assert_eq!(app.input(Input::Tap(630., 1440.)), Change::Partial);
    if app.reading_panel.is_none() {
        assert_eq!(tap_reading_control(&mut app, "Text"), Change::Partial);
    }
    capture(&app, &mut frame, "page-settings.png", false);
    assert_eq!(app.input(Input::Tap(630., 300.)), Change::Partial);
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
fn book_actions_are_scoped_to_an_open_document_and_act_on_its_current_page() {
    let fixture = Fixture::new();
    let mut app = reader(&fixture);
    app.show(Screen::ReadingControls);
    assert!(
        !app.items()
            .iter()
            .any(|row| matches!(row.action, Action::Show(Screen::ReadingActions(_))))
    );
    app.open_path(&fixture.book).unwrap();
    let location = app.current_history_location();
    let mut frame = canvas(&app, ReadingViewport::PORTRAIT);
    app.show(Screen::ReadingControls);
    assert_eq!(app.settings_window().sections[0].title, "Reading");
    assert!(!app.items().iter().any(|row| matches!(
        row.action,
        Action::Show(Screen::ReadingActions(_)) | Action::ToggleBookmark
    )));
    let back = settings_button(app.navigation_layout());
    tap(&mut app, back);
    assert_eq!(app.screen, Screen::BookTools);
    tap_reading_control(&mut app, "More");
    let navigation = app.reading_button("Navigation");
    press(&app, &mut frame, navigation, false);
    tap(&mut app, navigation);
    assert_eq!(app.screen, Screen::ReadingActions(TopGroup::Navigation));
    assert!(
        !app.items()
            .iter()
            .any(|item| matches!(item.action, Action::ToggleBookmark))
    );
    let next = app.visible_setting("Next chapter").unwrap();
    press(&app, &mut frame, next, false);
    tap_contents_item(&mut app, "Bookmark browsing");
    assert!(app.bookmark_flipping_active());
    app.open_book_actions();
    tap_reading_control(&mut app, "Navigation");
    let row = reveal(&mut app, "Bookmark browsing");
    capture(&app, &mut frame, "settings-bookmark-browsing.png", false);
    tap(&mut app, row);
    assert!(!app.bookmark_flipping_active());
    assert_eq!(app.current_history_location(), location);
}

#[test]
fn settings_lookup_pickers_return_to_their_own_preference_screen() {
    let fixture = Fixture::new();
    let mut app = reader(&fixture);
    app.show(Screen::ReadingControls);
    tap_contents_item(&mut app, "Wikipedia settings");
    app.choose_wikipedia_directory().unwrap();
    let back = settings_button(app.navigation_layout());
    tap(&mut app, back);
    assert!(app.wikipedia_folder_picker.is_none());
    assert_eq!(app.screen, Screen::WikipediaSettings);
    tap(&mut app, back);
    assert_eq!(app.screen, Screen::ReadingControls);
    tap_contents_item(&mut app, "Translation settings");
    tap_contents_item(&mut app, "Target language");
    assert!(app.translation_language_picker.is_some());
    // The top of the Settings button lies above the generic list Back target.
    app.input(Input::Tap((back.x + 10) as f32, (back.y + 10) as f32));
    assert!(app.translation_language_picker.is_none());
    assert_eq!(app.screen, Screen::TranslationSettings);
    tap(&mut app, back);
    assert_eq!(app.screen, Screen::ReadingControls);
}

#[test]
fn clear_last_night_override_keeps_the_last_display_page_reachable() {
    let fixture = Fixture::new();
    let mut app = reader(&fixture);
    app.open_path(&fixture.book).unwrap();
    let _frame = adopt(&mut app, ReadingViewport::LANDSCAPE, 2);
    app.show(Screen::ReadingControls);
    app.controls.custom_refresh_rates.set(2, true, 27).unwrap();
    let row = reveal(&mut app, "Use regular custom rates at night");
    tap(&mut app, row);
    assert!(!app.controls.custom_refresh_rates.has_night_overrides());
    assert!(!app.settings_window().items.is_empty());
    assert!(
        !app.items()
            .iter()
            .any(|item| item.title == "Use regular custom rates at night")
    );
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
    tap_reading_control(&mut app, "Settings");
    assert_eq!(app.screen, Screen::ReadingControls);
    let settings = app.visible_setting("Page turns").unwrap();
    tap(&mut app, settings);
    assert_eq!(app.screen, Screen::PageTurns);
    let back = app.navigation_layout().back();
    tap(&mut app, back);
    assert_eq!(app.screen, Screen::ReadingControls);
    assert_eq!(app.visible_setting("Page turns"), Some(settings));
    tap(&mut app, back);
    assert_eq!(app.screen, Screen::BookTools);
    assert!(app.reading_button("Settings").h >= 100);
    app.input(Input::Tap(630., 840.));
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

#[test]
fn settings_swipe_snaps_to_rows_and_back_keeps_the_exact_place() {
    let fixture = Fixture::new();
    let mut app = reader(&fixture);
    app.open_path(&fixture.book).unwrap();
    let start = app.current_history_location();
    app.show(Screen::ReadingControls);
    let layout = app.navigation_layout();
    let mut frame = canvas(&app, ReadingViewport::PORTRAIT);
    let swipe = |app: &mut Reader, dy| {
        assert_eq!(
            app.swipe(
                Input::Swipe {
                    dx: 0.,
                    dy,
                    start_y: 800.
                },
                620.
            ),
            Change::Partial
        );
    };
    swipe(&mut app, -125.);
    let snapped = app.settings_window();
    assert_eq!(snapped.first, 1);
    assert_eq!(snapped.items[0].title, "Reading gestures");
    tap(&mut app, snapped.rows[0]);
    assert_eq!(app.screen, Screen::Gestures);
    tap(&mut app, layout.back());
    assert_eq!(app.screen, Screen::ReadingControls);
    assert_eq!(app.settings_window().first, 1);
    swipe(&mut app, -840.);
    assert_eq!(app.settings_window().first, 8);
    capture(&app, &mut frame, "controls-scroll.png", false);
    swipe(&mut app, 1000.);
    assert_eq!(app.settings_window().first, 0);
    assert_eq!(app.current_history_location(), start);
}

#[test]
fn full_width_section_cards_fit_every_scroll_position() {
    let fixture = Fixture::new();
    let mut app = reader(&fixture);
    app.open_path(&fixture.book).unwrap();
    app.controls.large_toolbar = true;
    for (viewport, language) in [
        (ReadingViewport::PORTRAIT, InterfaceLanguage::English),
        (ReadingViewport::LANDSCAPE, InterfaceLanguage::Arabic),
    ] {
        let mut frame = adopt(&mut app, viewport, 2);
        app.controls.interface_language = language;
        app.show(Screen::ReadingControls);
        let layout = app.navigation_layout();
        let items = app.items();
        for index in 0..items.len() {
            app.reveal_setting(index, items.len());
            let window = app.settings_window();
            assert!(window.first <= index);
            assert!(index < window.first + window.items.len());
            assert_eq!(window.items.len(), window.rows.len());
            let mut top = layout.back().bottom();
            let mut next = 0;
            for section in &window.sections {
                assert_eq!(section.card.x, LIST_X);
                assert_eq!(section.card.right(), layout.width - LIST_X);
                assert!(top <= section.heading.y);
                assert!(section.heading.bottom() <= section.card.y);
                assert_eq!(section.rows.start, next);
                for row in section.rows.clone() {
                    let rect = window.rows[row];
                    assert_eq!(rect.x, section.card.x);
                    assert_eq!(rect.w, section.card.w);
                    assert!((100..=HOME_ROW_H).contains(&rect.h));
                    assert_eq!(
                        rect.y,
                        section.card.y + rect.h * (row - section.rows.start) as i32
                    );
                }
                next = section.rows.end;
                assert_eq!(section.card.bottom(), window.rows[next - 1].bottom());
                top = section.card.bottom();
            }
            assert_eq!(next, window.items.len());
            assert!(top <= layout.height);
        }
        let first = reveal(&mut app, language.top_control_title("Full screen refresh"));
        press(&app, &mut frame, first, false);
        assert!(
            items
                .iter()
                .all(|item| !matches!(item.title.as_str(), "Front light" | "Warmth"))
        );
        assert!(
            app.settings_window()
                .sections
                .iter()
                .any(|s| s.title == Branch::Refresh.label(language))
        );
        if language == InterfaceLanguage::Arabic {
            capture(&app, &mut frame, "display-rtl-large.png", false);
        }
    }
}

#[test]
fn menu_search_reveals_rows_and_branches_in_their_sections_without_invoking_them() {
    let fixture = Fixture::new();
    let mut app = reader(&fixture);
    app.open_path(&fixture.book).unwrap();
    app.show(Screen::ReadingControls);
    let original = app.controls.custom_refresh_rates;
    for (branch, category) in [
        (Branch::Input, Category::Reading),
        (Branch::Selection, Category::Marks),
        (Branch::Books, Category::Books),
        (Branch::Refresh, Category::Display),
    ] {
        assert!(app.focus_setting_branch(branch));
        assert_eq!(app.screen, Screen::ReadingControls);
        let window = app.settings_window();
        let ordinal = app.controls_view.focus.unwrap();
        let focused = &window.items[ordinal - window.first];
        assert_eq!(Category::category(focused, &app.controls), category);
        assert_eq!(
            menu_tree::branch(TopGroup::Settings, &focused.action, &app.controls),
            Some(branch)
        );
    }
    let name = "Custom 3 night interval";
    let target = app
        .items()
        .into_iter()
        .find(|item| item.title == name)
        .unwrap();
    assert!(app.focus_setting(&target.action, name));
    assert!(app.visible_setting(name).is_some());
    assert!(app.controls.custom_refresh_rates == original);
    let marks = reveal(&mut app, "Bookmarks and notes");
    tap(&mut app, marks);
    assert!(app.controls_view.focus.is_none());
    let back = app.navigation_layout().back();
    tap(&mut app, back);
    let items = app.items();
    let index = items
        .iter()
        .position(|item| item.title == "Bookmarks and notes")
        .unwrap();
    assert_eq!(items[index + 1].title, "Highlight style");
    app.controls.interface_language = InterfaceLanguage::Vietnamese;
    assert!(app.focus_setting(&Action::Show(Screen::PageTurns), "Page turns"));
    let focused = app.controls_view.focus;
    assert!(
        app.visible_setting(
            app.controls
                .interface_language
                .top_control_title("Page turns")
        )
        .is_some()
    );
    assert!(!app.focus_setting(&Action::OpenQuickstart, "Missing"));
    assert_eq!(app.controls_view.focus, focused);
}

#[test]
fn launcher_owned_rotation_keeps_its_category_in_all_languages() {
    let fixture = Fixture::new();
    let mut app = reader(&fixture);
    let settings = fixture.root.join("launcher-settings.txt");
    std::fs::write(&settings, "rotation=upside-down\nauto_rotation=off\n").unwrap();
    app.system_theme = Some(crate::app::SystemTheme::new(settings));
    for language in [
        InterfaceLanguage::English,
        InterfaceLanguage::Spanish,
        InterfaceLanguage::Catalan,
        InterfaceLanguage::Vietnamese,
        InterfaceLanguage::Arabic,
        InterfaceLanguage::Japanese,
    ] {
        app.controls.interface_language = language;
        app.show(Screen::ReadingControls);
        let items = app.top_config_items(TopGroup::Settings);
        for (label, category) in [
            ("System rotation", Category::Display),
            ("Auto rotation", Category::Display),
            ("Reader version", Category::General),
        ] {
            let original = if category == Category::Display {
                language.quick_display_text(label)
            } else {
                label.to_owned()
            };
            let title = language.top_control_title(&original);
            let item = items.iter().find(|row| row.title == title).unwrap();
            assert_eq!(app.settings_category(item), category.label(language));
            assert!(app.focus_setting(&item.action, &item.title));
            assert!(app.visible_setting(&item.title).is_some());
        }
    }
}

#[test]
fn nested_lists_and_back_return_to_the_same_full_width_scrolled_row() {
    let fixture = Fixture::new();
    let mut app = reader(&fixture);
    app.open_path(&fixture.book).unwrap();
    let origin = app.current_history_location();
    let layout = app.navigation_layout();
    let mut frame = canvas(&app, ReadingViewport::PORTRAIT);
    app.show(Screen::ReadingControls);
    tap_contents_item(&mut app, "Page turns");
    assert!(app.is_settings_child());
    capture(&app, &mut frame, "settings-page-turns.png", false);
    let first = app.visible_setting("With taps").unwrap();
    assert_eq!(first.x, LIST_X);
    assert_eq!(first.right(), layout.width - LIST_X);
    press(&app, &mut frame, first, false);
    tap_contents_item(&mut app, "Tap zones");
    assert_eq!(app.screen, Screen::PageTurnZones);
    assert!(app.is_settings_child());
    tap(&mut app, layout.back());
    assert_eq!(app.screen, Screen::PageTurns);
    assert_eq!(app.visible_setting("With taps"), Some(first));
    tap(&mut app, layout.back());
    assert_eq!(app.screen, Screen::ReadingControls);

    tap_contents_item(&mut app, "Reading gestures");
    capture(&app, &mut frame, "settings-gestures.png", false);
    assert_eq!(app.screen, Screen::Gestures);
    assert_eq!(
        app.input(Input::Swipe {
            dx: 0.,
            dy: -120.,
            start_y: 650.
        }),
        Change::Partial
    );
    let interval = app.visible_setting("Keyboard tap interval").unwrap();
    assert_eq!(interval, app.settings_window().rows[0]);
    tap(&mut app, interval);
    assert!(matches!(app.screen, Screen::NumberingValue(_)));
    assert!(!app.is_settings_child());
    tap(&mut app, layout.back());
    assert_eq!(app.screen, Screen::Gestures);
    assert_eq!(app.visible_setting("Keyboard tap interval"), Some(interval));

    tap(&mut app, layout.back());
    assert_eq!(app.screen, Screen::ReadingControls);
    let display = reveal(&mut app, "Reading status bar");
    press(&app, &mut frame, display, false);
    tap(&mut app, display);
    assert_eq!(app.screen, Screen::FooterSettings);
    tap(&mut app, layout.back());
    assert_eq!(app.visible_setting("Reading status bar"), Some(display));
    assert_eq!(app.current_history_location(), origin);
    app.show(Screen::Book);
    app.show(Screen::Gestures);
    assert!(!app.is_settings_child());
    assert_eq!(app.list_geometry().row(0).x, LIST_X);
}

#[test]
fn landscape_nested_settings_use_full_width_in_either_reading_direction() {
    let fixture = Fixture::new();
    let mut app = reader(&fixture);
    app.open_path(&fixture.book).unwrap();
    let mut frame = adopt(&mut app, ReadingViewport::LANDSCAPE, 1);
    app.show(Screen::ReadingControls);
    tap_contents_item(&mut app, "Reading gestures");
    let layout = app.navigation_layout();
    assert!(app.is_settings_child());
    capture(&app, &mut frame, "settings-gestures-landscape.png", false);
    let first = app.settings_window().rows[0];
    assert_eq!(first.x, LIST_X);
    assert_eq!(first.right(), layout.width - LIST_X);
    tap(&mut app, layout.back());
    let marks = reveal(&mut app, "Bookmarks and notes");
    tap(&mut app, marks);
    app.controls.interface_language = InterfaceLanguage::Arabic;
    let rtl = app.navigation_layout();
    let first = app.settings_window().rows[0];
    assert_eq!(first.x, LIST_X);
    assert_eq!(first.right(), rtl.width - LIST_X);
    press(&app, &mut frame, first, false);
    capture(&app, &mut frame, "settings-bookmarks-rtl.png", false);
    tap(&mut app, rtl.back());
    assert_eq!(app.screen, Screen::ReadingControls);
    assert!(!app.is_settings_child());
}
