use super::*;
use crate::app::tests::{Fixture, capture_test_screen};
use primitive_app::{App, Lifecycle};
use std::{fs, path::PathBuf, time::Duration};
pub(super) fn setup(f: &Fixture) -> Reader {
    let fonts = vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")];
    Reader::open(&f.root, &f.state, fonts).unwrap()
}

#[test]
fn current_statistics_summarize_book_session_today_progress_and_saved_marks() {
    let fixture = Fixture::new();
    let mut app = setup(&fixture);
    app.open_path(&fixture.book).unwrap();
    let id = app.open_book_id().unwrap();
    let wall = crate::mark_time::now().unwrap();
    let started = Instant::now();
    app.reading_history.discard_active();
    app.reading_history.remember_title(id, "Field notes");
    app.reading_history
        .set_page_at(Some((id, 2)), started, Some(wall));
    app.reading_history
        .set_page_at(None, started + Duration::from_secs(90), Some(wall + 90));
    app.library.state_mut(id).unwrap().reading_percent = Some(41);
    app.activate_reading_history(Command::Open(Some(id)))
        .unwrap();
    assert!(
        app.items()
            .iter()
            .any(|row| row.title == "Current statistics")
    );
    app.activate_reading_history(Command::Show(Page::CurrentStatistics))
        .unwrap();

    let rows = app.items();
    let detail = |title: &str| {
        rows.iter()
            .find(|row| row.title == title)
            .and_then(|row| row.detail.as_deref())
            .unwrap_or_else(|| panic!("missing current-statistics row: {title}"))
    };
    assert_eq!(detail("Reading session"), "00:01:30");
    assert!(!detail("Today").is_empty());
    assert_eq!(detail("Pages read this session"), "1");
    assert!(
        detail("Saved reading progress").contains("41%")
            || detail("Saved reading progress").contains("Page ")
    );
    assert_eq!(detail("Total tracked reading time"), "00:01:30");
    assert_eq!(detail("Bookmarks"), "0");
    assert_eq!(detail("Highlights"), "0");
    assert_eq!(detail("Notes"), "0");
    // KOReader's current book statistics also show today's pages and the start date.
    assert_eq!(detail("Pages read today"), "1");
    assert!(detail("Book start date").ends_with(" · today"));
    assert!(detail("Last read").ends_with(" · today"));
    assert!(rows.iter().any(|row| row.title == "Estimated finish"));
    // Distinct pages read, as a share of the book, and the estimate help.
    let distinct = detail("Distinct pages read");
    assert!(distinct.starts_with("1"), "{distinct}");
    assert!(rows.iter().any(|row| row.title == "About the estimates"));

    // A finished book shows when it was marked finished instead of estimates.
    app.library
        .state_mut(id)
        .unwrap()
        .set_status(crate::library::ReadingStatus::Finished);
    let rows = app.items();
    assert!(rows.iter().any(|row| {
        row.title == "Book marked as finished"
            && row
                .detail
                .as_deref()
                .is_some_and(|date| date != "Date not recorded")
    }));
    assert!(!rows.iter().any(|row| row.title == "Estimated finish"));
}

