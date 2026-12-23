use super::font_defaults::Role;
use super::*;
use crate::app::tests::Fixture;
use primitive_app::App;
use std::fs;

fn fonts_dir(fixture: &Fixture) -> PathBuf {
    let dir = fixture.root.join("fonts");
    fs::create_dir_all(&dir).unwrap();
    fs::copy(
        crate::test_fixture("fonts/NotoSans-Regular.ttf"),
        dir.join("NotoSans-Regular.ttf"),
    )
    .unwrap();
    fs::copy(
        crate::test_fixture("fonts/NotoSans-Bold.ttf"),
        dir.join("NotoSans-Bold.ttf"),
    )
    .unwrap();
    dir
}

fn font_parity_fixture(
    selected_default: &str,
    fallback_adjust: bool,
    monospace_scaling: u8,
) -> (Fixture, Reader) {
    let fixture = Fixture::new();
    fs::write(
        &fixture.book,
        include_bytes!("../../tests/fixtures/font-role-parity.epub"),
    )
    .unwrap();
    let fonts = fixture.root.join("fonts");
    fs::create_dir_all(&fonts).unwrap();
    for name in [
        "NotoSans-Regular.ttf",
        "NotoSansArabic-Regular.ttf",
        "NotoSerif-Regular.ttf",
        "DroidSansMono.ttf",
        "HarborPairTest-Regular.ttf",
    ] {
        fs::copy(
            crate::test_fixture(&format!("fonts/{name}")),
            fonts.join(name),
        )
        .unwrap();
    }
    fs::write(
        fixture.root.join("font-defaults.json"),
        serde_json::to_vec(&serde_json::json!({
            "files": {
                "default": selected_default,
                "serif": selected_default,
                "monospace": "DroidSansMono.ttf"
            },
            "fallback_size_adjust": fallback_adjust,
            "monospace_scaling": monospace_scaling
        }))
        .unwrap(),
    )
    .unwrap();
    fs::write(
        fixture.root.join("fallback-font.json"),
        serde_json::to_vec(&Some("NotoSansArabic-Regular.ttf")).unwrap(),
    )
    .unwrap();

    // The canvas only needs a UI font. Reader loads the selected default,
    // fallback and generic monospace role from this fixture's fonts directory.
    let canvas_fonts = vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")];
    let mut app = Reader::open(&fixture.root, &fixture.state, canvas_fonts).unwrap();
    app.open_path(&fixture.book).unwrap();
    (fixture, app)
}

fn capture_font_parity(app: &Reader, name: &str) -> Vec<u8> {
    let paths = [crate::test_fixture("fonts/NotoSans-Regular.ttf")]
        .iter()
        .map(|path| path.display().to_string())
        .collect::<Vec<_>>();
    let mut canvas = Canvas::new(WIDTH, HEIGHT, &paths).unwrap();
    let pixels = primitive_app::frame(app, &mut canvas, false);
    if let Some(directory) = std::env::var_os("READER_FONT_PARITY_OUTPUT_DIR") {
        let directory = PathBuf::from(directory);
        fs::create_dir_all(&directory).unwrap();
        primitive_app::write_png(&directory.join(name), WIDTH, HEIGHT, &pixels).unwrap();
    }
    pixels
}

fn canonical(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap()
}

#[test]
fn the_default_font_leads_books_without_their_own_font_and_survives_reopening() {
    let fixture = Fixture::new();
    let dir = fonts_dir(&fixture);
    fs::copy(
        crate::test_fixture("fonts/DroidSansMono.ttf"),
        dir.join("DroidSansMono.ttf"),
    )
    .unwrap();
    let mut app = fixture.app();
    app.open_path(&fixture.book).unwrap();
    let names = crate::reading_fonts::available(&dir).unwrap();
    let first = names[0].clone();

    app.activate(Action::CycleFontRole(Role::Default)).unwrap();
    assert_eq!(app.font_defaults.get(Role::Default), Some(first.as_str()));
    assert_eq!(
        canonical(&app.fonts_for(None).unwrap()[0]),
        canonical(&dir.join(&first))
    );

    app.save().unwrap();
    let fonts = vec![crate::test_fixture("fonts/Silkscreen-Regular.ttf")];
    let mut reopened = Reader::open(&fixture.root, &fixture.state, fonts).unwrap();
    reopened.open_path(&fixture.book).unwrap();
    assert_eq!(
        reopened.font_defaults.get(Role::Default),
        Some(first.as_str())
    );
    assert_eq!(
        canonical(&reopened.fonts_for(None).unwrap()[0]),
        canonical(&dir.join(&first))
    );
}

