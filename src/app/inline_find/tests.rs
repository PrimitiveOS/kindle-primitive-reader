use super::*;
use crate::app::{
    interface_language::InterfaceLanguage,
    nearby_search::fixed_tests::coastal_guide,
    selection_viewport_tests::{adopt, canvas, capture, key, press, tap},
    tests::{Fixture, tap_reading_control},
    top_config::TopGroup,
};
use crate::session::ReadingViewport;
use primitive_app::App;
use primitive_ui::Key;
use std::{fs, thread};

fn reader(fixture: &Fixture) -> Reader {
    let mut fonts = vec![
        crate::test_fixture("fonts/NotoSans-Regular.ttf"),
        crate::test_fixture("fonts/NotoSans-Bold.ttf"),
        crate::test_fixture("fonts/NotoSansArabic-Regular.ttf"),
    ];
    // Optional local glyph coverage for the multilingual screenshot fixture.
    if std::env::var_os("READER_SELECTION_VIEWPORT_CAPTURES").is_some() {
        let fallback = std::env::var_os("READER_CJK_FONT")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                std::path::PathBuf::from("/System/Library/Fonts/ヒラギノ角ゴシック W3.ttc")
            });
        if fallback.is_file() {
            fonts.push(fallback);
        }
    }
    Reader::open(&fixture.root, &fixture.state, fonts).unwrap()
}

fn bar(app: &Reader) -> Bar {
    app.find_bar(app.inline_find.as_ref().expect("Find is open"))
}

fn type_text(app: &mut Reader, text: &str) {
    for ch in text.chars() {
        let area = key(app, Key::Char(ch), "Find");
        tap(app, area);
        assert_eq!(app.screen, app.surface_screen());
    }
}

fn submit(app: &mut Reader) {
    let area = key(app, Key::Go, "Find");
    tap(app, area);
    assert_eq!(app.screen, app.surface_screen());
}

fn complete(app: &mut Reader) {
    let started = Instant::now();
    while app.collecting_hits() || app.inline_find.as_ref().unwrap().deadline.is_some() {
        assert!(started.elapsed() < Duration::from_secs(15));
        let now = Instant::now() + Duration::from_millis(500);
        app.tick(now);
        assert_eq!(app.screen, app.surface_screen());
        let find = app.inline_find.as_ref().unwrap();
        assert_eq!(find.error, None);
        thread::sleep(Duration::from_millis(2));
    }
    assert!(app.inline_find.as_ref().unwrap().waiting.is_empty());
}

fn bottom(app: &mut Reader) {
    app.open_reading_edge(false, 632.);
    assert_eq!(tap_reading_control(app, "Find"), Change::Partial);
    assert_eq!(app.screen, app.surface_screen());
    assert!(app.inline_find.as_ref().unwrap().editing);
}