pub(super) fn seed(app: &mut Reader, id: u64, title: &str, day: Date, seconds: u64) {
    let wall = Zone::Local.range(day, 0).unwrap().0 + 10 * 3600;
    let now = Instant::now();
    app.reading_history.discard_active();
    app.reading_history.remember_title(id, title);
    app.reading_history
        .set_page_at(Some((id, 1)), now, Some(wall));
    app.reading_history.set_page_at(
        None,
        now + Duration::from_secs(seconds),
        Some(wall + seconds as i64),
    );
}
#[test]
fn calendar_daily_book_filters_and_settings_preserve_the_reading_position() {
    let fixture = Fixture::new();
    let mut app = setup(&fixture);
    app.open_path(&fixture.book).unwrap();
    let id = app.open_book_id().unwrap();
    let before = app.current_position().unwrap();
    let today = Date::today();
    seed(&mut app, id, "Field notes", today, 90);
    seed(&mut app, 123, "Geometry notebook", today, 30);
    seed(&mut app, id, "Field notes", today.add_days(-1).unwrap(), 60);
    app.activate(Action::ReadingHistory(Command::Open(Some(id))))
        .unwrap();
    assert_eq!(app.history_view.book, Some(id));
    assert!(app.items().iter().any(|r| r.title == "Calendar"));
    capture_test_screen(&app, &app.fonts, "READER_STATS_SUMMARY_SCREEN", false);
    app.activate_reading_history(Command::Show(Page::Calendar))
        .unwrap();
    capture_test_screen(&app, &app.fonts, "READER_STATS_CALENDAR_SCREEN", false);
    let offset = (today.first().weekday() + 7 - app.reading_history.options().week_start) % 7;
    let rect = cell(usize::from(offset + today.day - 1));
    assert_eq!(
        app.input(Input::Tap((rect.x + 20) as f32, (rect.y + 20) as f32)),
        Change::Partial
    );
    assert_eq!(app.screen, Screen::ReadingHistory(Page::Day(today)));
    capture_test_screen(&app, &app.fonts, "READER_STATS_DAY_SCREEN", false);
    app.activate_reading_history(Command::Show(Page::BookDay(today, id)))
        .unwrap();
    assert!(
        app.items()
            .iter()
            .any(|row| row.title == "Continue reading")
    );
    capture_test_screen(&app, &app.fonts, "READER_STATS_BOOK_DAY_SCREEN", false);
    app.history_back();
    let next = app.history_view.month.add_months(1).unwrap();
    app.activate_reading_history(Command::Show(Page::Calendar))
        .unwrap();
    app.activate_reading_history(Command::Month(1)).unwrap();
    assert_ne!(app.history_view.month, next);
    let options = Options {
        future_months: true,
        ..app.reading_history.options()
    };
    app.activate_reading_history(Command::Configure(options))
        .unwrap();
    capture_test_screen(&app, &app.fonts, "READER_STATS_OPTIONS_SCREEN", false);
    app.activate_reading_history(Command::Show(Page::Calendar))
        .unwrap();
    app.input(Input::PageForward);
    assert_eq!(app.history_view.month, next);
    app.input(Input::PageBack);
    assert_eq!(app.history_view.month, today.first());
    app.activate_reading_history(Command::Month(2)).unwrap();
    assert!(app.history_view.month > today.first());
    app.activate_reading_history(Command::Configure(Options {
        future_months: false,
        ..app.reading_history.options()
    }))
    .unwrap();
    assert_eq!(app.history_view.month, today.first());
    app.activate_reading_history(Command::Show(Page::Daily))
        .unwrap();
    capture_test_screen(&app, &app.fonts, "READER_STATS_DAILY_SCREEN", false);
    assert_eq!(app.items().len(), 2);
    app.activate_reading_history(Command::Filter(None)).unwrap();
    assert_eq!(app.reading_history.summary(None, None).books, 2);
    app.activate_reading_history(Command::Show(Page::Books))
        .unwrap();
    capture_test_screen(&app, &app.fonts, "READER_STATS_BOOKS_SCREEN", false);
    assert!(app.items().iter().any(|r| r.title == "Geometry notebook"));
    app.history_back();
    app.history_back();
    assert_eq!(app.screen, Screen::Book);
    assert_eq!(app.current_position().unwrap(), before);
    app.save().unwrap();
    let restored = setup(&fixture);
    assert_eq!(restored.reading_history.summary(None, None).seconds, 180);
}