#[test]
fn a_monospace_choice_becomes_an_engine_role_and_cycles_back_to_off() {
    let fixture = Fixture::new();
    let dir = fonts_dir(&fixture);
    fs::copy(
        crate::test_fixture("fonts/DroidSansMono.ttf"),
        dir.join("DroidSansMono.ttf"),
    )
    .unwrap();
    let mut app = fixture.app();
    app.open_path(&fixture.book).unwrap();
    assert_eq!(
        crate::reading_fonts::available_monospace(&dir).unwrap(),
        ["DroidSansMono.ttf"]
    );
    assert!(app.font_roles().is_empty());

    app.activate(Action::CycleFontRole(Role::Monospace))
        .unwrap();
    let chosen = app.font_defaults.get(Role::Monospace).unwrap().to_owned();
    let roles = app.font_roles();
    let [(generic, path)] = roles.entries() else {
        panic!("one monospace role, not {:?}", roles.entries());
    };
    assert_eq!(*generic, parley::GenericFamily::Monospace);
    assert_eq!(canonical(path), canonical(&dir.join(&chosen)));

    // One step per font, then Off again.
    let monospace_faces = crate::reading_fonts::available_monospace(&dir).unwrap();
    assert_eq!(monospace_faces, ["DroidSansMono.ttf"]);
    for _ in 0..monospace_faces.len() {
        app.activate(Action::CycleFontRole(Role::Monospace))
            .unwrap();
    }
    assert_eq!(app.font_defaults.get(Role::Monospace), None);
    assert!(app.font_roles().is_empty());
}

#[test]
fn fallback_size_adjustment_and_monospace_scale_persist_and_relayout() {
    let fixture = Fixture::new();
    let dir = fonts_dir(&fixture);
    let mut app = fixture.app();
    app.open_path(&fixture.book).unwrap();

    assert!(app.font_defaults.fallback_size_adjust());
    assert_eq!(app.font_defaults.monospace_scaling(), 100);
    app.activate(Action::ToggleFallbackFontSizeAdjust).unwrap();
    app.set_monospace_scaling(73).unwrap();
    assert!(!app.font_defaults.fallback_size_adjust());
    assert_eq!(app.font_defaults.monospace_scaling(), 73);

    let roles = app.font_roles();
    assert!(!roles.size_adjustments().adjust_fallback_sizes);
    assert_eq!(roles.size_adjustments().monospace_scaling_percent, 73);

    let fonts = vec![crate::test_fixture("fonts/Silkscreen-Regular.ttf")];
    let reopened = Reader::open(&fixture.root, &fixture.state, fonts).unwrap();
    assert!(!reopened.font_defaults.fallback_size_adjust());
    assert_eq!(reopened.font_defaults.monospace_scaling(), 73);
    assert_eq!(dir, reopened.fonts_directory);
}

#[test]
fn additional_fallback_fonts_keep_priority_and_can_be_paused() {
    let fixture = Fixture::new();
    let dir = fonts_dir(&fixture);
    let mut app = fixture.app();
    app.open_path(&fixture.book).unwrap();
    let names = crate::reading_fonts::available(&dir).unwrap();
    assert_eq!(names.len(), 2);

    // The order selected by the user is the order passed to the shaping stack.
    app.toggle_additional_fallback_font(&names[1]).unwrap();
    app.toggle_additional_fallback_font(&names[0]).unwrap();
    let fonts = app.fonts_for(None).unwrap();
    assert_eq!(canonical(&fonts[1]), canonical(&dir.join(&names[1])));
    assert_eq!(canonical(&fonts[2]), canonical(&dir.join(&names[0])));
    assert_eq!(
        app.font_defaults.additional_fallbacks(),
        [names[1].as_str(), names[0].as_str()]
    );

    app.toggle_additional_fallbacks().unwrap();
    assert_eq!(
        app.fonts_for(None).unwrap(),
        app.fonts.clone(),
        "pausing the stack leaves the saved priority intact"
    );
    app.save().unwrap();

    let fonts = vec![crate::test_fixture("fonts/Silkscreen-Regular.ttf")];
    let mut reopened = Reader::open(&fixture.root, &fixture.state, fonts).unwrap();
    assert!(!reopened.font_defaults.additional_fallbacks_enabled());
    assert_eq!(
        reopened.font_defaults.additional_fallbacks(),
        [names[1].as_str(), names[0].as_str()]
    );
    reopened.toggle_additional_fallbacks().unwrap();
    assert_eq!(
        reopened.fonts_for(None).unwrap()[1..3]
            .iter()
            .map(|path| canonical(path))
            .collect::<Vec<_>>(),
        [
            canonical(&dir.join(&names[1])),
            canonical(&dir.join(&names[0]))
        ]
    );
}

