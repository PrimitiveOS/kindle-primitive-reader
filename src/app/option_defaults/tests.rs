use super::*;
use crate::app::{BarPanel, Screen};
use primitive_app::App;
use primitive_ui::SheetAction;
use std::fs;

fn center(rect: Rect) -> (f32, f32) {
    ((rect.x + rect.w / 2) as f32, (rect.y + rect.h / 2) as f32)
}

fn open_panel(app: &mut Reader, screen: Screen, panel: BarPanel) {
    app.show(screen);
    app.reading_top = true;
    app.reading_bottom = true;
    app.top_group = None;
    app.reading_panel = Some(panel);
}

/// The held value of an option that is not its default, and its title.
fn other_value(app: &Reader, option: &str) -> (Rect, String) {
    let bars = app.reading_bars();
    bars.value_holds
        .iter()
        .find(|(rect, prompt)| prompt.option == option && !bars.default_marks.contains(rect))
        .map(|(rect, prompt)| (*rect, prompt.value.clone()))
        .unwrap_or_else(|| panic!("no other {option} value"))
}

fn confirm_default(app: &mut Reader) {
    let language = app.controls.interface_language;
    let prompt = app.option_default_prompt.clone().expect("default prompt");
    let body = Reader::option_default_body(language, &prompt);
    let confirm = Reader::option_default_sheet(language, &body).button(SheetAction::Confirm);
    let (x, y) = center(confirm);
    assert_eq!(app.input(Input::Tap(x, y)), Change::Partial);
    assert!(app.option_default_prompt.is_none());
}

#[test]
fn holding_a_value_sets_the_new_book_default_and_frames_it_like_koreader() {
    let fixture = crate::app::tests::Fixture::new();
    let fonts = vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")];
    let mut app = Reader::open(&fixture.root, &fixture.state, fonts).unwrap();
    app.open_path(&fixture.book).unwrap();
    open_panel(&mut app, Screen::BookTools, BarPanel::TextLayout);
    let spacing = app
        .active
        .as_ref()
        .unwrap()
        .reading
        .config
        .settings
        .effective_line_spacing_percent();

    // A new book's line spacing is the device default: one Line spacing value is framed.
    let bars = app.reading_bars();
    let framed = bars
        .value_holds
        .iter()
        .filter(|(rect, prompt)| {
            prompt.option == "Line spacing" && bars.default_marks.contains(rect)
        })
        .count();
    assert_eq!(framed, 1);

    let (rect, value) = other_value(&app, "Line spacing");
    let (x, y) = center(rect);
    assert_eq!(app.input(Input::LongTap(x, y)), Change::Partial);
    let prompt = app.option_default_prompt.as_ref().unwrap();
    assert_eq!(prompt.option, "Line spacing");
    assert_eq!(prompt.value, value);
    assert_eq!(
        Reader::option_default_body(app.controls.interface_language, prompt),
        format!("Set default Line spacing to {value}?")
    );
    confirm_default(&mut app);
    assert_eq!(app.notice.as_deref(), Some("Default saved for new books"));

    // Only the template changed: this book keeps its spacing, and the held value is now framed.
    let saved = app.document_defaults.templates.reflow.as_ref().unwrap();
    let percent: u16 = value.trim_end_matches('%').parse().unwrap();
    assert_eq!(saved.line_spacing_percent, Some(percent));
    assert_eq!(
        app.active
            .as_ref()
            .unwrap()
            .reading
            .config
            .settings
            .effective_line_spacing_percent(),
        spacing
    );
    assert!(app.reading_bars().default_marks.contains(&rect));

    // The saved template survives a restart.
    let reopened = Reader::open(
        &fixture.root,
        &fixture.state,
        vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")],
    )
    .unwrap();
    assert_eq!(
        reopened
            .document_defaults
            .templates
            .reflow
            .as_ref()
            .unwrap()
            .line_spacing_percent,
        Some(percent)
    );

    // Cancel leaves the template alone.
    let (rect, _) = other_value(&app, "Line spacing");
    let (x, y) = center(rect);
    assert_eq!(app.input(Input::LongTap(x, y)), Change::Partial);
    assert_eq!(app.input(Input::PageBack), Change::Partial);
    assert_eq!(
        app.document_defaults
            .templates
            .reflow
            .as_ref()
            .unwrap()
            .line_spacing_percent,
        Some(percent)
    );
}

