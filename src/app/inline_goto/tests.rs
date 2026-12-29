use super::*;
use crate::app::{
    Action,
    interface_language::InterfaceLanguage,
    nearby_search::fixed_tests::coastal_guide,
    selection_viewport_tests::{adopt, canvas, capture, key, press, tap},
    tests::{Fixture, tap_reading_control},
};
use crate::session::ReadingViewport;
use primitive_app::App;
use primitive_ui::Key;
use std::fs;

fn reader(fixture: &Fixture) -> Reader {
    Reader::open(
        &fixture.root,
        &fixture.state,
        vec![
            crate::test_fixture("fonts/NotoSans-Regular.ttf"),
            crate::test_fixture("fonts/NotoSans-Bold.ttf"),
            crate::test_fixture("fonts/NotoSansArabic-Regular.ttf"),
        ],
    )
    .unwrap()
}

fn open_from_toolbar(app: &mut Reader) {
    app.open_reading_edge(false, 632.);
    assert_eq!(tap_reading_control(app, "Go to"), Change::Partial);
    assert_eq!(app.screen, Screen::GoToPage);
    assert!(app.goto_visible());
}

fn type_key(app: &mut Reader, ch: Key) {
    let area = key(
        app,
        ch,
        app.controls.interface_language.library_view_text("Go"),
    );
    tap(app, area);
}