#[test]
fn font_menu_preferences_and_publisher_name_toggle_persist() {
    let fixture = Fixture::new();
    let dir = fonts_dir(&fixture);
    let mut app = fixture.app();
    app.open_path(&fixture.book).unwrap();
    let names = crate::reading_fonts::available(&dir).unwrap();
    app.remember_font(&names[1]).unwrap();
    app.toggle_font_menu_sort_by_recent().unwrap();
    app.toggle_font_menu_use_font_face().unwrap();
    app.toggle_ignore_publisher_font_names().unwrap();

    assert_eq!(app.available_fonts.first(), Some(&names[1]));
    assert!(app.font_defaults.font_menu_sort_by_recent());
    assert!(!app.font_defaults.font_menu_use_font_face());
    assert!(app.font_defaults.ignore_publisher_font_names());
    assert!(app.font_roles().ignore_publisher_font_names());

    let fonts = vec![crate::test_fixture("fonts/Silkscreen-Regular.ttf")];
    let reopened = Reader::open(&fixture.root, &fixture.state, fonts).unwrap();
    assert!(reopened.font_defaults.font_menu_sort_by_recent());
    assert!(!reopened.font_defaults.font_menu_use_font_face());
    assert!(reopened.font_defaults.ignore_publisher_font_names());
}

#[test]
fn same_page_font_size_adjustment_monospace_scale_and_ttc_faces_are_rendered() {
    let mut font_role_pages = Vec::new();
    for (font, adjust, scale, screenshot) in [
        (
            "HarborPairTest-Regular.ttf",
            true,
            83,
            "fallback-adjusted-mono-83.png",
        ),
        (
            "HarborPairTest-Regular.ttf",
            false,
            83,
            "fallback-unadjusted-mono-83.png",
        ),
        (
            "HarborPairTest-Regular.ttf",
            true,
            100,
            "fallback-adjusted-mono-100.png",
        ),
    ] {
        let (_fixture, app) = font_parity_fixture(font, adjust, scale);
        assert_eq!(
            app.font_roles().size_adjustments(),
            parley::FontSizeAdjustments {
                adjust_fallback_sizes: adjust,
                monospace_scaling_percent: scale,
            }
        );
        assert!(
            app.fonts_for(None)
                .unwrap()
                .iter()
                .any(|path| path.ends_with("NotoSansArabic-Regular.ttf"))
        );
        let active = &app.active.as_ref().unwrap().reading;
        assert_eq!(
            active.config.effective_settings().font_size_adjustments,
            parley::FontSizeAdjustments {
                adjust_fallback_sizes: adjust,
                monospace_scaling_percent: scale,
            }
        );
        assert!(
            active
                .config
                .font_roles
                .entries()
                .iter()
                .any(|(role, path)| {
                    *role == parley::GenericFamily::Monospace && path.ends_with("DroidSansMono.ttf")
                })
        );
        font_role_pages.push(capture_font_parity(&app, screenshot));
    }
    assert!(
        font_role_pages[0] != font_role_pages[1],
        "fallback x-height adjustment must change the fallback glyph runs"
    );
    assert!(
        font_role_pages[0] != font_role_pages[2],
        "monospace scaling must change the fixed-pitch runs"
    );

    let fixture = Fixture::new();
    fs::write(
        &fixture.book,
        include_bytes!("../../tests/fixtures/font-role-parity.epub"),
    )
    .unwrap();
    let fonts = fixture.root.join("fonts");
    fs::create_dir_all(&fonts).unwrap();
    let regular = fs::read(crate::test_fixture("fonts/NotoSerif-Regular.ttf")).unwrap();
    let bold = fs::read(crate::test_fixture("fonts/NotoSans-Regular.ttf")).unwrap();
    fs::write(
        fonts.join("Comparison.ttc"),
        crate::reading_fonts::test_collection(&[regular, bold]),
    )
    .unwrap();
    fs::copy(
        crate::test_fixture("fonts/NotoSansArabic-Regular.ttf"),
        fonts.join("NotoSansArabic-Regular.ttf"),
    )
    .unwrap();
    fs::copy(
        crate::test_fixture("fonts/DroidSansMono.ttf"),
        fonts.join("DroidSansMono.ttf"),
    )
    .unwrap();
    let mut ttc_pages = Vec::new();
    for (face, screenshot) in [
        (0, "selected-ttc-face-0.png"),
        (1, "selected-ttc-face-1.png"),
    ] {
        fs::write(
            fixture.root.join("font-defaults.json"),
            serde_json::to_vec(&serde_json::json!({
                "files": {
                    "default": format!("Comparison.ttc#face={face}"),
                    "serif": format!("Comparison.ttc#face={face}"),
                    "monospace": "DroidSansMono.ttf"
                },
                "fallback_size_adjust": true,
                "monospace_scaling": 83
            }))
            .unwrap(),
        )
        .unwrap();
        fs::write(
            fixture.root.join("fallback-font.json"),
            serde_json::to_vec(&Some("NotoSansArabic-Regular.ttf")).unwrap(),
        )
        .unwrap();
        let canvas_fonts = vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")];
        let mut app = Reader::open(&fixture.root, &fixture.state, canvas_fonts).unwrap();
        app.open_path(&fixture.book).unwrap();
        let selected = format!("Comparison.ttc#face={face}");
        assert_eq!(
            app.font_defaults.get(Role::Default),
            Some(selected.as_str())
        );
        assert!(app.active.as_ref().unwrap().reading.config.fonts[0].ends_with("Comparison.ttc"));
        ttc_pages.push(capture_font_parity(&app, screenshot));
    }
    assert!(
        ttc_pages[0] != ttc_pages[1],
        "selected TTC face must change the reading page"
    );
}

