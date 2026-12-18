//! Device-coordinate taps and holds from the Oasis check of 2026-12-18 (0.1.59), replayed
//! against the app: a tap just below the top edge opens the menu and Settings opens its
//! panel; holding a word selects it and opens the dictionary, as in KOReader.
use super::*;
use crate::app::tests::Fixture;

fn word_center(app: &Reader) -> (f32, f32) {
    let reading = &app.active.as_ref().unwrap().reading;
    let start = ["the", "and", "of", "a"]
        .iter()
        .find_map(|word| {
            reading
                .probe
                .matches(word)
                .into_iter()
                .find(|anchor| reading.probe.page_for(anchor) == Some(reading.page))
                .map(|anchor| (anchor, word.len()))
        })
        .expect("a common word on the page");
    let mut end = start.0.clone();
    end.offset += start.1;
    let selection = reading.probe.select_range(&start.0, &end).unwrap();
    let rect = reading.highlight_rects(&selection)[0];
    (
        (rect.x + rect.width / 2) as f32,
        (rect.y + rect.height / 2) as f32,
    )
}

fn open() -> (Fixture, Reader) {
    let fixture = Fixture::new();
    let fonts = vec![
        crate::test_fixture("fonts/NotoSans-Regular.ttf"),
        crate::test_fixture("fonts/NotoSans-Bold.ttf"),
    ];
    let mut app = Reader::open(&fixture.root, &fixture.state, fonts).unwrap();
    app.open_path(&fixture.book).unwrap();
    (fixture, app)
}

#[test]
fn a_tap_below_the_top_edge_opens_the_menu_and_the_settings_tab_opens_its_panel() {
    let (_fixture, mut app) = open();
    app.input(Input::Tap(632.0, 160.0));
    let settings = app.reading_button("Settings");
    eprintln!(
        "screen={:?} group={:?} settings={settings:?} labels={:?}",
        app.screen,
        app.top_group,
        app.reading_button_labels()
    );
    app.input(Input::Tap(526.0, 150.0));
    eprintln!("after: screen={:?} group={:?}", app.screen, app.top_group);
    assert_eq!(app.top_group, Some(TopGroup::Settings));
}

#[test]
fn a_long_tap_on_a_word_selects_it() {
    let (_fixture, mut app) = open();
    let (x, y) = word_center(&app);
    eprintln!("word at ({x}, {y})");
    app.input(Input::LongTap(x, y));
    eprintln!(
        "selection={:?} screen={:?}",
        app.selection.as_ref().map(|s| s.text.clone()),
        app.screen
    );
    assert!(app.selection.is_some());
}

#[test]
fn a_hold_start_and_release_on_a_word_selects_it() {
    let (_fixture, mut app) = open();
    let (x, y) = word_center(&app);
    let change = app.input(Input::HoldStart(x, y));
    eprintln!(
        "hold start: {change:?} selection={:?}",
        app.selection.as_ref().map(|s| s.text.clone())
    );
    app.input(Input::HoldRelease {
        start_x: x,
        start_y: y,
        x,
        y,
        held_ms: 3000,
    });
    eprintln!(
        "release: selection={:?} screen={:?}",
        app.selection.as_ref().map(|s| s.text.clone()),
        app.screen
    );
    assert!(app.selection.is_some());
}