#[test]
fn epub_bar_preserves_live_page_pixels_and_steps_through_jump_history() {
    let f = Fixture::new();
    fs::copy(crate::test_fixture("long-chapter.epub"), &f.book).unwrap();
    let mut app = reader(&f);
    app.open_path(&f.book).unwrap();
    let origin = app.current_history_location();
    let mut frame = canvas(&app, ReadingViewport::PORTRAIT);
    let before = primitive_app::frame(&app, &mut frame, false);
    open_from_toolbar(&mut app);
    type_key(&mut app, Key::Char('2'));
    assert_eq!(app.current_history_location(), origin);
    let editing = primitive_app::frame(&app, &mut frame, false);
    let width = frame.bounds().w as usize;
    // The page renderer deliberately clears the line crossing each edge of
    // an overlay. Verify every full line in the body stays at the same pixels.
    let page = (HEIGHT as usize + 100) * width
        ..(app.navigation_layout().keyboard().keyboard_area().y as usize - 100) * width;
    assert!(editing[page.clone()].iter().any(|pixel| *pixel < 128));
    assert!(editing[page.clone()] == before[page], "the open page moved");
    capture(&app, &mut frame, "goto-inline.png", false);
    type_key(&mut app, Key::Go);
    let deadline = Instant::now() + std::time::Duration::from_secs(10);
    while app.screen_page_jump.is_some() {
        assert!(Instant::now() < deadline);
        app.tick(Instant::now());
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(app.screen, Screen::Book, "{:?}", app.notice);
    assert_eq!(app.current_position().unwrap().page, 1);
    assert!(app.goto_visible());
    let bar = app.goto_bar();
    for rect in [bar.field, bar.previous, bar.next, bar.options, bar.close] {
        press(&app, &mut frame, rect, false);
    }
    capture(&app, &mut frame, "goto-result.png", false);
    let destination = app.current_history_location();
    tap(&mut app, bar.next);
    assert_eq!(app.current_position().unwrap().page, 2);
    tap(&mut app, bar.previous);
    assert_eq!(app.current_history_location(), destination);
    tap(&mut app, bar.close);
    assert!(!app.goto_visible());
    assert_eq!(app.current_history_location(), destination);
    for expected in [2, 1, 0] {
        app.activate(Action::ReturnToLocation).unwrap();
        assert_eq!(app.current_position().unwrap().page, expected);
    }
}

#[test]
fn chapter_coordinates_and_cancel_keep_the_correct_origin() {
    let f = Fixture::new();
    fs::copy(crate::test_fixture("many-chapters.epub"), &f.book).unwrap();
    let mut app = reader(&f);
    app.open_path(&f.book).unwrap();
    app.show(Screen::GoToPage);
    let origin = app.current_history_location();
    assert!(app.goto_counter().starts_with("1:1 / "));
    let bar = app.goto_bar();
    tap(&mut app, bar.options);
    assert!(app.inline_goto.help);
    assert!(app.page_jump_context().contains("chapter:page"));
    type_key(&mut app, Key::Char('0'));
    type_key(&mut app, Key::Go);
    assert!(!app.inline_goto.help);
    assert!(app.notice.is_some());
    assert_eq!(app.current_history_location(), origin);
    let clear = app.goto_bar().clear.unwrap();
    tap(&mut app, clear);
    assert!(app.notice.is_none());
    type_key(&mut app, Key::Char('3'));
    type_key(&mut app, Key::Go);
    assert!(app.screen_page_jump.is_some());
    tap(&mut app, bar.close);
    assert!(app.screen_page_jump.is_none());
    assert_eq!(app.screen, Screen::Book);
    assert!(!app.goto_visible());
    assert_eq!(app.current_history_location(), origin);
    assert!(app.back.is_empty());
    app.open_reading_edge(true, 630.);
    assert_eq!(tap_reading_control(&mut app, "More"), Change::Partial);
    assert_eq!(tap_reading_control(&mut app, "Navigation"), Change::Partial);
    crate::app::tests::tap_contents_item(&mut app, "Go to page");
    assert_eq!(app.screen, Screen::GoToPage);
    app.editor.text = "2:1".chars().collect();
    app.editor.caret = 3;
    type_key(&mut app, Key::Go);
    assert_eq!(app.current_position().unwrap().chapter, 1);
    assert!(app.goto_visible());
    tap(&mut app, bar.close);
    app.activate(Action::ReturnToLocation).unwrap();
    assert_eq!(app.current_history_location(), origin);
}

#[test]
fn fixed_page_buttons_step_from_the_real_page_and_mirror_on_rotation() {
    let f = Fixture::new();
    let path = f.root.join("Harbour.pdf");
    fs::write(&path, coastal_guide()).unwrap();
    let mut app = reader(&f);
    app.open_path(&path).unwrap();
    let mut frame = canvas(&app, ReadingViewport::PORTRAIT);
    open_from_toolbar(&mut app);
    type_key(&mut app, Key::Char('9'));
    assert_eq!(app.input(Input::PageBack), Change::None);
    assert_eq!(app.input(Input::PageForward), Change::Partial);
    assert_eq!(app.screen, Screen::Fixed);
    assert!(app.goto_visible());
    assert_eq!(app.current_position().unwrap().page, 1);
    assert!(app.goto_counter().starts_with("2 / "));
    let field = app.goto_bar().field;
    tap(&mut app, field);
    assert!(app.editor.text.is_empty());
    type_key(&mut app, Key::Char('3'));
    type_key(&mut app, Key::Go);
    assert_eq!(app.current_position().unwrap().page, 2);
    capture(&app, &mut frame, "goto-pdf.png", false);
    app.controls.interface_language = InterfaceLanguage::Arabic;
    let mut frame = adopt(&mut app, ReadingViewport::LANDSCAPE, 2);
    let bar = app.goto_bar();
    assert!(app.goto_visible());
    assert!(bar.close.x < bar.field.x);
    capture(&app, &mut frame, "goto-landscape-rtl-dark.png", true);
    assert_eq!(app.input(Input::PageBack), Change::Partial);
    assert_eq!(app.current_position().unwrap().page, 1);
    let reading = &app.fixed.as_ref().unwrap().reading;
    let zoom = reading.preferences().zoom;
    let (_, plus) = reading.zoom_buttons();
    tap(&mut app, plus);
    assert!(!app.goto_visible());
    assert!(app.fixed.as_ref().unwrap().reading.preferences().zoom > zoom);
    app.activate(Action::ReturnToLocation).unwrap();
    assert_eq!(app.current_position().unwrap().page, 2);
}