#[test]
fn newly_installed_fonts_come_first_marked_new_and_history_can_be_cleared() {
    let fixture = Fixture::new();
    let dir = fonts_dir(&fixture);
    let mut app = fixture.app();
    app.refresh_reading_font_choices().unwrap();
    // The first run knows no earlier list, so nothing is new.
    assert!(app.new_fonts.as_ref().unwrap().is_empty());

    fs::copy(
        crate::test_fixture("fonts/Silkscreen-Regular.ttf"),
        dir.join("Silkscreen-Regular.ttf"),
    )
    .unwrap();
    let mut reopened = Reader::open(&fixture.root, &fixture.state, Vec::new()).unwrap();
    reopened.refresh_reading_font_choices().unwrap();
    assert_eq!(
        reopened.available_fonts.first().map(String::as_str),
        Some("Silkscreen-Regular.ttf")
    );
    assert!(
        reopened
            .reading_font_rows()
            .iter()
            .any(|item| item.title.ends_with(" · New"))
    );

    let names = crate::reading_fonts::available(&dir).unwrap();
    reopened.remember_font(&names[1]).unwrap();
    reopened.toggle_font_menu_sort_by_recent().unwrap();
    assert!(!reopened.font_defaults.recent().is_empty());
    reopened.activate(Action::ClearRecentFonts).unwrap();
    assert!(reopened.font_defaults.recent().is_empty());
    assert_eq!(
        reopened.notice.as_deref(),
        Some("Recently selected fonts cleared")
    );
}

#[test]
fn font_family_fonts_can_be_set_for_one_book_like_koreader() {
    let fixture = Fixture::new();
    let dir = fonts_dir(&fixture);
    let mut app = fixture.app();
    app.open_path(&fixture.book).unwrap();
    let id = app.open_book_id().unwrap();
    let names = crate::reading_fonts::available(&dir).unwrap();
    // Default, then each font, then off for this book, then default again.
    app.activate(Action::CycleBookFontRole(Role::Serif))
        .unwrap();
    assert_eq!(
        app.library
            .state(id)
            .unwrap()
            .font_family_fonts
            .get("serif"),
        Some(&Some(names[0].clone()))
    );
    assert_eq!(
        app.notice.as_deref(),
        Some("Font family font set for this book only.")
    );
    // The Reader-wide role is unchanged.
    assert_eq!(app.font_defaults.get(Role::Serif), None);
    for _ in 1..names.len() {
        app.activate(Action::CycleBookFontRole(Role::Serif))
            .unwrap();
    }
    app.activate(Action::CycleBookFontRole(Role::Serif))
        .unwrap();
    assert_eq!(
        app.library
            .state(id)
            .unwrap()
            .font_family_fonts
            .get("serif"),
        Some(&None)
    );
    app.activate(Action::CycleBookFontRole(Role::Serif))
        .unwrap();
    assert!(app.library.state(id).unwrap().font_family_fonts.is_empty());
}