#[test]
fn find_in_book_keeps_the_page_visible_and_visits_exact_hits_with_one_history_entry() {
    let fixture = Fixture::new();
    let mut app = reader(&fixture);
    app.open_path(&fixture.book).unwrap();
    let origin = app.current_history_location();
    let mut frame = canvas(&app, ReadingViewport::PORTRAIT);
    bottom(&mut app);
    type_text(&mut app, "li");
    let deadline = app.inline_find.as_ref().unwrap().deadline.unwrap();
    assert!(
        app.poll_inline_find(deadline - Duration::from_millis(1))
            .is_none()
    );
    app.poll_inline_find(deadline);
    // An abandoned query must release both its receiver and queued results.
    type_text(&mut app, "nh");
    assert!(!app.collecting_hits());
    complete(&mut app);
    assert_eq!(app.inline_count(), 2);
    assert_eq!(app.current_history_location(), origin);
    assert!(app.lookup_history.searches.is_empty());
    assert_eq!(app.search_result, None);
    capture(&app, &mut frame, "find-typing.png", false);
    submit(&mut app);
    complete(&mut app);
    assert_eq!(app.lookup_history.searches.len(), 1);
    assert_eq!(app.lookup_history.searches[0].text, "linh");
    assert_eq!(app.search_result, Some(0));
    assert_eq!(app.result_selection.as_ref().unwrap().text, "Linh");
    let b = bar(&app);
    for rect in [b.previous, b.next, b.options, b.close, b.field] {
        press(&app, &mut frame, rect, false);
    }
    capture(&app, &mut frame, "find-inline.png", false);
    tap(&mut app, b.next);
    assert_eq!(app.active.as_ref().unwrap().reading.chapter, 1);
    assert_eq!(app.result_selection.as_ref().unwrap().text, "Linh");
    assert_eq!(
        app.inline_counter(app.inline_find.as_ref().unwrap()),
        "2 / 2"
    );
    capture(&app, &mut frame, "find-next.png", false);
    assert_eq!(app.input(Input::PageForward), Change::Partial);
    assert_eq!(app.search_result, Some(0));
    assert_eq!(app.input(Input::PageBack), Change::Partial);
    assert_eq!(app.search_result, Some(1));
    tap(&mut app, b.previous);
    assert_eq!(app.search_result, Some(0));
    assert_eq!(app.lookup_history.searches.len(), 1);
    let location = app.current_history_location();
    tap(&mut app, b.close);
    assert_eq!(app.screen, Screen::Book);
    assert!(app.inline_find.is_none());
    assert!(app.result_selection.is_none());
    assert_eq!(app.current_history_location(), location);
    bottom(&mut app);
    assert_eq!(app.editor.string(), "linh");
    assert!(app.inline_find.as_ref().unwrap().deadline.is_some());
    complete(&mut app);
    assert_eq!(app.inline_count(), 2);
    assert!(app.search_result.is_none());
    let clear = bar(&app).clear.unwrap();
    tap(&mut app, clear);
    type_text(&mut app, "zzq");
    submit(&mut app);
    complete(&mut app);
    assert_eq!(
        app.inline_counter(app.inline_find.as_ref().unwrap()),
        "No matches"
    );
    assert_eq!(app.current_history_location(), location);
    let b = bar(&app);
    for rect in [b.previous, b.next] {
        assert_eq!(
            app.input(Input::Tap((rect.x + 50) as f32, (rect.y + 50) as f32)),
            Change::None
        );
    }
    assert_eq!(app.input(Input::PageForward), Change::None);
    let options = bar(&app).options;
    tap(&mut app, options);
    assert_eq!(app.screen, Screen::Find);
    assert_eq!(app.editor.string(), "zzq");
    assert!(app.inline_find.is_none());
}

#[test]
fn upper_find_in_book_and_rtl_landscape_preserve_the_draft_and_clear_clipped_hits() {
    let fixture = Fixture::new();
    let mut app = reader(&fixture);
    app.open_path(&fixture.book).unwrap();
    app.follow_reflow_page(1, 0).unwrap();
    app.open_reading_edge(true, 632.);
    // Top-only activation has the Find in book tile rather than a duplicate
    // when the lower toolbar already shows the same action.
    app.reading_bottom = false;
    app.top_group = Some(TopGroup::Search);
    tap_reading_control(&mut app, "Find in book");
    assert_eq!(app.screen, Screen::Book);
    assert!(app.inline_find.is_some());
    type_text(&mut app, "linh");
    submit(&mut app);
    complete(&mut app);
    assert_eq!(app.search_result, Some(1));
    app.controls.interface_language = InterfaceLanguage::Arabic;
    let mut frame = adopt(&mut app, ReadingViewport::LANDSCAPE, 2);
    let b = bar(&app);
    assert!(b.close.x < b.field.x);
    capture(&app, &mut frame, "find-landscape-rtl-dark.png", true);
    tap(&mut app, b.field);
    assert_eq!(app.editor.string(), "linh");
    let geometry = app.page_paint();
    let selection = app.result_selection.as_ref().unwrap();
    let rows = app
        .active
        .as_ref()
        .unwrap()
        .reading
        .highlight_rects(selection);
    let word = rows.first().unwrap();
    assert!(word.y + geometry.find_offset >= HEIGHT);
    assert!(word.y + word.height + geometry.find_offset <= geometry.visible.end as i32);
    let editing = bar(&app);
    tap(&mut app, editing.clear.unwrap());
    assert!(app.editor.text.is_empty());
    assert!(app.result_selection.is_none());
    assert_eq!(app.inline_count(), 0);
    assert_eq!(app.search_result, None);
    tap(&mut app, b.close);
    assert_eq!(app.page_paint().find_offset, 0);
}

