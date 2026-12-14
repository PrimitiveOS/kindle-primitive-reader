use super::*;
use crate::BaseStylesheet;
use crate::app::tests::{Fixture, capture_test_screen};

fn tap(app: &mut Reader, label: &str) {
    let rect = app.reading_button(label);
    assert!(rect.w >= 100 && rect.h >= 100, "{label}: {rect:?}");
    assert_eq!(
        app.input(Input::Tap(
            (rect.x + rect.w / 2) as f32,
            (rect.y + rect.h / 2) as f32
        )),
        Change::Partial
    );
}

fn open_stylesheet_row(app: &mut Reader) {
    app.open_reading_edge(false, WIDTH as f32 / 2.);
    if app.reading_panel != Some(BarPanel::TextRendering) {
        tap(app, "Rendering");
    }
    let rect = app.reading_button("Auto");
    assert!(rect.w >= 100 && rect.h >= 100, "{rect:?}");
}

fn settings(app: &Reader) -> crate::Settings {
    app.active.as_ref().unwrap().reading.config.settings
}

#[test]
fn base_stylesheet_choices_apply_and_persist_for_each_book() {
    let fixture = Fixture::new();
    let fonts = vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")];
    let mut app = Reader::open(&fixture.root, &fixture.state, fonts.clone()).unwrap();
    app.open_path(&fixture.book).unwrap();

    assert_eq!(settings(&app).base_stylesheet, BaseStylesheet::Auto);
    assert_eq!(
        app.library
            .state(app.active.as_ref().unwrap().id)
            .unwrap()
            .preferences
            .base_stylesheet,
        None
    );

    for (label, stylesheet) in [
        ("None", BaseStylesheet::None),
        ("Traditional", BaseStylesheet::Traditional),
        ("HTML", BaseStylesheet::HtmlStandard),
        ("Auto", BaseStylesheet::Auto),
        ("CHM", BaseStylesheet::LegacyChm),
        ("CR3", BaseStylesheet::LegacyCr3),
        ("DOC", BaseStylesheet::LegacyDoc),
        ("Dict", BaseStylesheet::LegacyDictionary),
        ("HTM", BaseStylesheet::LegacyHtml),
        ("RTF", BaseStylesheet::LegacyRtf),
        ("TXT", BaseStylesheet::LegacyTxt),
    ] {
        open_stylesheet_row(&mut app);
        if settings(&app).base_stylesheet != stylesheet {
            tap(&mut app, label);
        }
        assert_eq!(settings(&app).base_stylesheet, stylesheet);
        let id = app.active.as_ref().unwrap().id;
        assert_eq!(
            app.library.state(id).unwrap().preferences.base_stylesheet,
            Some(stylesheet)
        );
        app.save().unwrap();

        let mut reopened = Reader::open(&fixture.root, &fixture.state, fonts.clone()).unwrap();
        reopened.open_path(&fixture.book).unwrap();
        assert_eq!(settings(&reopened).base_stylesheet, stylesheet);
        app = reopened;
    }

    open_stylesheet_row(&mut app);
    capture_test_screen(&app, &fonts, "READER_BASE_STYLESHEET_SCREENSHOT", false);
    app.controls.night_pages = true;
    capture_test_screen(&app, &fonts, "READER_BASE_STYLESHEET_DARK_SCREENSHOT", true);
}

#[test]
fn fictionbook_compatibility_styles_render_in_light_and_dark_simulator() {
    let fixture = Fixture::new();
    let book = fixture.root.join("Between Tides.fb2");
    std::fs::write(
        &book,
        include_bytes!("../../tests/fixtures/fictionbook-styles.fb2"),
    )
    .unwrap();
    let fonts = vec![
        crate::test_fixture("fonts/NotoSans-Regular.ttf"),
        crate::test_fixture("fonts/NotoSans-Bold.ttf"),
    ];
    let mut app = Reader::open(&fixture.root, &fixture.state, fonts.clone()).unwrap();
    app.open_path(&book).unwrap();
    assert_eq!(settings(&app).base_stylesheet, BaseStylesheet::Auto);
    capture_test_screen(&app, &fonts, "READER_FB2_STYLE_LIGHT_SCREENSHOT", false);
    app.controls.night_pages = true;
    capture_test_screen(&app, &fonts, "READER_FB2_STYLE_DARK_SCREENSHOT", true);
}