#[test]
fn reading_time_range_drills_into_books_and_returns_to_the_same_report_page() {
    let fixture = Fixture::new();
    let mut app = setup(&fixture);
    app.open_path(&fixture.book).unwrap();
    let id = app.open_book_id().unwrap();
    let title = app.active.as_ref().unwrap().entry.title.clone();
    let original_position = app.current_position().unwrap();
    let today = Date::today();
    for week in 0..14 {
        seed(
            &mut app,
            id,
            &title,
            today.add_days(-7 * week).unwrap(),
            70 + week as u64 * 2,
        );
    }
    seed(&mut app, 54, "Harbor Notebook", today, 85);
    seed(&mut app, 75, "Letters from the Coast", today, 35);
    app.save().unwrap();
    let journal = fixture.root.join("reading-history.json");
    let before = fs::read(&journal).unwrap();

    let tap = |app: &mut Reader, index: usize| {
        let rect = app.list_geometry().row(index);
        assert_eq!(
            app.input(Input::Tap((rect.x + 20) as f32, (rect.y + 20) as f32)),
            Change::Partial
        );
    };
    let tap_row = |app: &mut Reader, title: &str| {
        let index = app
            .list_window()
            .1
            .iter()
            .position(|row| row.title == title)
            .unwrap();
        tap(app, index);
    };
    app.activate_reading_history(Command::Open(None)).unwrap();
    tap_row(&mut app, "Time range");
    capture_test_screen(&app, &app.fonts, "READER_STATS_TIME_RANGE_SCREEN", false);
    assert_report_feedback(&app, app.list_geometry().row(0));
    tap_row(&mut app, "Books by week");
    let week = app.list_window().1[0].title.clone();
    assert_eq!(app.list_window().0, 14);
    assert_eq!(
        app.list_window().1[0].detail.as_deref(),
        Some("00:03:10 · 3 screens · 3 books")
    );
    capture_test_screen(&app, &app.fonts, "READER_STATS_WEEKLY_SCREEN", false);
    let rect = app.list_geometry().row(0);
    assert_report_feedback(&app, rect);
    tap(&mut app, 0);
    assert_eq!(app.list_window().1[0].title, week);
    assert_eq!(app.list_window().1.len(), 4);
    capture_test_screen(&app, &app.fonts, "READER_STATS_PERIOD_BOOKS_SCREEN", false);
    capture_test_screen(
        &app,
        &app.fonts,
        "READER_STATS_PERIOD_BOOKS_DARK_SCREEN",
        true,
    );
    assert_report_feedback(&app, app.list_geometry().row(1));
    tap_row(&mut app, "Harbor Notebook");
    let details = app.items();
    assert_eq!(details[0].title, "Harbor Notebook");
    assert_eq!(details[1].detail.as_deref(), Some("00:01:25"));
    assert!(!details.iter().any(|row| row.title == "Continue reading"));
    app.history_back();
    tap_row(&mut app, &title);
    capture_test_screen(&app, &app.fonts, "READER_STATS_PERIOD_BOOK_SCREEN", false);
    assert!(
        app.items()
            .iter()
            .any(|row| row.title == "Continue reading")
    );
    app.history_back();
    app.history_back();
    assert_eq!(app.input(Input::PageForward), Change::Partial);
    let later = app.list_window().1[0].title.clone();
    tap(&mut app, 0);
    app.history_back();
    assert_eq!(app.list_page, 1);
    assert_eq!(app.list_window().1[0].title, later);
    app.history_back();
    tap_row(&mut app, "Books by month");
    assert!(app.list_window().0 >= 3);
    capture_test_screen(&app, &app.fonts, "READER_STATS_MONTHLY_SCREEN", false);
    app.history_back();
    app.history_back();

    app.activate_reading_history(Command::Filter(Some(id)))
        .unwrap();
    tap_row(&mut app, "Time range");
    assert!(
        app.items()
            .iter()
            .any(|row| row.detail.as_deref() == Some("Book filter"))
    );
    tap_row(&mut app, "Books by week");
    tap(&mut app, 0);
    assert_eq!(app.items().len(), 2);
    assert_eq!(app.items()[1].title, title);
    for _ in 0..4 {
        app.history_back();
    }
    assert_eq!(app.screen, Screen::Book);
    assert_eq!(app.current_position().unwrap(), original_position);
    app.save().unwrap();
    assert_eq!(fs::read(journal).unwrap(), before);
}

