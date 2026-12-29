use super::*;
use crate::app::tests::{Fixture, capture_test_screen};
use primitive_app::App;
use std::time::Duration;

fn submit(app: &mut Reader, value: &str) {
    app.editor.text = value.chars().collect();
    app.editor.caret = app.editor.text.len();
    let keyboard = Layout::new(WIDTH, HEIGHT, 4, 5);
    let (x, y) = (945..HEIGHT)
        .step_by(8)
        .find_map(|y| {
            (850..WIDTH).step_by(8).find_map(|x| {
                let key = keyboard_key(&keyboard, &app.editor, "Go", x as f32, y as f32)?;
                let mut editor = Editor::new(32);
                matches!(editor.press(key), Press::Go).then_some((x as f32, y as f32))
            })
        })
        .unwrap();
    assert_eq!(app.input(Input::Tap(x, y)), Change::Partial);
}

fn fonts() -> Vec<PathBuf> {
    vec![
        crate::test_fixture("fonts/NotoSans-Regular.ttf"),
        crate::test_fixture("fonts/NotoSans-Bold.ttf"),
    ]
}

#[test]
fn go_to_page_indexes_the_current_epub_layout_then_applies_absolute_and_relative_jumps() {
    let f = Fixture::new();
    let book = f.root.join("Many chapters.epub");
    fs::copy(crate::test_fixture("many-chapters.epub"), &book).unwrap();
    let fonts = fonts();
    let mut app = Reader::open(&f.root, &f.state, fonts.clone()).unwrap();
    app.open_path(&book).unwrap();
    let reading = &app.active.as_ref().unwrap().reading;
    assert_eq!(reading.config.settings.status_header_height, 0);
    assert!(reading.whole_book_screen_pages().is_none());
    let chapter = 3;
    let ordinal = (0..chapter)
        .map(|index| reading.config.chapter(index).unwrap().page_count())
        .sum::<usize>()
        + 1;
    let origin = app.current_history_location();
    // The default footer shows whole-book progress, so the book is counted in the
    // background from the moment it opens.
    assert!(app.needs_screen_page_count());
    app.show(Screen::GoToPage);
    submit(&mut app, &ordinal.to_string());
    assert_eq!(app.screen, Screen::GoToPage);
    assert!(app.screen_page_jump.is_some());
    assert_eq!(app.current_history_location(), origin);
    assert!(app.back.is_empty());
    capture_test_screen(&app, &fonts, "READER_GOTO_INDEX", false);
    let deadline = Instant::now() + Duration::from_secs(10);
    while app.screen_page_jump.is_some() {
        assert!(Instant::now() < deadline);
        app.tick(Instant::now());
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(app.screen, Screen::Book, "{:?}", app.notice);
    let (indexed_ordinal, total_pages) = {
        let reading = &app.active.as_ref().unwrap().reading;
        assert_eq!((reading.chapter, reading.page), (chapter, 0));
        assert_eq!(reading.config.settings.status_header_height, 0);
        reading.whole_book_screen_pages().unwrap()
    };
    assert_eq!(indexed_ordinal, ordinal);
    assert_eq!(app.back.len(), 1);
    app.activate(Action::RandomPage).unwrap();
    let (random_ordinal, random_total) = app
        .active
        .as_ref()
        .unwrap()
        .reading
        .whole_book_screen_pages()
        .unwrap();
    assert_ne!(random_ordinal, indexed_ordinal);
    assert_eq!(random_total, total_pages);
    app.activate(Action::ReturnToLocation).unwrap();
    assert_eq!(
        app.active
            .as_ref()
            .unwrap()
            .reading
            .whole_book_screen_pages()
            .unwrap()
            .0,
        indexed_ordinal
    );
    app.activate(Action::ReturnToLocation).unwrap();
    assert_eq!(app.current_history_location(), origin);
    app.show(Screen::GoToPage);
    submit(&mut app, &format!("+{}", ordinal - 1));
    assert_eq!(app.active.as_ref().unwrap().reading.chapter, chapter);
    app.show(Screen::GoToPage);
    submit(&mut app, "-999999");
    assert_eq!(app.current_history_location(), origin);
    app.show(Screen::GoToPage);
    submit(&mut app, "2:1");
    assert_eq!(app.active.as_ref().unwrap().reading.chapter, 1);
    app.show(Screen::GoToPage);
    submit(&mut app, "999999");
    assert_eq!(app.screen, Screen::GoToPage);
    assert!(
        app.notice
            .as_deref()
            .unwrap()
            .starts_with("Enter a page from 1 to")
    );
    let before = app.current_history_location();
    let history = app.back.len();
    let mut changed = fs::read(&book).unwrap();
    changed.push(0);
    fs::write(&book, changed).unwrap();
    submit(&mut app, "1");
    assert_eq!(app.screen, Screen::GoToPage);
    assert!(app.notice.as_deref().unwrap().contains("changed"));
    assert_eq!(app.current_history_location(), before);
    assert_eq!(app.back.len(), history);
}

#[test]
fn go_to_page_uses_the_background_index_for_bounded_chm_topics() {
    let fixture = Fixture::new();
    let book = fixture.root.join("Multiple topics.chm");
    fs::write(&book, crate::chm::tests::multi_topic_fixture_bytes()).unwrap();
    let mut app = Reader::open(&fixture.root, &fixture.state, fonts()).unwrap();
    app.open_path(&book).unwrap();
    let reading = &app.active.as_ref().unwrap().reading;
    assert!(reading.can_index_document_screen_pages());
    assert!(reading.whole_book_screen_pages().is_none());

    app.show(Screen::GoToPage);
    submit(&mut app, "2");
    assert!(app.screen_page_jump.is_some());
    let deadline = Instant::now() + Duration::from_secs(10);
    while app.screen_page_jump.is_some() {
        assert!(Instant::now() < deadline);
        app.tick(Instant::now());
        std::thread::sleep(Duration::from_millis(10));
    }

    assert_eq!(app.screen, Screen::Book, "{:?}", app.notice);
    let (ordinal, count) = app
        .active
        .as_ref()
        .unwrap()
        .reading
        .whole_book_screen_pages()
        .unwrap();
    assert_eq!(ordinal, 2);
    assert!(count > 1);
    app.activate(Action::RandomPage).unwrap();
    let (random_ordinal, random_count) = app
        .active
        .as_ref()
        .unwrap()
        .reading
        .whole_book_screen_pages()
        .unwrap();
    assert_ne!(random_ordinal, ordinal);
    assert_eq!(random_count, count);
}

#[test]
fn random_page_and_go_to_page_stay_within_the_selected_hidden_flow() {
    use crate::library::hidden_flows::{FlowPoint, HiddenFlows};

    let fixture = Fixture::new();
    let book = fixture.root.join("Flow navigation.epub");
    // A chapter of many pages, so the hidden flow from page 1 holds several pages.
    fs::copy(crate::test_fixture("long-chapter.epub"), &book).unwrap();
    let fonts = fonts();
    let mut app = Reader::open(&fixture.root, &fixture.state, fonts).unwrap();
    app.open_path(&book).unwrap();

    let reading = &mut app.active.as_mut().unwrap().reading;
    let mut flows = HiddenFlows::default();
    flows.enabled = true;
    flows
        .insert(FlowPoint {
            position: ReadingPosition {
                chapter: 0,
                page: 1,
                anchor: reading.probe.page_anchor(1),
            },
            hidden: true,
        })
        .unwrap();
    reading.set_hidden_flows(flows).unwrap();
    // Page 1 starts the hidden flow; "1" is no element id in this book.
    reading.go_to_page(0, 1).unwrap();
    assert_eq!(reading.custom_flow_map().unwrap().flow(reading.page), 1);

    app.show(Screen::BookTools);
    app.activate(Action::RandomPage).unwrap();
    assert_eq!(app.screen, Screen::Book);
    // With the whole-book count already known (counted in the background by
    // default) the jump completes at once; a queued jump must target flow 1.
    if let Some(jump) = app.screen_page_jump {
        assert_eq!(jump.flow, Some(1));
    }
    let deadline = Instant::now() + Duration::from_secs(10);
    while app.screen_page_jump.is_some() {
        assert!(Instant::now() < deadline);
        app.tick(Instant::now());
        std::thread::sleep(Duration::from_millis(10));
    }
    let reading = &app.active.as_ref().unwrap().reading;
    let (random_ordinal, total, flow) = reading.whole_book_flow_position().unwrap();
    assert_eq!(flow, 1);
    assert_ne!(random_ordinal, 1);
    assert!(total >= 2);

    app.show(Screen::GoToPage);
    submit(&mut app, "[1]1");
    let reading = &app.active.as_ref().unwrap().reading;
    assert_eq!(reading.whole_book_flow_position().unwrap().0, 1);

    app.show(Screen::GoToPage);
    submit(&mut app, "+1");
    assert_eq!(app.screen, Screen::Book);
    let reading = &app.active.as_ref().unwrap().reading;
    let (ordinal, total, flow) = reading.whole_book_flow_position().unwrap();
    assert_eq!((ordinal, flow), (2, 1));
    assert!(total >= 2);

    app.show(Screen::GoToPage);
    submit(&mut app, "[1]");
    let reading = &app.active.as_ref().unwrap().reading;
    let (ordinal, _, flow) = reading.whole_book_flow_position().unwrap();
    assert_eq!((ordinal, flow), (1, 0));

    app.show(Screen::GoToPage);
    submit(&mut app, "[2]1");
    let reading = &app.active.as_ref().unwrap().reading;
    let (ordinal, _, flow) = reading.whole_book_flow_position().unwrap();
    assert_eq!((ordinal, flow), (2, 1));
    app.activate(Action::RandomPage).unwrap();
    let (random_ordinal, _, random_flow) = app
        .active
        .as_ref()
        .unwrap()
        .reading
        .whole_book_flow_position()
        .unwrap();
    assert_eq!(random_flow, 1);
    assert_ne!(random_ordinal, ordinal);
}

#[test]
fn go_to_page_cancels_on_sleep_and_changed_layout_and_preserves_scrolling_fallback() {
    let f = Fixture::new();
    let mut app = f.app();
    app.open_path(&f.book).unwrap();
    let origin = app.current_history_location();
    app.show(Screen::GoToPage);
    submit(&mut app, "2");
    assert!(app.screen_page_jump.is_some());
    app.input(Input::Sleep);
    assert!(app.screen_page_jump.is_none());
    app.input(Input::Wake);
    submit(&mut app, "2");
    assert!(app.screen_page_jump.is_some());
    let read = &mut app.active.as_mut().unwrap().reading;
    read.reflow(Settings {
        height: read.config.settings.height - 48,
        ..read.config.settings
    })
    .unwrap();
    app.tick(Instant::now());
    assert!(app.screen_page_jump.is_none());
    assert!(app.notice.as_deref().unwrap().contains("layout changed"));
    assert!(app.back.is_empty());
    assert_eq!(
        app.current_history_location().unwrap().position.chapter,
        origin.unwrap().position.chapter
    );
    app.activate(Action::ReadingMode(true)).unwrap();
    app.show(Screen::GoToPage);
    submit(&mut app, "+2");
    assert_eq!(app.screen, Screen::GoToPage);
    // Scrolling has no visible page grid, so a relative page jump waits for the
    // whole-book count instead of being refused.
    assert!(app.screen_page_jump.is_some());
    assert!(app.notice.as_deref().unwrap().contains("Counting"));
    submit(&mut app, "2:1");
    assert_eq!(app.active.as_ref().unwrap().reading.chapter, 1);
}

#[test]
fn go_to_page_pdf_preserves_physical_labels_percentages_and_hidden_flow_history() {
    let f = Fixture::new();
    let book = f.root.join("Flow map.pdf");
    fs::write(&book, crate::fixed_session::tests::striped_pdf_bytes(8)).unwrap();
    let fonts = fonts();
    let mut app = Reader::open(&f.root, &f.state, fonts.clone()).unwrap();
    app.open_path(&book).unwrap();
    let mut flows = crate::library::hidden_flows::HiddenFlows::default();
    flows.enabled = true;
    for page in [2, 4, 6] {
        flows
            .toggle(
                ReadingPosition {
                    chapter: 0,
                    page,
                    anchor: None,
                },
                None,
            )
            .unwrap();
    }
    app.fixed
        .as_mut()
        .unwrap()
        .reading
        .set_hidden_flows(&flows)
        .unwrap();
    let origin = app.current_history_location();
    app.show(Screen::GoToPage);
    let info = app.goto_bar().options;
    crate::app::selection_viewport_tests::tap(&mut app, info);
    capture_test_screen(&app, &fonts, "READER_GOTO_PDF_FLOWS", true);
    crate::app::selection_viewport_tests::tap(&mut app, info);
    submit(&mut app, "+3");
    assert_eq!(app.fixed.as_ref().unwrap().reading.page(), 5);
    app.activate(Action::ReturnToLocation).unwrap();
    assert_eq!(app.current_history_location(), origin);
    app.show(Screen::GoToPage);
    submit(&mut app, "[2]1");
    assert_eq!(app.fixed.as_ref().unwrap().reading.page(), 3);
    app.show(Screen::GoToPage);
    submit(&mut app, "[4]");
    assert_eq!(app.fixed.as_ref().unwrap().reading.page(), 5);
    app.show(Screen::GoToPage);
    submit(&mut app, "[3]2");
    assert_eq!(app.screen, Screen::GoToPage);
    assert_eq!(app.fixed.as_ref().unwrap().reading.page(), 5);
    submit(&mut app, "100%");
    assert_eq!(app.fixed.as_ref().unwrap().reading.page(), 7);
    app.show(Screen::GoToPage);
    submit(&mut app, "1");
    assert_eq!(app.fixed.as_ref().unwrap().reading.page(), 0);
    let history = app.back.len();
    app.show(Screen::GoToPage);
    submit(&mut app, "-999999");
    assert_eq!(app.fixed.as_ref().unwrap().reading.page(), 0);
    assert_eq!(app.back.len(), history);
}

#[test]
fn random_page_action_visits_each_fixed_page_before_repeating() {
    let fixture = Fixture::new();
    let book = fixture.root.join("Random pages.pdf");
    fs::write(&book, crate::fixed_session::tests::striped_pdf_bytes(7)).unwrap();
    let mut app = Reader::open(&fixture.root, &fixture.state, fonts()).unwrap();
    app.open_path(&book).unwrap();

    let count = app.fixed.as_ref().unwrap().reading.count();
    assert!(
        app.page_actions()
            .iter()
            .any(|item| item.title == "Random page" && matches!(&item.action, Action::RandomPage))
    );
    let mut seen = std::collections::BTreeSet::new();
    let starting_page = app.fixed.as_ref().unwrap().reading.page();
    let mut current_page = starting_page;
    for _ in 1..count {
        app.activate(Action::RandomPage).unwrap();
        let page = app.fixed.as_ref().unwrap().reading.page();
        assert_ne!(page, current_page);
        assert!(
            seen.insert(page),
            "random page {page} repeated before pool exhaustion"
        );
        current_page = page;
    }
    assert_eq!(seen.len(), count - 1);

    app.activate(Action::RandomPage).unwrap();
    let next_cycle_page = app.fixed.as_ref().unwrap().reading.page();
    assert_ne!(next_cycle_page, current_page);
}

#[test]
fn random_page_action_indexes_unindexed_books_before_jumping() {
    let fixture = Fixture::new();
    let book = fixture.root.join("Random page count.epub");
    fs::copy(crate::test_fixture("many-chapters.epub"), &book).unwrap();
    let mut app = Reader::open(&fixture.root, &fixture.state, fonts()).unwrap();
    app.open_path(&book).unwrap();
    let origin = app.current_position().unwrap();
    assert!(
        app.active
            .as_ref()
            .unwrap()
            .reading
            .whole_book_screen_pages()
            .is_none()
    );
    let random = app
        .page_actions()
        .into_iter()
        .find(|item| matches!(item.action, Action::RandomPage))
        .unwrap();
    assert_eq!(
        random.detail.as_deref(),
        Some("Counts pages before jumping")
    );

    app.show(Screen::BookTools);
    app.activate(Action::RandomPage).unwrap();
    assert_eq!(app.screen, Screen::Book);
    assert!(app.screen_page_jump.is_some());
    let deadline = Instant::now() + Duration::from_secs(10);
    while app.screen_page_jump.is_some() {
        assert!(Instant::now() < deadline);
        app.tick(Instant::now());
        std::thread::sleep(Duration::from_millis(10));
    }
    let (random_ordinal, count) = app
        .active
        .as_ref()
        .unwrap()
        .reading
        .whole_book_screen_pages()
        .unwrap();
    assert!(count > 1);
    assert_ne!(app.current_position(), Some(origin));
    assert!((1..=count).contains(&random_ordinal));

    let single_page = fixture.root.join("One random page.pdf");
    fs::write(
        &single_page,
        crate::fixed_session::tests::striped_pdf_bytes(1),
    )
    .unwrap();
    app.open_path(&single_page).unwrap();
    let random = app
        .page_actions()
        .into_iter()
        .find(|item| matches!(item.action, Action::RandomPage))
        .unwrap();
    assert_eq!(
        random.detail.as_deref(),
        Some("This document has no other page")
    );
}

#[test]
fn pinned_reading_location_persists_per_book_and_returns_through_history() {
    let fixture = Fixture::new();
    let fonts = fonts();
    let mut app = Reader::open(&fixture.root, &fixture.state, fonts.clone()).unwrap();
    app.controls.dictionary_on_single_word = Some(false);
    app.open_path(&fixture.book).unwrap();
    app.activate(Action::LastPage).unwrap();
    let pinned = app.current_position().unwrap();
    let id = app.open_book_id().unwrap();
    app.show(Screen::BookTools);
    app.reading_top = true;
    app.reading_bottom = true;
    app.reading_panel = Some(super::super::reading_bars::BarPanel::Pages);
    capture_test_screen(&app, &fonts, "READER_PINNED_LOCATION_ACTIONS", false);
    app.activate(Action::PinCurrentPage).unwrap();
    capture_test_screen(&app, &fonts, "READER_PINNED_LOCATION_SAVED_ACTIONS", false);
    assert_eq!(
        app.library.state(id).unwrap().pinned_position,
        Some(pinned.clone())
    );
    assert!(app.page_actions().iter().any(|item| {
        matches!(item.action, Action::GoToPinnedPage) && item.title == "Go to pinned location"
    }));
    assert!(app.page_actions().iter().any(|item| {
        matches!(item.action, Action::RemovePinnedPage) && item.title == "Remove pinned location"
    }));

    app.activate(Action::FirstPage).unwrap();
    assert_ne!(app.current_position().unwrap(), pinned);
    app.activate(Action::GoToPinnedPage).unwrap();
    assert_eq!(app.current_position(), Some(pinned.clone()));
    app.activate(Action::ReturnToLocation).unwrap();
    assert_ne!(app.current_position(), Some(pinned.clone()));

    app.save_library().unwrap();
    drop(app);
    let mut reopened = Reader::open(&fixture.root, &fixture.state, fonts).unwrap();
    reopened.controls.dictionary_on_single_word = Some(false);
    reopened.open_path(&fixture.book).unwrap();
    reopened.activate(Action::GoToPinnedPage).unwrap();
    assert_eq!(reopened.current_position(), Some(pinned));
    reopened.activate(Action::RemovePinnedPage).unwrap();
    assert_eq!(
        reopened
            .library
            .state(reopened.open_book_id().unwrap())
            .unwrap()
            .pinned_position,
        None
    );
}

#[test]
fn pinned_fixed_location_restores_its_physical_page() {
    let fixture = Fixture::new();
    let book = fixture.root.join("Pinned pages.pdf");
    fs::write(&book, crate::fixed_session::tests::striped_pdf_bytes(6)).unwrap();
    let mut app = Reader::open(&fixture.root, &fixture.state, fonts()).unwrap();
    app.open_path(&book).unwrap();
    let last = app.fixed.as_ref().unwrap().reading.count() - 1;
    app.activate(Action::LastPage).unwrap();
    app.fixed.as_mut().unwrap().reading.set_zoom(2).unwrap();
    app.activate(Action::PinCurrentPage).unwrap();
    app.fixed.as_mut().unwrap().reading.set_zoom(0).unwrap();
    app.activate(Action::FirstPage).unwrap();
    assert_eq!(app.fixed.as_ref().unwrap().reading.page(), 0);
    app.activate(Action::GoToPinnedPage).unwrap();
    assert_eq!(app.fixed.as_ref().unwrap().reading.page(), last);
    assert_eq!(app.fixed.as_ref().unwrap().reading.preferences().zoom, 2);
    app.activate(Action::ReturnToLocation).unwrap();
    assert_eq!(app.fixed.as_ref().unwrap().reading.page(), 0);
    assert_eq!(app.fixed.as_ref().unwrap().reading.preferences().zoom, 0);
    app.save_library().unwrap();
    drop(app);
    let mut reopened = Reader::open(&fixture.root, &fixture.state, fonts()).unwrap();
    reopened.open_path(&book).unwrap();
    reopened.activate(Action::GoToPinnedPage).unwrap();
    assert_eq!(reopened.fixed.as_ref().unwrap().reading.page(), last);
    assert_eq!(
        reopened.fixed.as_ref().unwrap().reading.preferences().zoom,
        2
    );
}

#[test]
fn pinned_fixed_location_keeps_its_source_point_after_viewport_rotation() {
    let fixture = Fixture::new();
    let book = fixture.root.join("Pinned rotated pages.pdf");
    fs::write(&book, crate::fixed_session::tests::striped_pdf_bytes(6)).unwrap();
    let mut app = Reader::open(&fixture.root, &fixture.state, fonts()).unwrap();
    app.open_path(&book).unwrap();
    let pinned_page = app.fixed.as_ref().unwrap().reading.count() - 1;
    app.activate(Action::LastPage).unwrap();
    app.fixed.as_mut().unwrap().reading.set_zoom(2).unwrap();
    let pinned_point = app.fixed.as_ref().unwrap().reading.history_point().unwrap();
    app.activate(Action::PinCurrentPage).unwrap();

    app.fixed.as_mut().unwrap().reading.set_zoom(0).unwrap();
    app.activate(Action::FirstPage).unwrap();
    let fixed = &mut app.fixed.as_mut().unwrap().reading;
    let landscape = fixed
        .prepare_viewport(crate::session::ReadingViewport::LANDSCAPE)
        .unwrap();
    fixed.commit_viewport(landscape).unwrap();
    assert_eq!(
        app.reading_viewport(),
        crate::session::ReadingViewport::LANDSCAPE
    );
    let return_point = app.fixed.as_ref().unwrap().reading.history_point().unwrap();

    app.activate(Action::GoToPinnedPage).unwrap();
    let fixed = &app.fixed.as_ref().unwrap().reading;
    assert_eq!(fixed.page(), pinned_page);
    assert_eq!(fixed.preferences().zoom, 0);
    // The fit-page landscape view cannot scroll the pinned origin to the corner;
    // KOReader keeps the restored view inside the page, so the point stays shown.
    let anchor = fixed
        .point_in_resolved_crop(pinned_page, pinned_point)
        .unwrap();
    assert!(fixed.source_point_on_screen(anchor));
    {
        let fixed = &mut app.fixed.as_mut().unwrap().reading;
        let portrait = fixed
            .prepare_viewport(crate::session::ReadingViewport::PORTRAIT)
            .unwrap();
        fixed.commit_viewport(portrait).unwrap();
    }
    assert_eq!(
        app.reading_viewport(),
        crate::session::ReadingViewport::PORTRAIT
    );
    app.activate(Action::ReturnToLocation).unwrap();
    let fixed = &app.fixed.as_ref().unwrap().reading;
    assert_eq!(fixed.page(), 0);
    assert_eq!(fixed.preferences().zoom, 0);
    let anchor = fixed.point_in_resolved_crop(0, return_point).unwrap();
    assert!(fixed.source_point_on_screen(anchor));
}

#[test]
fn pinned_fixed_location_uses_a_changed_page_crop_and_keeps_the_anchor_visible() {
    let fixture = Fixture::new();
    let book = fixture.root.join("Pinned recropped pages.pdf");
    fs::write(&book, crate::fixed_session::tests::striped_pdf_bytes(6)).unwrap();
    let mut app = Reader::open(&fixture.root, &fixture.state, fonts()).unwrap();
    app.open_path(&book).unwrap();
    let pinned_page = app.fixed.as_ref().unwrap().reading.count() - 1;
    app.activate(Action::LastPage).unwrap();
    let pinned_point = app.fixed.as_ref().unwrap().reading.history_point().unwrap();
    app.activate(Action::PinCurrentPage).unwrap();

    let fixed = &mut app.fixed.as_mut().unwrap().reading;
    fixed.set_content_fit_target(true).unwrap();
    let size = fixed.page_viewport().unwrap().0;
    let mut seeds = crate::pdf_crop::Seeds::default();
    seeds.record(
        pinned_page,
        crate::pdf_crop::Seed::from_normalized(
            crate::fixed_text::PdfTextRect {
                x0: 0.15,
                y0: 0.12,
                x1: 0.85,
                y1: 0.88,
            },
            size,
        ),
    );
    fixed.load_crop_seeds(seeds).unwrap();
    let expected_point = fixed
        .point_in_resolved_crop(pinned_page, pinned_point)
        .unwrap();

    app.activate(Action::FirstPage).unwrap();
    app.activate(Action::GoToPinnedPage).unwrap();
    let fixed = &app.fixed.as_ref().unwrap().reading;
    assert_eq!(fixed.page(), pinned_page);
    assert!(fixed.preferences().content_fit.is_some());
    // KOReader restores the saved view and then keeps it inside the page area,
    // so a cropped page that fits the screen is centred, not pinned to its origin.
    assert!(fixed.source_point_on_screen(expected_point));
}

#[test]
fn holding_replace_pinned_location_confirms_removal_and_can_be_cancelled() {
    let fixture = Fixture::new();
    let mut app = Reader::open(&fixture.root, &fixture.state, fonts()).unwrap();
    app.open_path(&fixture.book).unwrap();
    app.activate(Action::PinCurrentPage).unwrap();
    let book = app.open_book_id().unwrap();
    let pinned = app.library.state(book).unwrap().pinned_position.clone();
    assert!(pinned.is_some());

    app.show(Screen::BookTools);
    app.reading_top = true;
    app.reading_bottom = true;
    app.reading_panel = Some(super::super::reading_bars::BarPanel::Pages);
    app.reveal_reading_button("Replace pinned location");
    let replace = app.reading_button("Replace pinned location");
    let hold = Input::LongTap(
        (replace.x + replace.w / 2) as f32,
        (replace.y + replace.h / 2) as f32,
    );

    assert_eq!(app.input(hold), Change::Partial);
    assert_eq!(app.pin_removal_confirmation, Some(book));
    assert_eq!(app.library.state(book).unwrap().pinned_position, pinned);
    assert_eq!(app.input(Input::PageBack), Change::Partial);
    assert_eq!(app.pin_removal_confirmation, None);
    assert_eq!(app.library.state(book).unwrap().pinned_position, pinned);

    assert_eq!(app.input(hold), Change::Partial);
    let confirm = app
        .pinned_location_removal_sheet()
        .button(primitive_ui::SheetAction::Confirm);
    assert_eq!(
        app.input(Input::Tap(
            (confirm.x + confirm.w / 2) as f32,
            (confirm.y + confirm.h / 2) as f32,
        )),
        Change::Partial
    );
    assert_eq!(app.pin_removal_confirmation, None);
    assert_eq!(app.library.state(book).unwrap().pinned_position, None);

    app.activate(Action::LastPage).unwrap();
    app.activate(Action::PinCurrentPage).unwrap();
    let replacement = app.current_position().unwrap();
    app.activate(Action::FirstPage).unwrap();
    assert_ne!(app.current_position(), Some(replacement.clone()));
    // Page jumps return to the book; reopen the Pages tools.
    app.show(Screen::BookTools);
    app.reading_top = true;
    app.reading_bottom = true;
    app.reading_panel = Some(super::super::reading_bars::BarPanel::Pages);
    app.reveal_reading_button("Replace pinned location");
    let replace = app.reading_button("Replace pinned location");
    assert_eq!(
        app.input(Input::Tap(
            (replace.x + replace.w / 2) as f32,
            (replace.y + replace.h / 2) as f32,
        )),
        Change::Partial
    );
    assert_eq!(
        app.library.state(book).unwrap().pinned_position,
        app.current_position()
    );
}