#[test]
fn legacy_compatibility_style_renders_in_light_and_dark_simulator() {
    let fixture = Fixture::new();
    let fonts = vec![
        crate::test_fixture("fonts/NotoSans-Regular.ttf"),
        crate::test_fixture("fonts/NotoSans-Bold.ttf"),
    ];
    let mut app = Reader::open(&fixture.root, &fixture.state, fonts.clone()).unwrap();
    app.open_path(&fixture.book).unwrap();
    open_stylesheet_row(&mut app);
    tap(&mut app, "HTM");
    assert_eq!(settings(&app).base_stylesheet, BaseStylesheet::LegacyHtml);
    app.reading_panel = None;
    app.reading_bottom = false;
    capture_test_screen(&app, &fonts, "READER_LEGACY_STYLE_LIGHT_SCREENSHOT", false);
    app.controls.night_pages = true;
    capture_test_screen(&app, &fonts, "READER_LEGACY_STYLE_DARK_SCREENSHOT", true);
}

#[test]
fn legacy_styles_render_the_shared_comparison_fixture_in_the_simulator() {
    let fixture = Fixture::new();
    let path = fixture.root.join("Legacy style comparison.html");
    std::fs::write(
        &path,
        include_str!("../../tests/fixtures/legacy-styles-parity.html"),
    )
    .unwrap();
    let fonts = vec![
        crate::test_fixture("fonts/NotoSans-Regular.ttf"),
        crate::test_fixture("fonts/NotoSans-Bold.ttf"),
    ];
    let mut app = Reader::open(&fixture.root, &fixture.state, fonts.clone()).unwrap();
    app.open_path(&path).unwrap();

    for (name, stylesheet) in [
        ("CHM", BaseStylesheet::LegacyChm),
        ("CR3", BaseStylesheet::LegacyCr3),
        ("DOC", BaseStylesheet::LegacyDoc),
        ("DICTIONARY", BaseStylesheet::LegacyDictionary),
        ("HTM", BaseStylesheet::LegacyHtml),
        ("RTF", BaseStylesheet::LegacyRtf),
        ("TXT", BaseStylesheet::LegacyTxt),
    ] {
        let settings = app.active.as_ref().unwrap().reading.config.settings;
        app.activate(Action::Text(Settings {
            base_stylesheet: stylesheet,
            ..settings
        }))
        .unwrap();
        assert_eq!(
            app.active
                .as_ref()
                .unwrap()
                .reading
                .config
                .settings
                .base_stylesheet,
            stylesheet
        );
        app.reading_panel = None;
        app.reading_bottom = false;
        if app.active.as_ref().unwrap().reading.page > 0 {
            app.input(Input::PageBack);
            for _ in 0..4 {
                if app.active.as_ref().unwrap().reading.page == 0 {
                    break;
                }
                if let Some(deadline) = app.deadline() {
                    app.tick(deadline + std::time::Duration::from_secs(1));
                }
            }
        }
        assert_eq!(app.active.as_ref().unwrap().reading.page, 0);
        let capture = format!("READER_LEGACY_STYLE_{name}_SCREENSHOT");
        capture_test_screen(&app, &fonts, &capture, false);

        let first_page = app.active.as_ref().unwrap().reading.page;
        app.input(Input::PageForward);
        for _ in 0..4 {
            if app.active.as_ref().unwrap().reading.page > first_page {
                break;
            }
            if let Some(deadline) = app.deadline() {
                app.tick(deadline + std::time::Duration::from_secs(1));
            }
        }
        let second_page = app.active.as_ref().unwrap().reading.page;
        if second_page > first_page {
            let capture = format!("READER_LEGACY_STYLE_{name}_PAGE_2_SCREENSHOT");
            capture_test_screen(&app, &fonts, &capture, false);
        }
    }
}