fn assert_report_feedback(app: &Reader, rect: Rect) {
    let paths: Vec<_> = app.fonts.iter().map(|p| p.display().to_string()).collect();
    let mut canvas = Canvas::new(WIDTH, HEIGHT, &paths).unwrap();
    let normal = primitive_app::frame(app, &mut canvas, false);
    let pressed = Lifecycle::default()
        .press_feedback(
            app,
            &mut canvas,
            Input::Tap((rect.x + 20) as f32, (rect.y + 20) as f32),
            false,
        )
        .unwrap();
    assert!(normal != pressed);
    for (index, (a, b)) in normal.iter().zip(&pressed).enumerate() {
        if a != b {
            assert!(rect.contains(
                (index % WIDTH as usize) as f32,
                (index / WIDTH as usize) as f32
            ));
        }
    }
}
#[test]
fn calendar_day_and_shared_setting_controls_reverse_only_their_registered_rectangles() {
    let fixture = Fixture::new();
    let mut app = setup(&fixture);
    let today = Date::today();
    seed(&mut app, 1, "Field notes", today, 90);
    app.activate_reading_history(Command::Open(None)).unwrap();
    app.activate_reading_history(Command::Show(Page::Calendar))
        .unwrap();
    let offset = (today.first().weekday() + 7 - app.reading_history.options().week_start) % 7;
    let day = cell(usize::from(offset + today.day - 1));
    fn feedback(app: &Reader, rect: Rect) {
        let fonts: Vec<_> = app
            .fonts
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        let mut canvas = Canvas::new(WIDTH, HEIGHT, &fonts).unwrap();
        let normal = primitive_app::frame(app, &mut canvas, false);
        let pressed = Lifecycle::default()
            .press_feedback(
                app,
                &mut canvas,
                Input::Tap((rect.x + 20) as f32, (rect.y + 20) as f32),
                false,
            )
            .unwrap();
        let mut changes = 0;
        for (i, (&a, &b)) in normal.iter().zip(&pressed).enumerate() {
            if a != b {
                assert!(rect.contains((i % WIDTH as usize) as f32, (i / WIDTH as usize) as f32));
                changes += 1;
            }
        }
        assert!(changes > 100);
    }
    feedback(&app, day);
    app.activate_reading_history(Command::Show(Page::Day(today)))
        .unwrap();
    feedback(&app, PREVIOUS);
    feedback(&app, Rect::new(40, RUN_Y, 1184, 96));
    app.activate_reading_history(Command::Show(Page::Options))
        .unwrap();
    feedback(
        &app,
        Rect::new(
            super::super::LIST_X,
            super::super::LIST_Y,
            WIDTH as i32 - 2 * super::super::LIST_X,
            super::super::ROW_HEIGHT,
        ),
    );
}
#[test]
fn sleep_usb_and_finished_book_filter_leave_only_eligible_reading_sessions() {
    let fixture = Fixture::new();
    let mut app = setup(&fixture);
    app.open_path(&fixture.book).unwrap();
    let id = app.open_book_id().unwrap();
    app.reading_history
        .configure(
            Options {
                freeze_finished: true,
                ..app.reading_history.options()
            },
            Instant::now(),
            crate::mark_time::now(),
        )
        .unwrap();
    app.library
        .state_mut(id)
        .unwrap()
        .set_status(crate::library::ReadingStatus::Finished);
    app.update_stats_activity(Instant::now());
    assert!(app.reading_history.deadline().is_none());
    assert!(app.stats.deadline().is_none());
    app.input(Input::Sleep);
    assert!(!app.stats_awake);
    assert!(app.reading_history.deadline().is_none());
    app.input(Input::Wake);
    assert!(app.reading_history.deadline().is_none());
    app.reading_history
        .configure(
            Options {
                freeze_finished: false,
                ..app.reading_history.options()
            },
            Instant::now(),
            crate::mark_time::now(),
        )
        .unwrap();
    app.update_stats_activity(Instant::now());
    assert!(app.reading_history.deadline().is_some());
    assert!(app.stats.deadline().is_some());
    app.reading_history
        .configure(
            Options {
                enabled: false,
                ..app.reading_history.options()
            },
            Instant::now(),
            crate::mark_time::now(),
        )
        .unwrap();
    app.update_stats_activity(Instant::now());
    assert!(app.stats.deadline().is_none());
    assert!(app.reading_history.deadline().is_none());
    app.reading_history
        .configure(
            Options {
                enabled: true,
                ..app.reading_history.options()
            },
            Instant::now(),
            crate::mark_time::now(),
        )
        .unwrap();
    app.reading_history.discard_active();
    app.storage_returned().unwrap();
    assert!(app.reading_history.deadline().is_some());
}
#[test]
#[ignore = "Requires a privately selected list containing authorized original EPUB and PDF documents"]
fn original_documents_keep_their_positions_while_browsing_dated_statistics() {
    let list = PathBuf::from(std::env::var_os("READER_STATS_ORIGINAL_LIST").unwrap());
    let root = PathBuf::from(std::env::var_os("READER_STATS_ORIGINAL_ROOT").unwrap());
    let state = PathBuf::from(std::env::var_os("READER_STATS_ORIGINAL_STATE").unwrap());
    let fonts: Vec<_> =
        std::env::split_paths(&std::env::var_os("READER_STATS_ORIGINAL_FONTS").unwrap()).collect();
    fs::create_dir_all(&state).unwrap();
    let paths: Vec<_> = fs::read_to_string(list)
        .unwrap()
        .lines()
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .collect();
    assert!(paths.len() >= 2);
    for (i, path) in paths.iter().enumerate() {
        let bytes = fs::read(path).unwrap();
        let profile = state.join(i.to_string());
        fs::create_dir_all(&profile).unwrap();
        let mut app = Reader::open(&root, &profile.join("library.json"), fonts.clone()).unwrap();
        app.open_path(path).unwrap();
        let id = app.open_book_id().unwrap();
        let before = app.library.state(id).unwrap().position.clone();
        let day = Date::today().add_days(-1).unwrap();
        seed(&mut app, id, "Original document", day, 90);
        app.activate_reading_history(Command::Open(Some(id)))
            .unwrap();
        app.activate_reading_history(Command::Show(Page::Progress))
            .unwrap();
        assert_eq!(app.screen, Screen::ReadingHistory(Page::Progress));
        let report = app
            .reading_history
            .progress(crate::mark_time::now(), Zone::Local)
            .unwrap();
        assert_eq!(report.week_totals(), (90, 1));
        assert_eq!(app.input(Input::PageForward), Change::Partial);
        assert_eq!(app.screen, Screen::ReadingHistory(Page::Summary));
        app.activate_reading_history(Command::Show(Page::Calendar))
            .unwrap();
        app.activate_reading_history(Command::Show(Page::Day(day)))
            .unwrap();
        app.history_back();
        app.history_back();
        app.history_back();
        assert!(matches!(app.screen, Screen::Book | Screen::Fixed));
        assert_eq!(app.library.state(id).unwrap().position, before);
        app.save().unwrap();
        assert_eq!(app.reading_history.summary(Some(id), None).seconds, 90);
        assert_eq!(fs::read(path).unwrap(), bytes);
    }
}