#[test]
fn holding_an_option_name_shows_its_help_current_and_default_values_like_koreader() {
    let fixture = crate::app::tests::Fixture::new();
    let fonts = vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")];
    let mut app = Reader::open(&fixture.root, &fixture.state, fonts.clone()).unwrap();
    app.open_path(&fixture.book).unwrap();
    open_panel(&mut app, Screen::BookTools, BarPanel::TextLayout);

    let bars = app.reading_bars();
    let (label, _) = bars
        .option_info
        .iter()
        .find(|(_, info)| info.english == "Line spacing")
        .unwrap();
    let (x, y) = center(*label);
    assert_eq!(app.input(Input::LongTap(x, y)), Change::Partial);
    let info = app.option_info.clone().unwrap();
    assert_eq!(info.title, "Line spacing");
    let spacing = app
        .active
        .as_ref()
        .unwrap()
        .reading
        .config
        .settings
        .effective_line_spacing_percent();
    assert_eq!(info.current, Some(format!("{spacing}%")));
    assert!(info.default.is_some());
    assert!(option_help(app.controls.interface_language, &info.english).is_some());
    crate::app::tests::capture_test_screen(&app, &fonts, "READER_OPTION_INFO_SCREENSHOT", false);
    // Any tap outside the box, or Done, closes it.
    assert_eq!(app.input(Input::Tap(4.0, 4.0)), Change::Partial);
    assert!(app.option_info.is_none());
    // The Fine row belongs to Line spacing.
    let fine = app
        .reading_bars()
        .option_info
        .into_iter()
        .find(|(_, info)| {
            info.english == "Line spacing" && info.current.is_some() && info.default.is_none()
        })
        .map(|(_, info)| info)
        .unwrap();
    assert_eq!(fine.title, "Line spacing");
    assert_eq!(fine.current, Some(format!("{spacing}%")));

    // Font weight names the weight class and the reading font's weights (creoptions.lua).
    open_panel(&mut app, Screen::BookTools, BarPanel::TextStyle);
    let bars = app.reading_bars();
    let (label, _) = bars
        .option_info
        .iter()
        .find(|(_, info)| info.english == "Font weight")
        .unwrap();
    let (x, y) = center(*label);
    assert_eq!(app.input(Input::LongTap(x, y)), Change::Partial);
    let info = app.option_info.clone().unwrap();
    assert!(
        info.current.as_deref().unwrap().ends_with("Regular (400)"),
        "{info:?}"
    );
    assert_eq!(
        info.extra.as_deref(),
        Some("The reading font Noto Sans provides these weights: Regular (400).")
    );
    assert_eq!(app.input(Input::PageBack), Change::Partial);

    // Vietnamese shows its own help and frame words.
    app.controls.interface_language = InterfaceLanguage::Vietnamese;
    assert_eq!(
        option_help(InterfaceLanguage::Vietnamese, "Line spacing"),
        Some("Khoảng cách giữa các dòng, tính theo phần trăm chiều cao dòng thường.")
    );
    assert_eq!(
        weight_class_label(InterfaceLanguage::Vietnamese, 700),
        "Đậm (700)"
    );
    assert_eq!(weight_class_label(InterfaceLanguage::English, 450), "450");
}

#[test]
fn fixed_page_values_set_page_defaults_and_zoom_stays_with_document_defaults() {
    let fixture = crate::app::tests::Fixture::new();
    let pdf = fixture.root.join("Harbor chart.pdf");
    fs::write(&pdf, crate::fixed::tests::document()).unwrap();
    let fonts = vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")];
    let mut app = Reader::open(&fixture.root, &fixture.state, fonts).unwrap();
    app.open_path(&pdf).unwrap();
    open_panel(&mut app, Screen::FixedTools, BarPanel::View);

    let bars = app.reading_bars();
    // Zoom targets change several linked fields; they keep "Save page settings".
    assert!(
        !bars
            .value_holds
            .iter()
            .any(|(_, prompt)| prompt.option == "Zoom to")
    );
    let (rect, prompt) = bars
        .value_holds
        .iter()
        .find(|(_, prompt)| prompt.option == "Rotation" && prompt.value == "90°")
        .unwrap();
    assert!(
        bars.value_holds
            .iter()
            .any(|(other, prompt)| prompt.option == "Rotation"
                && prompt.value == "0°"
                && bars.default_marks.contains(other))
    );
    assert_eq!(prompt.patch.kind, DefaultKind::Fixed);
    let (x, y) = center(*rect);
    assert_eq!(app.input(Input::LongTap(x, y)), Change::Partial);
    confirm_default(&mut app);
    let saved = to_map(&app.document_defaults.templates.fixed.unwrap()).unwrap();
    assert_eq!(saved.get("turns"), Some(&Value::from(1)));
    // PDFs without a saved template keep KOReader's contentwidth start.
    assert_eq!(saved.get("content_fit"), Some(&Value::from("width")));
    assert_eq!(app.fixed.as_ref().unwrap().reading.preferences().turns, 0);
}
