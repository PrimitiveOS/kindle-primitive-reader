use super::*;
fn temp(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "reader-history-{name}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ))
}
fn stamp(value: &str) -> i64 {
    crate::mark_time::parse(value.as_bytes()).unwrap()
}
pub(super) fn fixture(name: &str) -> (History, Instant, i64, PathBuf) {
    let dir = temp(name);
    fs::create_dir_all(&dir).unwrap();
    let history = History::load(dir.join("history.json"), BTreeMap::from([(99, 1234)]));
    (history, Instant::now(), stamp("2026-01-31T23:59:30Z"), dir)
}

#[test]
fn fixed_page_read_count_deduplicates_pages_and_respects_spread_spans() {
    let (mut history, _, _, dir) = fixture("fixed-pages-read");
    history.data.visits = vec![
        Visit {
            book: 7,
            page: 5,
            fixed_page_span: Some(2),
            start: None,
            seconds: 10,
            fractional_millis: 0,
            reflow_chapter: None,
            id: 1,
        },
        Visit {
            book: 7,
            page: 6,
            fixed_page_span: Some(2),
            start: None,
            seconds: 10,
            fractional_millis: 0,
            reflow_chapter: None,
            id: 2,
        },
        Visit {
            book: 7,
            page: 8,
            fixed_page_span: Some(2),
            start: None,
            seconds: 10,
            fractional_millis: 0,
            reflow_chapter: None,
            id: 3,
        },
        Visit {
            book: 7,
            page: 99,
            fixed_page_span: None,
            start: None,
            seconds: 10,
            fractional_millis: 0,
            reflow_chapter: None,
            id: 4,
        },
    ];

    let counts = history.fixed_page_read_counts(&[(7, 8), (8, 8)]);
    assert_eq!(counts.get(&7), Some(&3));
    assert_eq!(counts.get(&8), Some(&0));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn current_session_summary_projects_and_checkpoints_active_page_dwell_once() {
    let (mut history, start, wall, dir) = fixture("current-session-projection");
    history.begin_session(Some(wall));
    history.set_page_at(Some((7, 3)), start, Some(wall));
    let projected_at = start + Duration::from_secs(90);

    let live = history.current_session_summary(7, projected_at);
    assert_eq!((live.seconds, live.screens), (90, 1));
    assert_eq!(history.active_unrecorded_seconds(7, projected_at), 90);

    history.save(projected_at, Some(wall + 90), true).unwrap();
    let checkpointed = history.current_session_summary(7, projected_at);
    assert_eq!((checkpointed.seconds, checkpointed.screens), (90, 1));
    assert_eq!(history.active_unrecorded_seconds(7, projected_at), 0);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn concurrent_history_saves_conflict_without_replacing_the_first_commit() {
    let (first, now, wall, dir) = fixture("concurrent-journal");
    let path = dir.join("history.json");
    let second = History::load(path.clone(), BTreeMap::from([(99, 1234)]));
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
    let save = |mut history: History, min_seconds| {
        let barrier = barrier.clone();
        std::thread::spawn(move || {
            barrier.wait();
            history.configure(
                Options {
                    min_seconds,
                    ..Options::default()
                },
                now,
                Some(wall),
            )
        })
    };
    let first = save(first, 7);
    let second = save(second, 9);
    let results = [first.join().unwrap(), second.join().unwrap()];
    assert_eq!(results.iter().filter(|result| result.is_ok()).count(), 1);
    assert!(
        results
            .into_iter()
            .find_map(Result::err)
            .unwrap()
            .to_string()
            .contains("changed on disk")
    );
    assert!(matches!(
        History::load(path, BTreeMap::new()).options().min_seconds,
        7 | 9
    ));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn duration_limits_preserve_two_hour_visits_in_storage_and_backups() {
    let (mut history, now, wall, dir) = fixture("two-hour-visit");
    let at = |seconds| now + Duration::from_secs(seconds);
    let limits = Options {
        min_seconds: 0,
        max_seconds: 7200,
        ..Options::default()
    };
    history.configure(limits, now, Some(wall)).unwrap();
    history.set_page_at(Some((1, 1)), at(0), Some(wall));
    history.set_page_at(Some((1, 2)), at(0), Some(wall)); // zero time
    history.set_page_at(Some((1, 3)), at(1), Some(wall + 1));
    history.save(at(61), Some(wall + 61), false).unwrap();
    history.set_page_at(None, at(8001), Some(wall + 8001));
    assert_eq!(
        history
            .data
            .visits
            .iter()
            .map(|v| v.seconds)
            .collect::<Vec<_>>(),
        [1, 7200]
    );
    history
        .configure(Options::default(), at(8001), Some(wall + 8001))
        .unwrap();
    let path = dir.join("history.json");
    let saved = backup_value(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(saved["visits"][1]["seconds"], 7200);
    let restored = History::load(path, BTreeMap::new());
    assert_eq!(restored.options(), Options::default());
    assert_eq!(restored.summary(None, None).seconds, 7201);
    assert_eq!(restored.summary(None, None).capped_seconds, 121);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn fractional_duration_limits_migrate_from_legacy_options_and_cap_saved_visits() {
    let mut legacy: Options =
        serde_json::from_str(r#"{"enabled":true,"min_seconds":5,"max_seconds":120}"#).unwrap();
    assert_eq!(legacy.min_duration_millis(), 5000);
    assert_eq!(legacy.max_duration_millis(), 120_000);
    legacy.set_min_duration_millis(1500);
    legacy.set_max_duration_millis(2500);
    assert!(legacy.duration_limits_valid());

    let (mut history, now, wall, dir) = fixture("fractional-duration-limit");
    history.configure(legacy, now, Some(wall)).unwrap();
    history.set_page_at(Some((1, 1)), now, Some(wall));
    history.set_page_at(None, now + Duration::from_secs(3), Some(wall + 3));
    let visit = &history.data.visits[0];
    assert_eq!(visit.seconds, 2);
    assert_eq!(visit.fractional_millis, 500);
    assert_eq!(history.summary(Some(1), None).seconds, 2);
    assert_eq!(history.summary(Some(1), None).capped_seconds, 2);

    history
        .save(now + Duration::from_secs(3), Some(wall + 3), true)
        .unwrap();
    let bytes = fs::read(&history.path).unwrap();
    let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(json["options"]["min_seconds"], 1);
    assert_eq!(json["options"]["min_duration_ms"], 1500);
    assert_eq!(json["options"]["max_seconds"], 2);
    assert_eq!(json["options"]["max_duration_ms"], 2500);
    assert_eq!(json["visits"][0]["seconds"], 2);
    assert_eq!(json["visits"][0]["fractional_millis"], 500);

    let restored = History::load(history.path.clone(), BTreeMap::new());
    assert_eq!(restored.options().min_duration_millis(), 1500);
    assert_eq!(restored.options().max_duration_millis(), 2500);
    assert_eq!(restored.visits()[0].duration_millis(), 2500);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn duration_limits_accept_stock_independent_bounds_and_legacy_saved_values() {
    let (mut history, now, wall, dir) = fixture("independent-duration-limits");
    let at = |seconds| now + Duration::from_secs(seconds);
    history
        .configure(
            Options {
                min_seconds: 120,
                max_seconds: 10,
                ..Options::default()
            },
            now,
            Some(wall),
        )
        .unwrap();
    history.set_page_at(Some((1, 1)), at(0), Some(wall));
    history.set_page_at(Some((1, 2)), at(10), Some(wall + 10));
    assert_eq!(history.summary(None, None).seconds, 0);
    history.set_page_at(None, at(21), Some(wall + 21));
    assert_eq!(history.summary(None, None).seconds, 10);
    let legacy = Options {
        min_seconds: 180,
        max_seconds: 1800,
        ..Options::default()
    };
    history.configure(legacy, at(21), Some(wall + 21)).unwrap();
    let path = dir.join("history.json");
    assert!(backup_value(&fs::read(&path).unwrap()).is_ok());
    assert_eq!(History::load(path, BTreeMap::new()).options(), legacy);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn filters_rereads_checkpoints_and_undated_legacy_totals_are_distinct() {
    let (mut h, t, w, dir) = fixture("filters");
    let at = |s| t + Duration::from_secs(s);
    h.set_page_at(Some((1, 10)), at(0), Some(w));
    h.set_page_at(Some((1, 11)), at(4), Some(w + 4)); // skim
    h.set_page_at(Some((1, 12)), at(9), Some(w + 9)); // exactly minimum
    assert_eq!(h.summary(None, None).seconds, 5);
    h.save(at(69), Some(w + 69), false).unwrap();
    h.save(at(129), Some(w + 129), false).unwrap();
    h.set_page_at(Some((1, 11)), at(309), Some(w + 309)); // exactly120, not300
    h.set_page_at(None, at(339), Some(w + 339)); // reread30
    assert_eq!(
        h.summary(None, None),
        Summary {
            seconds: 155,
            screens: 2,
            capped_seconds: 155,
            books: 1
        }
    );
    h.set_page_at(Some((1, 12)), at(340), Some(w + 340));
    h.set_page_at(None, at(460), Some(w + 460));
    assert_eq!(h.summary(None, None).seconds, 275);
    assert_eq!(h.summary(None, None).capped_seconds, 155);
    assert_eq!(h.prior(None), 1234);
    assert_eq!(
        h.days(None, Zone::Fixed(0))
            .values()
            .map(|s| s.seconds)
            .sum::<u64>(),
        275
    );
    h.save(at(460), Some(w + 460), true).unwrap();
    let restored = History::load(dir.join("history.json"), BTreeMap::from([(99, 9999)]));
    assert_eq!(restored.prior(None), 1234);
    assert_eq!(restored.summary(None, None), h.summary(None, None));
    fs::remove_dir_all(dir).unwrap();
}
#[test]
fn daily_start_totals_and_midnight_clipped_calendar_match_separate_reference_queries() {
    let (mut h, t, w, dir) = fixture("midnight");
    h.set_page_at(Some((1, 1)), t, Some(w));
    h.set_page_at(None, t + Duration::from_secs(90), Some(w + 90));
    let jan = Date::new(2026, 1, 31).unwrap();
    let feb = jan.add_days(1).unwrap();
    assert_eq!(h.days(None, Zone::Fixed(0))[&jan].seconds, 90);
    assert!(!h.days(None, Zone::Fixed(0)).contains_key(&feb));
    assert_eq!(h.day_seconds(jan, None, Zone::Fixed(0)), 30);
    assert_eq!(h.day_seconds(feb, None, Zone::Fixed(0)), 60);
    assert_eq!(h.hourly(jan, None, Zone::Fixed(0))[23], 30);
    assert_eq!(h.hourly(feb, None, Zone::Fixed(0))[0], 60);
    // A UTC+7 display groups the same unchanged instants into February.
    assert_eq!(h.days(None, Zone::Fixed(7 * 3600))[&feb].seconds, 90);
    // A04:00 calendar origin assigns the after-midnight minute to January31.
    h.data.options.day_start = 240;
    assert_eq!(h.day_seconds(jan, None, Zone::Fixed(0)), 90);
    assert_eq!(h.day_seconds(feb, None, Zone::Fixed(0)), 0);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn shifted_calendar_windows_split_visits_at_a_fractional_zone_boundary() {
    let (mut history, t, _, dir) = fixture("fractional-zone");
    let zone = Zone::Fixed(5 * 3600 + 45 * 60);
    let wall = stamp("2026-01-31T22:14:50Z");
    let jan = Date::new(2026, 1, 31).unwrap();
    let feb = jan.add_days(1).unwrap();
    history.data.options.day_start = 4 * 60;
    history.set_page_at(Some((1, 1)), t, Some(wall));
    history.set_page_at(None, t + Duration::from_secs(90), Some(wall + 90));

    // The visit begins at 03:59:50 on February 1, before the configured
    // 04:00 boundary. Daily history retains the start date, while the
    // calendar, timeline and hourly histogram split the same saved interval.
    assert_eq!(history.days(None, zone)[&feb].seconds, 90);
    assert_eq!(
        history.calendar_month(jan.first(), None, zone)[&jan].seconds,
        10
    );
    assert_eq!(history.calendar_month(feb, None, zone)[&feb].seconds, 80);
    assert_eq!(history.day_seconds(jan, None, zone), 10);
    assert_eq!(history.day_seconds(feb, None, zone), 80);
    assert_eq!(history.hourly(jan, None, zone)[23], 10);
    assert_eq!(history.hourly(feb, None, zone)[0], 80);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn timeline_minutes_month_shift_and_ranked_books_use_independent_saved_choices() {
    let (mut h, now, _, dir) = fixture("minute-origin");
    let zone = Zone::Fixed(5 * 3600 + 45 * 60);
    let jan = Date::new(2026, 1, 31).unwrap();
    let feb = jan.add_days(1).unwrap();
    let boundary = zone.range(feb, 260).unwrap().0; // 04:20 local
    let first = boundary - 10;
    for (i, (id, wall, seconds)) in [
        (7, first, 80u64),
        (4, boundary + 200, 40),
        (2, boundary + 290, 40),
        (4, boundary + 3600 - 15, 30),
    ]
    .into_iter()
    .enumerate()
    {
        let start = now + Duration::from_secs(i as u64 * 300);
        h.set_page_at(Some((id, 1)), start, Some(wall));
        h.set_page_at(
            None,
            start + Duration::from_secs(seconds),
            Some(wall + seconds as i64),
        );
    }

    // A missing switch in an older journal preserves its existing shifted calendar.
    let legacy: Options = serde_json::from_str(r#"{"day_start":260}"#).unwrap();
    assert!(legacy.calendar_uses_shift());
    assert_eq!(legacy.calendar_book_spans, 3);
    h.data.options = Options {
        shift_calendar: Some(false),
        ..legacy
    };
    assert_eq!(h.first_calendar_day(None, zone), Some(feb));
    assert_eq!(zone.date_with_origin(first, 260), Some(jan));
    assert_eq!(zone.date_with_origin(boundary, 260), Some(feb));
    assert_eq!(h.days(None, zone)[&feb].seconds, 190);
    assert!(h.calendar_month(jan.first(), None, zone).is_empty());
    let month = h.calendar_month(feb, None, zone);
    assert_eq!(month[&feb].books, [7, 4, 2]);
    assert_eq!(month[&feb].seconds, 190);
    assert_eq!((month[&feb].hours[4], month[&feb].hours[5]), (160, 30));
    assert_eq!(h.day_seconds(jan, None, zone), 10);
    let hourly = h.hourly(feb, None, zone);
    assert_eq!((hourly[0], hourly[1]), (165, 15));

    let later = now + Duration::from_secs(1500);
    h.configure(
        Options {
            shift_calendar: Some(true),
            calendar_book_spans: 5,
            ..legacy
        },
        later,
        Some(boundary + 6_000),
    )
    .unwrap();
    let mut h = History::load(dir.join("history.json"), BTreeMap::new());
    assert_eq!(h.first_calendar_day(None, zone), Some(jan));
    assert_eq!(h.first_calendar_day(Some(2), zone), Some(feb));
    assert_eq!(h.calendar_month(jan.first(), None, zone)[&jan].books, [7]);
    assert_eq!(h.calendar_month(feb, None, zone)[&feb].books, [4, 7, 2]);
    assert_eq!(h.calendar_month(feb, None, zone)[&feb].hours, hourly);
    assert_eq!(h.options().calendar_book_spans, 5);

    let file = dir.join("history.json");
    fs::rename(&file, dir.join("backup.json")).unwrap();
    fs::create_dir(&file).unwrap();
    assert!(
        h.configure(
            Options {
                day_start: 0,
                ..h.options()
            },
            later,
            Some(boundary + 6_000)
        )
        .is_err()
    );
    assert_eq!(h.options().day_start, 260);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn progress_preserves_seven_civil_dates_and_deduplicates_each_totals_scope() {
    let (mut history, _, _, dir) = fixture("weekly-progress");
    let now = stamp("2026-02-02T12:00:00Z");
    let since = stamp("2026-02-01T23:59:50Z");
    let zone = Zone::Fixed(0);
    history.begin_session(Some(since));
    history.data.options.day_start = 260;
    history.data.options.shift_calendar = Some(true);
    for (index, (book, page, start, seconds)) in [
        (1, 5, Some("2026-01-26T23:59:59Z"), 99), // one second before the week
        (1, 5, Some("2026-01-27T00:00:00Z"), 20),
        (1, 5, Some("2026-01-29T19:00:00Z"), 40),
        (1, 5, Some("2026-01-29T20:00:00Z"), 15),
        (1, 8, Some("2026-02-01T23:59:55Z"), 10), // midnight crossing follows start date
        (1, 8, Some("2026-02-02T00:00:15Z"), 60),
        (2, 8, Some("2026-02-02T11:55:00Z"), 35), // same screen key in another book
        (1, 8, Some("2026-02-02T11:59:39Z"), 15),
        (2, 9, Some("2026-02-02T12:01:40Z"), 99), // imported future visit
        (3, 3, None, 99),                         // uncertain clock
    ]
    .into_iter()
    .enumerate()
    {
        history.data.visits.push(Visit {
            book,
            page,
            fixed_page_span: None,
            start: start.map(stamp),
            seconds,
            fractional_millis: 0,
            reflow_chapter: None,
            id: index as u64 + 1,
        });
    }
    let report = history.progress(Some(now), zone).unwrap();
    assert_eq!(
        report.days.map(|day| day.date.label()),
        [
            "2026-02-02",
            "2026-02-01",
            "2026-01-31",
            "2026-01-30",
            "2026-01-29",
            "2026-01-28",
            "2026-01-27",
        ]
    );
    assert_eq!(
        report
            .days
            .map(|day| (day.totals.seconds, day.totals.screens)),
        [(110, 2), (10, 1), (0, 0), (0, 0), (55, 1), (0, 0), (20, 1),]
    );
    assert_eq!(report.week_totals(), (195, 5));
    assert_eq!((report.session.seconds, report.session.screens), (120, 2));
    history.begin_session(Some(now - 30));
    let next = history.progress(Some(now), zone).unwrap();
    assert_eq!(next.days, report.days);
    assert_eq!((next.session.seconds, next.session.screens), (15, 1));
    assert!(history.progress(None, zone).is_none());
    assert!(
        history
            .progress(Some(stamp("2026-02-10T12:00:00Z")), zone)
            .is_none()
    );
    fs::remove_dir_all(dir).unwrap();
}

#[cfg(all(target_os = "linux", target_arch = "arm", target_env = "musl"))]
#[test]
fn kindle_calendar_groups_a_visit_by_the_system_clock_date() {
    let output = std::process::Command::new("date")
        .arg("+%s %Y-%m-%d %H:%M:%S")
        .output()
        .unwrap();
    assert!(output.status.success());
    let system_clock = std::str::from_utf8(&output.stdout).unwrap().trim_end();
    let (epoch, system_clock) = system_clock.split_once(' ').unwrap();
    let epoch: i64 = epoch.parse().unwrap();

    let zone = Zone::Local;
    let calendar = zone.calendar();
    let day = calendar.date(epoch).unwrap();
    let (hours, minutes, seconds) = calendar.clock(epoch).unwrap();
    assert_eq!(
        format!("{} {hours:02}:{minutes:02}:{seconds:02}", day.label()),
        system_clock
    );
    let (start, end) = calendar.range(day, 0).unwrap();
    assert!((start..end).contains(&epoch));
    assert_eq!(calendar.date(start), Some(day));
    assert_eq!(calendar.date(end - 1), Some(day));

    let (mut history, t, _, dir) = fixture("kindle-zone");
    history.set_page_at(Some((1, 1)), t, Some(epoch));
    history.set_page_at(None, t + Duration::from_secs(90), Some(epoch + 90));
    assert_eq!(history.days(None, zone)[&day].seconds, 90);
    let expected_day_seconds = (end - epoch).min(90) as u64;
    assert_eq!(history.day_seconds(day, None, zone), expected_day_seconds);
    assert_eq!(
        history
            .hourly(day, None, zone)
            .iter()
            .copied()
            .map(u64::from)
            .sum::<u64>(),
        expected_day_seconds
    );
    fs::remove_dir_all(dir).unwrap();
}
#[test]
fn sleep_and_clock_corrections_cannot_create_paused_or_invented_dated_time() {
    let (mut h, t, w, dir) = fixture("clock");
    let at = |s| t + Duration::from_secs(s);
    h.set_page_at(Some((1, 1)), at(0), Some(w));
    h.set_page_at(None, at(20), Some(w + 20));
    h.set_page_at(Some((1, 1)), at(3620), Some(w + 3620));
    h.set_page_at(None, at(3640), Some(w + 3640));
    assert_eq!(h.summary(None, None).seconds, 40);
    h.set_page_at(Some((2, 1)), at(4000), Some(w + 4000));
    h.save(at(4060), Some(w + 4060), false).unwrap();
    // Backward wall correction while monotonic reading continues leaves only this remainder undated.
    h.set_page_at(None, at(4080), Some(w + 10));
    assert_eq!(
        h.visits()
            .iter()
            .filter(|v| v.book == 2 && v.start.is_none())
            .map(|v| v.seconds)
            .sum::<u32>(),
        20
    );
    assert_eq!(
        h.visits()
            .iter()
            .filter(|v| v.book == 2 && v.start.is_some())
            .map(|v| v.seconds)
            .sum::<u32>(),
        60
    );
    h.set_page_at(Some((3, 1)), at(4100), Some(10));
    h.set_page_at(None, at(4110), Some(20));
    assert!(
        h.visits()
            .iter()
            .filter(|v| v.book == 3)
            .all(|v| v.start.is_none())
    );
    h.set_page_at(Some((4, 1)), at(4200), Some(w + 4200));
    h.set_page_at(None, at(4199), Some(w + 4199));
    assert_eq!(h.summary(Some(4), None).seconds, 0);
    fs::remove_dir_all(dir).unwrap();
}
#[test]
fn failed_atomic_save_usb_discard_and_future_format_preserve_existing_data() {
    let (mut h, t, w, dir) = fixture("storage");
    h.save(t, Some(w), true).unwrap();
    let original = fs::read(&h.path).unwrap();
    h.set_page_at(Some((1, 1)), t, Some(w));
    let path = h.path.clone();
    h.path = dir.join("missing/history.json");
    assert!(
        h.save(t + Duration::from_secs(60), Some(w + 60), false)
            .is_err()
    );
    assert!(h.visits().is_empty());
    assert_eq!(fs::read(&path).unwrap(), original);
    h.discard_active();
    h.path = path;
    h.set_page_at(Some((1, 1)), t + Duration::from_secs(600), Some(w + 600));
    h.set_page_at(None, t + Duration::from_secs(610), Some(w + 610));
    h.save(t + Duration::from_secs(610), Some(w + 610), true)
        .unwrap();
    assert_eq!(h.summary(None, None).seconds, 10);
    let future = br#"{"version":9,"prior":{},"titles":{},"visits":[]}"#;
    fs::write(&h.path, future).unwrap();
    let mut restored = History::load(h.path.clone(), BTreeMap::new());
    assert!(restored.warning().is_some());
    restored.set_page_at(Some((1, 1)), t, Some(w));
    assert!(
        !restored
            .save(t + Duration::from_secs(90), Some(w + 90), true)
            .unwrap()
    );
    assert_eq!(fs::read(&h.path).unwrap(), future);
    fs::remove_dir_all(dir).unwrap();
}
#[test]
fn calendar_arithmetic_handles_leap_years_centuries_and_week_starts() {
    let leap = Date::new(2024, 2, 28).unwrap();
    assert_eq!(leap.add_days(1), Date::new(2024, 2, 29));
    assert_eq!(leap.add_days(2), Date::new(2024, 3, 1));
    assert!(Date::new(2100, 2, 29).is_none());
    assert!(Date::new(2000, 2, 29).is_some());
    assert_eq!(
        Date::new(2026, 12, 31).unwrap().add_days(1),
        Date::new(2027, 1, 1)
    );
    assert_eq!(
        Date::new(2026, 1, 31).unwrap().add_months(-1),
        Date::new(2025, 12, 1)
    );
    assert_eq!(Date::new(1970, 1, 1).unwrap().weekday(), 4);
    for year in [1901, 1999, 2000, 2024, 2100, 9998] {
        for month in 1..=12 {
            let day = Date::new(year, month, 1).unwrap();
            assert_eq!(day.add_days(-1).unwrap().add_days(1), Some(day));
        }
    }
}
#[test]
fn changing_filters_pauses_the_old_visit_and_disabled_statistics_stop_recording() {
    let (mut h, t, w, dir) = fixture("options");
    h.set_page_at(Some((1, 1)), t, Some(w));
    h.configure(
        Options {
            enabled: false,
            ..h.options()
        },
        t + Duration::from_secs(10),
        Some(w + 10),
    )
    .unwrap();
    h.set_page_at(Some((2, 1)), t + Duration::from_secs(20), Some(w + 20));
    assert!(h.deadline().is_none());
    assert_eq!(h.summary(None, None).seconds, 10);
    h.configure(
        Options {
            enabled: true,
            min_seconds: 10,
            max_seconds: 60,
            ..h.options()
        },
        t + Duration::from_secs(30),
        Some(w + 30),
    )
    .unwrap();
    h.set_page_at(Some((2, 1)), t + Duration::from_secs(30), Some(w + 30));
    h.set_page_at(None, t + Duration::from_secs(35), Some(w + 35));
    assert_eq!(h.summary(None, None).seconds, 10);
    fs::remove_dir_all(dir).unwrap();
}
#[test]
#[ignore = "Run isolated with TZ=America/New_York and READER_STATS_ZONE_TEST=1"]
fn local_midnight_boundaries_respect_dst_day_lengths() {
    assert_eq!(std::env::var("READER_STATS_ZONE_TEST").as_deref(), Ok("1"));
    let (a, b) = Zone::Local
        .range(Date::new(2026, 3, 8).unwrap(), 0)
        .unwrap();
    assert_eq!(b - a, 23 * 3600);
    let (a, b) = Zone::Local
        .range(Date::new(2026, 11, 1).unwrap(), 0)
        .unwrap();
    assert_eq!(b - a, 25 * 3600);
}

#[test]
#[ignore = "Run isolated with TZ=Pacific/Apia and READER_STATS_ZONE_TEST=1"]
fn period_reset_respects_a_skipped_civil_date() {
    use super::report::Period;

    assert_eq!(std::env::var("READER_STATS_ZONE_TEST").as_deref(), Ok("1"));
    let dec29 = Date::new(2011, 12, 29).unwrap();
    let dec30 = Date::new(2011, 12, 30).unwrap();
    let dec31 = Date::new(2011, 12, 31).unwrap();
    let (start, end) = Period::Day.bounds(dec29, Zone::Local, 0).unwrap();
    assert_eq!(end - start, 24 * 3600);
    assert_eq!(Zone::Local.calendar().date(end), Some(dec31));
    assert_eq!(Period::Day.bounds(dec30, Zone::Local, 0), None);
}

#[test]
fn short_intervals_across_sleep_combine_without_charging_the_gap_or_resetting_the_cap() {
    let (mut h, t, w, dir) = fixture("paused-min");
    let at = |s| t + Duration::from_secs(s);
    h.set_page_at(Some((1, 1)), at(0), Some(w));
    h.set_page_at(None, at(2), Some(w + 2));
    assert!(h.visits().is_empty());
    assert!(h.deadline().is_none());
    h.set_page_at(Some((1, 1)), at(602), Some(w + 602));
    h.set_page_at(None, at(605), Some(w + 605));
    assert_eq!(h.summary(None, None).seconds, 5);
    assert_eq!(h.visits().len(), 2);
    assert_eq!(h.visits()[0].start, Some(w));
    assert_eq!(h.visits()[1].start, Some(w + 602));
    h.set_page_at(Some((1, 1)), at(1000), Some(w + 1000));
    h.set_page_at(None, at(1300), Some(w + 1300));
    assert_eq!(h.summary(None, None).seconds, 120);
    h.finish(at(1400));
    h.set_page_at(Some((1, 1)), at(1400), Some(w + 1400));
    h.set_page_at(None, at(1410), Some(w + 1410));
    assert_eq!(h.summary(None, None).seconds, 130);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn frequent_notifications_keep_the_original_start_day_and_a_fixed_save_deadline() {
    let (mut h, t, w, dir) = fixture("frequent");
    h.set_page_at(Some((1, 1)), t, Some(w));
    let deadline = h.deadline();
    for millis in [100, 900, 1100, 1900, 2100, 4900, 5100] {
        h.set_page_at(
            Some((1, 1)),
            t + Duration::from_millis(millis),
            Some(w + (millis / 1000) as i64),
        );
        assert_eq!(h.deadline(), deadline);
    }
    h.set_page_at(None, t + Duration::from_secs(6), Some(w + 6));
    assert_eq!(h.visits()[0].start, Some(w));
    assert_eq!(h.summary(None, None).seconds, 6);
    let jan = Date::new(2026, 1, 31).unwrap();
    let months = h.calendar_month(jan.first(), None, Zone::Fixed(0));
    assert_eq!(
        months[&jan].seconds,
        h.day_seconds(jan, None, Zone::Fixed(0))
    );
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn reset_statistics_respects_strict_thresholds_and_rolls_back_a_failed_write() {
    use super::reset::Scope;

    let (mut history, start, wall, directory) = fixture("reset-statistics");
    let at = |seconds| start + Duration::from_secs(seconds);
    let mut time = 0;
    for (book, seconds) in [(1, 12), (2, 59), (3, 60), (4, 61)] {
        history.remember_title(book, "Authored book");
        history.set_page_at(Some((book, 1)), at(time), Some(wall + time as i64));
        time += seconds;
        history.set_page_at(None, at(time), Some(wall + time as i64));
    }
    let total = history.summary(None, None);
    history
        .save(at(time), Some(wall + time as i64), true)
        .unwrap();
    let path = directory.join("history.json");
    let original = fs::read(&path).unwrap();
    let blocker = directory.join("original.json");
    fs::rename(&path, &blocker).unwrap();
    fs::create_dir(&path).unwrap();

    let scope = Scope::ShortBooks {
        minutes: 1,
        keep: Some(1),
    };
    let baselines = BTreeMap::from([(1, 23), (2, 72)]);
    assert_eq!(history.reset_selection(scope), BTreeSet::from([2]));
    assert!(
        history
            .reset(scope, &baselines, at(time), Some(wall + time as i64))
            .is_err()
    );
    assert_eq!(history.summary(None, None), total);
    assert_eq!(history.pace_generation(2), 0);
    assert_eq!(history.title(2), Some("Authored book"));
    assert_eq!(fs::read(&blocker).unwrap(), original);
    fs::remove_dir(&path).unwrap();
    fs::rename(&blocker, &path).unwrap();

    assert_eq!(
        history
            .reset(scope, &baselines, at(time), Some(wall + time as i64))
            .unwrap(),
        BTreeSet::from([2])
    );
    assert_eq!(history.summary(Some(1), None).seconds, 12);
    assert_eq!(history.summary(Some(2), None).seconds, 0);
    assert_eq!(history.summary(Some(3), None).seconds, 60);
    assert_eq!(history.summary(Some(4), None).seconds, 61);
    assert_eq!(history.title(2), None);
    assert_eq!(history.pace_generation(2), 1);
    assert_eq!(history.elapsed_since_reset(2, 78), 6);

    let legacy = Scope::Book(99);
    assert_eq!(history.prior(Some(99)), 1234);
    history
        .reset(legacy, &baselines, at(time), Some(wall + time as i64))
        .unwrap();
    let reopened = History::load(path, BTreeMap::from([(99, 9999)]));
    assert_eq!(reopened.prior(Some(99)), 0);
    assert_eq!(reopened.elapsed_since_reset(2, 78), 6);
    assert_eq!(reopened.pace_generation(2), 1);
    assert_eq!(reopened.books(), BTreeSet::from([1, 3, 4]));
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn period_statistics_reset_keeps_other_books_and_boundary_visits() {
    use super::report::Period;
    let (mut history, start, wall, directory) = fixture("period-reset");
    let zone = Zone::Fixed(0);
    let jan = Date::new(2026, 1, 1).unwrap();
    let (from, until) = Period::Week.bounds(jan, zone, 0).unwrap();
    assert_eq!(from, zone.range(jan, 0).unwrap().0);
    assert_eq!(
        until,
        zone.range(Date::new(2026, 1, 5).unwrap(), 0).unwrap().0
    );
    let add = |history: &mut History, book, page, wall: Option<i64>| {
        history.discard_active();
        history.set_page_at(Some((book, page)), start, wall);
        history.set_page_at(None, start + Duration::from_secs(10), wall.map(|w| w + 10));
    };
    add(&mut history, 1, 0, Some(from - 1));
    add(&mut history, 1, 1, Some(from));
    add(&mut history, 1, 2, Some(until - 1));
    add(&mut history, 1, 3, Some(until));
    add(&mut history, 2, 4, Some(from));
    add(&mut history, 1, 5, None);
    assert_eq!(history.count_period_visits(1, from, until), 2);
    history
        .save(start + Duration::from_secs(10), Some(wall), true)
        .unwrap();
    let path = directory.join("history.json");
    let original = fs::read(&path).unwrap();
    let backup = directory.join("backed-up.json");
    fs::rename(&path, &backup).unwrap();
    fs::create_dir(&path).unwrap();
    assert!(
        history
            .reset_period(1, from, until, start + Duration::from_secs(10), Some(wall))
            .is_err()
    );
    assert_eq!(history.count_period_visits(1, from, until), 2);
    assert_eq!(fs::read(&backup).unwrap(), original);
    fs::remove_dir(&path).unwrap();
    fs::rename(&backup, &path).unwrap();

    let at = |seconds| start + Duration::from_secs(seconds);
    history.set_page_at(Some((1, 6)), at(20), Some(until + 30));
    history.set_page_at(None, at(22), Some(until + 32));
    assert_eq!(
        history
            .reset_period(1, from, until, at(22), Some(until + 32))
            .unwrap(),
        2
    );
    history.set_page_at(Some((1, 6)), at(27), Some(until + 37));
    history.set_page_at(None, at(30), Some(until + 40));
    history.save(at(30), Some(until + 40), true).unwrap();
    let reopened = History::load(path, BTreeMap::new());
    assert_eq!(reopened.count_period_visits(1, from, until), 0);
    assert_eq!(reopened.count_period_visits(2, from, until), 1);
    assert_eq!(reopened.summary(Some(1), None).seconds, 35);
    assert_eq!(reopened.prior(Some(99)), 1234);
    fs::remove_dir_all(directory).unwrap();
}