#[test]
fn page_buttons_browse_long_day_lists_before_changing_the_day() {
    let fixture = Fixture::new();
    let mut app = setup(&fixture);
    let today = Date::today();
    for id in 1..=9 {
        seed(&mut app, id, &format!("Notebook {id}"), today, 30);
    }
    app.activate_reading_history(Command::Open(None)).unwrap();
    app.activate_reading_history(Command::Show(Page::Day(today)))
        .unwrap();
    app.input(Input::PageForward);
    assert_eq!(app.history_view.run_page, 1);
    assert_eq!(app.screen, Screen::ReadingHistory(Page::Day(today)));
    app.input(Input::PageBack);
    assert_eq!(app.history_view.run_page, 0);
    app.input(Input::PageBack);
    assert_eq!(
        app.screen,
        Screen::ReadingHistory(Page::Day(today.add_days(-1).unwrap()))
    );
}

#[test]
fn stock_time_ranges_drill_down_and_return_to_the_same_date_list() {
    let fixture = Fixture::new();
    let mut app = setup(&fixture);
    app.open_path(&fixture.book).unwrap();
    let id = app.open_book_id().unwrap();
    let title = app.active.as_ref().unwrap().entry.title.clone();
    let position = app.current_position();
    let today = Date::today();
    for day in 0..20 {
        seed(
            &mut app,
            id,
            &title,
            today.add_days(-day).unwrap(),
            40 + day as u64 * 2,
        );
    }
    seed(&mut app, 57, "Archive notebook", today, 65);
    app.save().unwrap();
    let journal = fixture.root.join("reading-history.json");
    let persisted = fs::read(&journal).unwrap();

    let tap = |app: &mut Reader, label: &str| {
        let index = app
            .list_window()
            .1
            .iter()
            .position(|row| row.title == label)
            .unwrap();
        let rect = app.list_geometry().row(index);
        assert_eq!(
            app.input(Input::Tap((rect.x + 20) as f32, (rect.y + 20) as f32)),
            Change::Partial
        );
    };
    app.activate_reading_history(Command::Open(Some(id)))
        .unwrap();
    tap(&mut app, "Time range");
    capture_test_screen(&app, &app.fonts, "READER_STATS_ROLLING_MENU", false);
    for range in [
        "Last week",
        "Last month by day",
        "Last year by day",
        "Last year by week",
        "All stats by month",
    ] {
        assert!(app.items().iter().any(|row| row.title == range));
    }
    tap(&mut app, "Last month by day");
    assert_eq!(app.list_window().0, 20);
    capture_test_screen(&app, &app.fonts, "READER_STATS_ROLLING_DAYS", false);
    assert_eq!(app.input(Input::PageForward), Change::Partial);
    let day = app.list_window().1[0].title.clone();
    tap(&mut app, &day);
    tap(&mut app, &title);
    assert!(
        app.items()
            .iter()
            .any(|row| row.title == "Continue reading")
    );
    app.history_back();
    app.history_back();
    assert_eq!(app.list_page, 1);
    assert_eq!(app.list_window().1[0].title, day);
    app.history_back();

    tap(&mut app, "Last year by week");
    let week = app.list_window().1[0].title.clone();
    tap(&mut app, &week);
    tap(&mut app, &today.label());
    assert_eq!(app.items().len(), 2);
    app.history_back();
    app.history_back();
    app.history_back();
    tap(&mut app, "All books");
    assert!(
        app.items()
            .iter()
            .any(|row| row.title == "Archive notebook")
    );
    tap(&mut app, "Archive notebook");
    assert_eq!(app.items()[1].detail.as_deref(), Some("00:01:05"));
    for _ in 0..4 {
        app.history_back();
    }
    assert_eq!(app.screen, Screen::Book);
    assert_eq!(app.current_position(), position);
    app.save().unwrap();
    assert_eq!(fs::read(journal).unwrap(), persisted);
}