#[test]
fn inline_pdf_find_reaches_matches_on_the_same_page_before_advancing_then_restores_zoom() {
    let fixture = Fixture::new();
    let path = fixture.root.join("Coastal field guide.pdf");
    fs::write(&path, coastal_guide()).unwrap();
    let mut app = reader(&fixture);
    app.open_path(&path).unwrap();
    let reading = &mut app.fixed.as_mut().unwrap().reading;
    reading.jump(2).unwrap();
    reading.set_zoom(2).unwrap();
    let initial = reading.preferences();
    let mut frame = canvas(&app, ReadingViewport::PORTRAIT);
    bottom(&mut app);
    type_text(&mut app, "beacon");
    submit(&mut app);
    complete(&mut app);
    let first = app.search_result.unwrap();
    assert_eq!(app.pdf_hits[first].page, 2);
    assert!(!app.pdf_result_regions.is_empty());
    assert!(app.fixed_search_fit_active());
    let b = bar(&app);
    tap(&mut app, b.next);
    assert_eq!(app.search_result, Some(first + 1));
    assert_eq!(app.pdf_hits[first + 1].page, 2);
    assert!(!app.pdf_result_regions.is_empty());
    assert_eq!(
        app.pdf_result_regions[0].1,
        app.pdf_hits[first + 1].bounds[0]
    );
    capture(&app, &mut frame, "find-pdf.png", false);
    tap(&mut app, b.next);
    assert_eq!(app.fixed.as_ref().unwrap().reading.page(), 4);
    tap(&mut app, b.previous);
    assert_eq!(app.fixed.as_ref().unwrap().reading.page(), 2);
    tap(&mut app, b.close);
    assert_eq!(app.fixed.as_ref().unwrap().reading.preferences(), initial);
    assert!(app.pdf_result_regions.is_empty());
    assert!(!app.fixed_search_fit_active());
    assert_eq!(app.screen, Screen::Fixed);
    assert!(app.inline_find.is_none());
}

#[test]
fn closing_find_cancels_a_pending_scan_and_never_commits_draft_text() {
    let fixture = Fixture::new();
    let mut app = reader(&fixture);
    app.open_path(&fixture.book).unwrap();
    let origin = app.current_history_location();
    bottom(&mut app);
    type_text(&mut app, "tide");
    app.poll_inline_find(Instant::now() + Duration::from_secs(1));
    assert!(app.collecting_hits());
    let close = bar(&app).close;
    tap(&mut app, close);
    assert!(!app.collecting_hits());
    assert_eq!(app.current_history_location(), origin);
    assert!(app.lookup_history.searches.is_empty());
    let id = app.open_book_id().unwrap();
    assert!(app.library.state(id).unwrap().last_search.is_none());

    bottom(&mut app);
    type_text(&mut app, "tide");
    complete(&mut app);
    assert!(!app.hits.is_empty());
    let close = bar(&app).close;
    tap(&mut app, close);
    assert!(app.hits.is_empty());
    assert!(!app.nearby.retains_all_search());
    assert!(app.lookup_history.searches.is_empty());
}

#[test]
fn last_search_without_results_prefill_and_ordered_button_presses_during_a_scan() {
    let fixture = Fixture::new();
    let mut app = reader(&fixture);
    app.open_path(&fixture.book).unwrap();
    app.show_last_search_results().unwrap();
    assert_eq!(app.screen, Screen::Book);
    assert!(app.inline_find.as_ref().unwrap().editing);
    type_text(&mut app, "linh");
    submit(&mut app);
    for input in [Input::PageForward, Input::PageForward, Input::PageBack] {
        assert_eq!(app.input(input), Change::Partial);
    }
    assert_eq!(app.inline_find.as_ref().unwrap().waiting.len(), 4);
    complete(&mut app);
    assert_eq!(app.search_result, Some(1));
    assert_eq!(app.active.as_ref().unwrap().reading.chapter, 1);
    let close = bar(&app).close;
    tap(&mut app, close);
    app.show_last_search_results().unwrap();
    assert_eq!(app.screen, Screen::Matches);
    assert_eq!(app.hits.len(), 2);
}

#[test]
fn selected_passage_starts_inline_unless_it_requires_editing() {
    let fixture = Fixture::new();
    let mut app = reader(&fixture);
    app.open_path(&fixture.book).unwrap();
    app.find_selected_text("Linh".chars().collect(), false)
        .unwrap();
    complete(&mut app);
    let close = bar(&app).close;
    tap(&mut app, close);
    app.find_selected_text("The tide".chars().collect(), true)
        .unwrap();
    let find = app.inline_find.as_ref().unwrap();
    assert!(find.editing);
    assert!(find.error.is_some());
    assert!(find.deadline.is_none());
    assert_eq!(app.editor.string(), "The tide");
    assert!(!app.collecting_hits());
}