#[test]
fn period_statistics_reset_holds_book_rows_confirms_and_refreshes_the_report() {
    let fixture = Fixture::new();
    let mut app = setup(&fixture);
    app.open_path(&fixture.book).unwrap();
    let original = fs::read(&fixture.book).unwrap();
    let position = app.current_position();
    let id = app.open_book_id().unwrap();
    let title = app.active.as_ref().unwrap().entry.title.clone();
    let today = Date::today();
    let yesterday = today.add_days(-1).unwrap();
    seed(&mut app, id, &title, yesterday, 70);
    seed(&mut app, id, &title, today, 45);
    seed(&mut app, 57, "Archive notebook", today, 65);
    app.save().unwrap();
    let journal = fixture.root.join("reading-history.json");
    let persisted = fs::read(&journal).unwrap();
    let press = |app: &mut Reader, label: &str, held| {
        let index = app
            .list_window()
            .1
            .iter()
            .position(|row| row.title == label)
            .unwrap();
        let rect = app.list_geometry().row(index);
        let point = ((rect.x + 20) as f32, (rect.y + 20) as f32);
        let input = if held {
            Input::LongTap(point.0, point.1)
        } else {
            Input::Tap(point.0, point.1)
        };
        assert_eq!(app.input(input), Change::Partial);
    };
    app.activate_reading_history(Command::Open(None)).unwrap();
    press(&mut app, "Time range", false);
    press(&mut app, "Last week", false);
    let label = crate::reading_stats::history::report::Range::LastWeek.date_label(today);
    press(&mut app, &label, false);
    press(&mut app, &title, true);
    assert_eq!(app.screen, Screen::ReadingHistory(Page::ConfirmPeriodReset));
    capture_test_screen(&app, &app.fonts, "READER_STATS_PERIOD_RESET", false);
    press(&mut app, "Cancel", false);
    assert_eq!(fs::read(&journal).unwrap(), persisted);
    press(&mut app, &title, true);
    press(&mut app, "Reset statistics for this period", false);
    assert!(!app.items().iter().any(|row| row.title == title));
    assert!(
        app.items()
            .iter()
            .any(|row| row.title == "Archive notebook")
    );
    assert_eq!(app.reading_history.summary(Some(id), None).seconds, 70);
    app.history_back();
    assert_eq!(
        app.list_window().1[0].detail.as_deref(),
        Some("00:01:05 · 1 screen")
    );
    app.history_back();
    press(&mut app, "Books by month", false);
    press(&mut app, &yesterday.month_label(), false);
    press(&mut app, &title, true);
    press(&mut app, "Reset statistics for this period", false);
    assert_eq!(app.reading_history.summary(Some(id), None).seconds, 0);
    assert_eq!(app.reading_history.summary(Some(57), None).seconds, 65);
    for _ in 0..4 {
        app.history_back();
    }
    assert_eq!(app.screen, Screen::Book);
    assert_eq!(app.current_position(), position);
    app.save().unwrap();
    let restored = setup(&fixture);
    assert_eq!(restored.reading_history.summary(None, None).seconds, 65);
    assert_eq!(fs::read(&fixture.book).unwrap(), original);
}
