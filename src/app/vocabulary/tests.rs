use super::*;
use crate::app::{
    HEIGHT, Layout, WIDTH,
    lookup_history::LookupHistory,
    tests::{Fixture, capture_test_screen},
};
use primitive_app::App;
use std::{fs, path::PathBuf};

fn choose(app: &mut Reader, title: &str) {
    let (_, rows) = app.list_window();
    let n = rows
        .iter()
        .position(|item| item.title == title)
        .unwrap_or_else(|| panic!("Missing {title:?} on {:?}", app.screen));
    let rect = crate::app::list_rect(rows.len());
    assert_eq!(
        app.input(Input::Tap(
            (rect.x + 80) as f32,
            (rect.y + crate::app::ROW_HEIGHT * n as i32 + 35) as f32
        )),
        Change::Partial
    );
}

/// Taps one of KOReader's inline buttons (Forgot, Got it, "…") on a listed word.
fn tap_row_button(app: &mut Reader, word: &str, button: &str) {
    let (_, rows) = app.list_window();
    let n = rows
        .iter()
        .position(|item| item.title == word)
        .unwrap_or_else(|| panic!("Missing {word:?} on {:?}", app.screen));
    let row = app.list_geometry().row(n);
    let (rect, _) = app
        .vocabulary_row_buttons(&rows[n], row)
        .into_iter()
        .find(|(_, command)| match command {
            Command::ReviewListed(_, false) => button == "Forgot",
            Command::ReviewListed(_, true) => button == "Got it",
            _ => button == "…",
        })
        .unwrap_or_else(|| panic!("Missing {button:?} on {word:?}"));
    assert_eq!(
        app.input(Input::Tap(
            (rect.x + rect.w / 2) as f32,
            (rect.y + rect.h / 2) as f32
        )),
        Change::Partial
    );
}

fn reader(fixture: &Fixture) -> (Reader, Vec<PathBuf>) {
    let fonts = vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")];
    let mut app = Reader::open(&fixture.root, &fixture.state, fonts.clone()).unwrap();
    app.open_path(&fixture.book).unwrap();
    (app, fonts)
}

fn vocabulary_go_key(app: &Reader) -> (f32, f32) {
    let keyboard = Layout::new(WIDTH, HEIGHT, 4, 5);
    (945..HEIGHT)
        .step_by(8)
        .find_map(|y| {
            (850..WIDTH).step_by(8).find_map(|x| {
                let key = keyboard_key(&keyboard, &app.editor, "Go", x as f32, y as f32)?;
                let mut editor = super::super::Editor::new(8);
                matches!(editor.press(key), Press::Go).then_some((x as f32, y as f32))
            })
        })
        .unwrap()
}

fn vocabulary_save_key(app: &Reader) -> (f32, f32) {
    let keyboard = Layout::new(WIDTH, HEIGHT, 4, 5);
    (945..HEIGHT)
        .step_by(8)
        .find_map(|y| {
            (850..WIDTH).step_by(8).find_map(|x| {
                let key = keyboard_key(&keyboard, &app.editor, "Save", x as f32, y as f32)?;
                let mut editor = super::super::Editor::new(512);
                matches!(editor.press(key), Press::Go).then_some((x as f32, y as f32))
            })
        })
        .unwrap()
}

#[test]
fn review_intervals_and_long_streaks_keep_the_stock_schedule() {
    let mut entry = Entry::default();
    for (index, delay) in [
        1800, 43200, 86400, 172800, 345600, 604800, 1296000, 2592000, 5184000, 10368000, 20736000,
        41472000, 82944000, 165888000, 165888000,
    ]
    .into_iter()
    .enumerate()
    {
        entry.review(true, 1000);
        assert_eq!(entry.due_at, Some(1000 + delay));
        assert_eq!(entry.streak, index as u32 + 1);
    }
    entry.review(false, 2000);
    assert_eq!(
        (entry.streak, entry.reviews, entry.due_at),
        (0, 14, Some(2300))
    );
    for _ in 0..20 {
        entry.review(false, 3000);
    }
    assert_eq!(
        (entry.streak, entry.reviews, entry.due_at),
        (0, 0, Some(3300))
    );
    entry.review(true, u64::MAX);
    assert_eq!(entry.due_at, Some(u64::MAX));
}

#[test]
fn invalid_or_unrepresentable_saved_dates_stay_unknown() {
    assert_eq!(date(None), "Unknown");
    assert_eq!(date(Some(u64::MAX)), "Unknown");
    assert_eq!(date(Some(67_768_036_160_140_800)), "Unknown");
    let stamp = date(Some(1_740_777_900));
    assert!(stamp.starts_with("2025-"));
    assert_eq!(stamp.len(), 16);
}

#[test]
fn repeated_lookups_preserve_supplied_context_and_reset_the_review_streak() {
    let mut vocabulary = Vocabulary::default();
    let entry = Entry {
        book: "Coast".into(),
        before: Some("Along the".into()),
        after: Some("at dusk".into()),
        ..Default::default()
    };
    vocabulary.remember("shore", entry, 100);
    let saved = vocabulary.words.get_mut("shore").unwrap();
    for _ in 0..3 {
        saved.review(true, 200);
    }
    vocabulary.remember(
        "shore",
        Entry {
            book: "Other book".into(),
            after: Some("after rain".into()),
            ..Default::default()
        },
        400,
    );
    let saved = &vocabulary.words["shore"];
    assert_eq!(
        (
            saved.reviews,
            saved.streak,
            saved.created_at,
            saved.reviewed_at,
            saved.due_at
        ),
        (2, 0, Some(400), Some(200), Some(700))
    );
    assert_eq!(saved.before.as_deref(), Some("Along the"));
    assert_eq!(saved.after.as_deref(), Some("after rain"));
    assert_eq!(saved.book, "Other book");
    vocabulary.remember("Shore", Entry::default(), 400);
    assert_eq!(vocabulary.words.len(), 2); // Publisher capitalization remains significant.
}

#[test]
fn older_saved_word_lists_migrate_without_inventing_dates_or_discarding_words() {
    let fixture = Fixture::new();
    let path = fixture.root.join("old-lookups.json");
    let words: Vec<_> = (0..600).map(|i| format!("word{i}")).collect();
    fs::write(
        &path,
        serde_json::to_vec(&serde_json::json!({"vocabulary": words})).unwrap(),
    )
    .unwrap();
    let history = LookupHistory::load(&path);
    assert_eq!(
        (history.vocabulary.len(), history.review.words.len()),
        (600, 600)
    );
    assert!(!history.review.automatic);
    assert!(history.review.with_context);
    assert!(
        history
            .review
            .words
            .values()
            .all(|e| e.created_at.is_none() && e.due_at.is_none())
    );
    history.save(&path).unwrap();
    assert_eq!(LookupHistory::load(&path).review, history.review);
}

#[test]
fn vocabulary_filters_due_dates_sources_and_unicode_words_independently() {
    let mut data = Vocabulary::default();
    for (word, book, due) in [
        ("Écume", "Coast", 500),
        ("shore", "Coast", 200),
        ("Shore", "River", 700),
    ] {
        data.words.insert(
            word.into(),
            Entry {
                book: book.into(),
                due_at: Some(due),
                ..Default::default()
            },
        );
    }
    assert_eq!(data.visible("ÉC", 600)[0].0, "Écume");
    data.due_only = true;
    assert_eq!(
        data.visible("", 600)
            .iter()
            .map(|(w, _)| w.as_str())
            .collect::<Vec<_>>(),
        ["Écume", "shore"]
    );
    data.excluded_books.insert("Coast".into());
    assert!(data.visible("", 600).is_empty());
    data.due_only = false;
    assert_eq!(data.visible("SHORE", 600)[0].0, "Shore");
}

#[test]
fn normal_vocabulary_controls_review_undo_confirm_and_resume_the_same_passage() {
    let fixture = Fixture::new();
    let (mut app, fonts) = reader(&fixture);
    let active = app.active.as_mut().unwrap();
    active.reading.jump(1, Some("door")).unwrap();
    let start = active.reading.probe.fragment("door").unwrap();
    let mut end = start.clone();
    end.offset += "At dusk".len();
    app.selection = Some(active.reading.probe.select_range(&start, &end).unwrap());
    app.record_position();
    let at = app.current_position().unwrap();
    let entry = app.vocabulary_entry("dusk");
    assert_eq!(entry.highlight.as_deref(), Some("At dusk"));
    assert!(
        entry
            .after
            .as_ref()
            .is_some_and(|s| s.starts_with("the door"))
    );
    app.update_lookup_history(|h| {
        h.save_word("dusk");
        h.review.remember("dusk", entry, 1_740_777_900);
    })
    .unwrap();
    app.show(Screen::Vocabulary);
    capture_test_screen(&app, &fonts, "READER_VOCABULARY_LIST_SCREENSHOT", false);
    tap_row_button(&mut app, "dusk", "…");
    capture_test_screen(&app, &fonts, "READER_VOCABULARY_REVIEW_SCREENSHOT", false);
    capture_test_screen(
        &app,
        &fonts,
        "READER_VOCABULARY_REVIEW_DARK_SCREENSHOT",
        true,
    );
    choose(&mut app, "Reading context");
    capture_test_screen(&app, &fonts, "READER_VOCABULARY_CONTEXT_SCREENSHOT", false);
    let back = primitive_ui::back_button(primitive_app::WIDTH as i32);
    assert_eq!(
        app.input(Input::Tap((back.x + 20) as f32, (back.y + 20) as f32)),
        Change::Partial
    );
    assert_eq!(app.screen, Screen::VocabularyWord);
    let prior = app.lookup_history.review.words["dusk"].clone();
    choose(&mut app, "Got it");
    assert_eq!(app.lookup_history.review.words["dusk"].streak, 1);
    choose(&mut app, "Undo last review");
    assert_eq!(app.lookup_history.review.words["dusk"], prior);
    choose(&mut app, "Forgot");
    assert_eq!(app.lookup_history.review.words["dusk"].streak, 0);
    choose(&mut app, "Show definition");
    assert_eq!(app.screen, Screen::Definition);
    let (_, close, _) = app.definition_layout();
    assert_eq!(
        app.input(Input::Tap((close.x + 10) as f32, (close.y + 10) as f32)),
        Change::Partial
    );
    assert_eq!(app.screen, Screen::VocabularyWord);
    choose(&mut app, "Remove word");
    capture_test_screen(&app, &fonts, "READER_VOCABULARY_CONFIRM_SCREENSHOT", true);
    assert_eq!(app.input(Input::Tap(20.0, 200.0)), Change::Partial);
    assert!(app.lookup_history.review.words.contains_key("dusk"));
    choose(&mut app, "Remove word");
    assert_eq!(
        app.input(Input::Tap((CONFIRM.x + 25) as f32, (CONFIRM.y + 25) as f32)),
        Change::Partial
    );
    assert!(!app.lookup_history.review.words.contains_key("dusk"));
    assert!(app.lookup_history.vocabulary.is_empty());
    assert_eq!(app.current_position(), Some(at.clone()));
    app.save().unwrap();
    let mut reopened = Reader::open(&fixture.root, &fixture.state, fonts).unwrap();
    reopened.activate(Action::Continue).unwrap();
    assert_eq!(reopened.current_position(), Some(at));
}

#[test]
fn automatic_recording_is_opt_in_and_definition_review_does_not_reset_progress() {
    let fixture = Fixture::new();
    let (mut app, _) = reader(&fixture);
    app.look_up("shore").unwrap();
    assert!(app.lookup_history.review.words.is_empty());
    app.vocabulary_command(Command::ToggleAutomatic).unwrap();
    app.look_up("shore").unwrap();
    assert_eq!(app.lookup_history.review.words.len(), 1);
    app.vocabulary_command(Command::Open("shore".into()))
        .unwrap();
    app.vocabulary_command(Command::Review(true)).unwrap();
    let previous = app.lookup_history.review.words["shore"].clone();
    app.look_up("shore").unwrap();
    assert_eq!(app.lookup_history.review.words["shore"], previous);
    app.look_up("shore").unwrap(); // Nested definition of the same review item.
    assert!(app.vocabulary_view.repeated.is_none());
    assert_eq!(app.lookup_history.review.words["shore"], previous);
    let (popup, _, _) = app.definition_layout();
    let remove = crate::app::dictionary_panel::definition_vocabulary(popup);
    app.input(Input::Tap((remove.x + 15) as f32, (remove.y + 15) as f32));
    assert!(app.vocabulary_view.confirm.is_some());
    app.input(Input::PageBack);
    assert_eq!(app.lookup_history.review.words["shore"], previous);
    let bad_parent = fixture.root.join("not-a-directory");
    fs::write(&bad_parent, b"x").unwrap();
    app.lookup_history_path = bad_parent.join("lookup.json");
    assert!(app.vocabulary_command(Command::Review(false)).is_err());
    assert_eq!(app.lookup_history.review.words["shore"], previous);
}

#[test]
fn repeat_lookup_requires_a_choice_and_keeps_progress_when_cancelled() {
    let fixture = Fixture::new();
    let (mut app, _) = reader(&fixture);
    app.vocabulary_command(Command::ToggleAutomatic).unwrap();
    app.look_up("shore").unwrap();
    app.review_vocabulary_word("shore", true).unwrap();
    app.show(Screen::Book);
    let prior = app.lookup_history.review.words["shore"].clone();
    app.look_up("shore").unwrap();
    assert!(app.vocabulary_view.repeated.is_some());
    assert_eq!(app.lookup_history.review.words["shore"], prior);
    assert_eq!(app.input(Input::PageBack), Change::Partial);
    assert_eq!(app.lookup_history.review.words["shore"], prior);
    app.show(Screen::Book);
    app.look_up("shore").unwrap();
    let r = EXIST_CHOICES[2];
    assert_eq!(
        app.input(Input::Tap((r.x + 20) as f32, (r.y + 20) as f32)),
        Change::Partial
    );
    assert!(app.vocabulary_view.repeated.is_none());
    assert_eq!(app.lookup_history.review.words["shore"].streak, 0);
    assert_eq!(app.lookup_history.review.words["shore"].reviews, 0);
    assert!(!app.vocabulary_view.undo.contains_key("shore"));
}

#[test]
fn each_review_keeps_its_undo_and_resets_only_the_confirmed_scope() {
    let fixture = Fixture::new();
    let (mut app, _) = reader(&fixture);
    app.update_lookup_history(|h| {
        for word in ["shore", "coast"] {
            h.save_word(word);
            h.review.remember(word, Entry::default(), 100);
        }
    })
    .unwrap();
    let prior = app.lookup_history.review.words.clone();
    app.review_vocabulary_word("shore", true).unwrap();
    app.review_vocabulary_word("coast", true).unwrap();
    app.vocabulary_command(Command::Open("shore".into()))
        .unwrap();
    choose(&mut app, "Undo last review");
    assert_eq!(app.lookup_history.review.words["shore"], prior["shore"]);
    assert_eq!(app.lookup_history.review.words["coast"].streak, 1);
    app.vocabulary_command(Command::Open("coast".into()))
        .unwrap();
    choose(&mut app, "Reset this word's progress");
    app.input(Input::Sleep);
    assert!(!app.stats_awake);
    app.input(Input::Wake);
    assert!(app.stats_awake);
    let tap = Input::Tap((CONFIRM.x + 20) as f32, (CONFIRM.y + 20) as f32);
    assert_eq!(app.input(tap), Change::Partial);
    assert_eq!(app.lookup_history.review.words["coast"].streak, 0);
    assert_eq!(app.lookup_history.review.words["shore"], prior["shore"]);
    app.show(Screen::VocabularyOptions);
    choose(&mut app, "Reset all review progress");
    app.input(tap);
    assert!(
        app.lookup_history
            .review
            .words
            .values()
            .all(|e| e.reviews == 0 && e.due_at.unwrap() <= now())
    );
    assert_eq!(app.lookup_history.review.words.len(), 2);
}

#[test]
fn clear_all_vocabulary_confirms_and_keeps_review_preferences_and_reading_position() {
    let fixture = Fixture::new();
    let (mut app, fonts) = reader(&fixture);
    let position = app.current_position().unwrap();
    app.update_lookup_history(|history| {
        history.vocabulary = vec!["shore".into(), "coast".into()];
        history.review.automatic = true;
        history.review.with_context = false;
        history.review.due_only = true;
        history.review.excluded_books.insert("Old book".into());
        for word in ["shore", "coast"] {
            history
                .review
                .remember(word, Entry::default(), 1_740_777_900);
        }
    })
    .unwrap();
    app.show(Screen::VocabularyOptions);

    choose(&mut app, "Clear all words");
    capture_test_screen(
        &app,
        &fonts,
        "READER_VOCABULARY_CLEAR_ALL_CONFIRM_SCREENSHOT",
        false,
    );
    assert_eq!(app.lookup_history.vocabulary, ["shore", "coast"]);
    assert_eq!(app.lookup_history.review.words.len(), 2);
    assert_eq!(
        app.input(Input::Tap((CANCEL.x + 20) as f32, (CANCEL.y + 20) as f32)),
        Change::Partial
    );
    assert_eq!(app.lookup_history.review.words.len(), 2);

    choose(&mut app, "Clear all words");
    assert_eq!(
        app.input(Input::Tap((CONFIRM.x + 20) as f32, (CONFIRM.y + 20) as f32)),
        Change::Partial
    );
    assert!(app.lookup_history.vocabulary.is_empty());
    assert!(app.lookup_history.review.words.is_empty());
    assert!(app.lookup_history.review.books.is_empty());
    assert!(app.lookup_history.review.excluded_books.is_empty());
    assert!(app.lookup_history.review.automatic);
    assert!(!app.lookup_history.review.with_context);
    assert!(app.lookup_history.review.due_only);
    assert_eq!(app.current_position().unwrap(), position);
    assert!(app.vocabulary_view.undo.is_empty());
    app.save().unwrap();

    let mut reopened = Reader::open(&fixture.root, &fixture.state, fonts).unwrap();
    reopened.open_path(&fixture.book).unwrap();
    assert!(reopened.lookup_history.vocabulary.is_empty());
    assert!(reopened.lookup_history.review.words.is_empty());
    assert!(reopened.lookup_history.review.automatic);
    assert!(!reopened.lookup_history.review.with_context);
    assert!(reopened.lookup_history.review.due_only);
}

#[test]
fn vocabulary_page_counter_jumps_to_a_page_and_cancel_restores_its_origin() {
    let fixture = Fixture::new();
    let (mut app, fonts) = reader(&fixture);
    app.update_lookup_history(|history| {
        for index in 0..80 {
            let word = format!("word-{index:03}");
            history.vocabulary.push(word.clone());
            history.review.words.insert(
                word,
                Entry {
                    book: "Field Notes".into(),
                    due_at: Some(1),
                    ..Default::default()
                },
            );
        }
    })
    .unwrap();
    app.show(Screen::Vocabulary);
    let (count, _) = app.list_window();
    let rows = app.list_geometry().rows;
    let pages = count.div_ceil(rows);
    assert!(pages >= 4);
    app.list_page = 2;
    let counter = app.navigation_layout().footer_text(310, 93, 50);
    assert_eq!(
        app.input(Input::Tap(
            (counter.x + counter.w / 2) as f32,
            (counter.y + counter.h / 2) as f32
        )),
        Change::Partial
    );
    assert_eq!(app.screen, Screen::VocabularySearch);
    assert_eq!(app.vocabulary_view.page_jump, Some((2, pages)));
    capture_test_screen(
        &app,
        &fonts,
        "READER_VOCABULARY_PAGE_JUMP_SCREENSHOT",
        false,
    );

    assert_eq!(app.input(Input::PageBack), Change::Partial);
    assert_eq!(app.screen, Screen::Vocabulary);
    assert_eq!(app.list_page, 2);

    let counter = app.navigation_layout().footer_text(310, 93, 50);
    assert_eq!(
        app.input(Input::Tap(
            (counter.x + counter.w / 2) as f32,
            (counter.y + counter.h / 2) as f32
        )),
        Change::Partial
    );
    app.editor.text = "999".chars().collect();
    app.editor.caret = app.editor.text.len();
    let (x, y) = vocabulary_go_key(&app);
    assert_eq!(app.input(Input::Tap(x, y)), Change::Partial);
    assert_eq!(app.screen, Screen::VocabularySearch);
    assert!(
        app.notice
            .as_deref()
            .is_some_and(|notice| notice.contains(&pages.to_string()))
    );

    app.editor.text = "3".chars().collect();
    app.editor.caret = app.editor.text.len();
    let (x, y) = vocabulary_go_key(&app);
    assert_eq!(app.input(Input::Tap(x, y)), Change::Partial);
    assert_eq!(app.screen, Screen::Vocabulary);
    assert_eq!(app.list_page, 2);
    assert!(app.notice.is_none());
    capture_test_screen(
        &app,
        &fonts,
        "READER_VOCABULARY_PAGE_JUMP_RESULT_SCREENSHOT",
        false,
    );
}

#[test]
fn virtual_vocabulary_books_can_be_created_renamed_and_assigned() {
    let fixture = Fixture::new();
    let (mut app, fonts) = reader(&fixture);
    app.show(Screen::VocabularyOptions);
    choose(&mut app, "Filter by book");
    choose(&mut app, "Add virtual book");
    assert!(app.vocabulary_view.rename_book.is_some());
    app.editor.text = "Travel terms".chars().collect();
    app.editor.caret = app.editor.text.len();
    let (x, y) = vocabulary_save_key(&app);
    assert_eq!(app.input(Input::Tap(x, y)), Change::Partial);
    assert!(app.lookup_history.review.books.contains("Travel terms"));
    assert_eq!(app.screen, Screen::VocabularyBooks);
    capture_test_screen(
        &app,
        &fonts,
        "READER_VOCABULARY_VIRTUAL_BOOKS_SCREENSHOT",
        false,
    );

    choose(&mut app, "Add virtual book");
    app.editor.text = "Travel terms".chars().collect();
    app.editor.caret = app.editor.text.len();
    let (x, y) = vocabulary_save_key(&app);
    assert_eq!(app.input(Input::Tap(x, y)), Change::Partial);
    assert!(app.vocabulary_view.rename_book.is_some());
    assert!(
        app.notice
            .as_deref()
            .is_some_and(|notice| notice.contains("already in use"))
    );
    assert_eq!(app.input(Input::PageBack), Change::Partial);
    assert_eq!(app.screen, Screen::VocabularyBooks);

    app.update_lookup_history(|history| {
        history.review.words.insert(
            "shore".into(),
            Entry {
                book: "Field Notes".into(),
                due_at: Some(1),
                ..Default::default()
            },
        );
    })
    .unwrap();
    app.vocabulary_view.word = Some("shore".into());
    app.show(Screen::VocabularyWord);
    choose(&mut app, "Change source book");
    choose(&mut app, "Travel terms");
    assert_eq!(
        app.lookup_history.review.words["shore"].book,
        "Travel terms"
    );

    app.show(Screen::VocabularyOptions);
    choose(&mut app, "Filter by book");
    let (count, rows) = app.list_window();
    let index = rows
        .iter()
        .position(|item| item.title == "Travel terms")
        .unwrap();
    assert!(index < count);
    let rect = crate::app::list_rect(rows.len());
    assert_eq!(
        app.input(Input::LongTap(
            (rect.x + 80) as f32,
            (rect.y + crate::app::ROW_HEIGHT * index as i32 + 35) as f32
        )),
        Change::Partial
    );
    app.editor.text = "Reading set".chars().collect();
    app.editor.caret = app.editor.text.len();
    let (x, y) = vocabulary_save_key(&app);
    assert_eq!(app.input(Input::Tap(x, y)), Change::Partial);
    assert_eq!(app.lookup_history.review.words["shore"].book, "Reading set");
    assert!(app.lookup_history.review.books.contains("Reading set"));
    assert!(!app.lookup_history.review.books.contains("Travel terms"));

    drop(app);
    let reopened = Reader::open(&fixture.root, &fixture.state, fonts).unwrap();
    assert_eq!(
        reopened.lookup_history.review.words["shore"].book,
        "Reading set"
    );
    assert!(reopened.lookup_history.review.books.contains("Reading set"));
}

#[test]
fn koreader_vocabulary_import_previews_merges_without_overwriting_duplicates_or_source() {
    let fixture = Fixture::new();
    let (mut app, fonts) = reader(&fixture);
    app.update_lookup_history(|history| {
        history.review.words.insert(
            "shore".into(),
            Entry {
                book: "My local title".into(),
                reviews: 7,
                streak: 3,
                due_at: Some(999),
                ..Default::default()
            },
        );
        history.vocabulary.push("shore".into());
    })
    .unwrap();

    let database = fixture.root.join("vocabulary_builder.sqlite3");
    let connection = rusqlite::Connection::open(&database).unwrap();
    connection
        .execute_batch(
            "PRAGMA user_version=20240905;
             CREATE TABLE title(id INTEGER PRIMARY KEY, name TEXT UNIQUE, filter INTEGER NOT NULL DEFAULT 1);
             CREATE TABLE vocabulary(
               word TEXT NOT NULL UNIQUE, title_id INTEGER, create_time INTEGER NOT NULL,
               review_time INTEGER, due_time INTEGER NOT NULL, review_count INTEGER NOT NULL DEFAULT 0,
               prev_context TEXT, next_context TEXT, streak_count INTEGER NOT NULL DEFAULT 0, highlight TEXT
             );
             INSERT INTO title VALUES(1, 'Imported title', 1);
             INSERT INTO title VALUES(2, 'Excluded title', 0);
             INSERT INTO title VALUES(3, 'Empty title', 1);
             INSERT INTO vocabulary VALUES('shore', 1, 10, 20, 30, 1, 'old', 'data', 1, NULL);
             INSERT INTO vocabulary VALUES('harbor', 2, 40, NULL, 50, 0, 'near', 'land', 0, 'safe harbor');",
        )
        .unwrap();
    drop(connection);
    let source_before = fs::read(&database).unwrap();

    app.show(Screen::VocabularyOptions);
    choose(&mut app, "Import KOReader vocabulary");
    assert_eq!(app.screen, Screen::VocabularyImport);
    choose(&mut app, "Browse Documents");
    assert_eq!(app.screen, Screen::VocabularyImportFiles);
    choose(&mut app, "vocabulary_builder.sqlite3");
    assert_eq!(app.screen, Screen::VocabularyImport);
    assert!(
        app.items()
            .iter()
            .any(|item| { item.title == "New words" && item.detail.as_deref() == Some("1") })
    );
    assert!(
        app.items()
            .iter()
            .any(|item| { item.title == "Words to skip" && item.detail.as_deref() == Some("1") })
    );
    capture_test_screen(
        &app,
        &fonts,
        "READER_VOCABULARY_SQLITE_IMPORT_PREVIEW_SCREENSHOT",
        false,
    );

    let mut changed_database = source_before.clone();
    changed_database.extend_from_slice(b"changed after preview");
    fs::write(&database, changed_database).unwrap();
    assert!(app.vocabulary_command(Command::ApplyImport).is_err());
    assert!(!app.lookup_history.review.words.contains_key("harbor"));
    fs::write(&database, &source_before).unwrap();

    choose(&mut app, "Import words and titles");
    assert_eq!(app.screen, Screen::VocabularyOptions);
    assert_eq!(app.lookup_history.review.words["shore"].reviews, 7);
    assert_eq!(
        app.lookup_history.review.words["shore"].book,
        "My local title"
    );
    assert_eq!(
        app.lookup_history.review.words["harbor"].book,
        "Excluded title"
    );
    assert_eq!(
        app.lookup_history.review.words["harbor"]
            .highlight
            .as_deref(),
        Some("safe harbor")
    );
    assert!(app.lookup_history.review.books.contains("Empty title"));
    assert!(
        app.lookup_history
            .review
            .excluded_books
            .contains("Excluded title")
    );
    assert_eq!(app.lookup_history.vocabulary.len(), 2);
    assert_eq!(fs::read(&database).unwrap(), source_before);
    assert!(
        app.notice
            .as_deref()
            .is_some_and(|text| text.contains("1 words"))
    );

    let reopened = Reader::open(&fixture.root, &fixture.state, fonts).unwrap();
    assert_eq!(
        reopened.lookup_history.review.words["harbor"]
            .after
            .as_deref(),
        Some("land")
    );
    assert!(
        reopened
            .lookup_history
            .review
            .excluded_books
            .contains("Excluded title")
    );
    assert!(reopened.lookup_history.review.books.contains("Empty title"));
}

#[test]
fn context_segmentation_bounds_unicode_and_unbroken_tokens() {
    let text = "沿岸の小さな灯台では静かな夜に波の音を聞きながら本を読む。".repeat(500);
    for end in [false, true] {
        let context = crate::selection::bounded_context(&text, 15, end);
        assert!(!context.is_empty());
        assert!(context.chars().count() <= 512);
        assert!(crate::selection::word_ranges(&context).count() <= 15);
        let token = "é".repeat(10_000);
        assert_eq!(
            crate::selection::bounded_context(&token, 15, end)
                .chars()
                .count(),
            512
        );
    }
    assert_eq!(
        crate::selection::bounded_context("one, two! three", 2, false),
        "one, two"
    );
    assert_eq!(
        crate::selection::bounded_context("one, two! three", 2, true),
        "two! three"
    );
}

#[test]
fn context_view_turns_with_buttons_swipes_and_returns_to_the_word() {
    let fixture = Fixture::new();
    let (mut app, fonts) = reader(&fixture);
    app.update_lookup_history(|h| {
        h.vocabulary.push("source".into());
        h.review.words.insert(
            "source".into(),
            Entry {
                before: Some("m".repeat(512)),
                after: Some("m".repeat(512)),
                ..Default::default()
            },
        );
    })
    .unwrap();
    app.vocabulary_command(Command::Open("source".into()))
        .unwrap();
    choose(&mut app, "Reading context");
    let paths: Vec<_> = fonts.iter().map(|p| p.display().to_string()).collect();
    let mut canvas = Canvas::new(primitive_app::WIDTH, primitive_app::HEIGHT, &paths).unwrap();
    primitive_app::frame(&app, &mut canvas, false);
    assert!(app.vocabulary_view.text_pages.get() > 1);
    assert_eq!(app.input(Input::PageForward), Change::Partial);
    assert_eq!(app.vocabulary_view.text_page, 1);
    assert_eq!(
        app.input(Input::Swipe {
            dx: 180.0,
            dy: 0.0,
            start_y: 700.0
        }),
        Change::Partial
    );
    assert_eq!(app.vocabulary_view.text_page, 0);
    let back = primitive_ui::back_button(primitive_app::WIDTH as i32);
    app.input(Input::Tap((back.x + 20) as f32, (back.y + 20) as f32));
    assert_eq!(app.screen, Screen::VocabularyWord);
}

#[test]
#[ignore = "requires the owner's cached, unchanged EPUB and PDF documents"]
fn vocabulary_context_and_reviews_preserve_original_documents_and_resume() {
    let fixture = Fixture::new();
    let root =
        PathBuf::from(std::env::var_os("READER_VOCABULARY_ORIGINAL_ROOT").expect("original root"));
    let list = fs::read_to_string(
        std::env::var_os("READER_VOCABULARY_ORIGINAL_LIST").expect("original list"),
    )
    .unwrap();
    let fonts = vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")];
    let mut app = Reader::open(&root, &fixture.state, fonts.clone()).unwrap();
    let mut count = 0;
    for filename in list.lines() {
        let path = root.join(filename);
        let bytes = fs::read(&path).unwrap();
        app.open_path(&path).unwrap();
        let mut word = None;
        if let Some(active) = &mut app.active {
            for chapter in 0..active.reading.probe.chapter_count().min(8) {
                active.reading.jump(chapter, None).unwrap();
                let probe = &active.reading.probe;
                let selected = probe.source.blocks.iter().find_map(|block| {
                    let range = crate::selection::word_ranges(&block.text).find(|r| {
                        let s = &block.text[r.clone()];
                        (2..=128).contains(&s.chars().count()) && s.chars().any(char::is_alphabetic)
                    })?;
                    let start = probe.anchor(block.key, range.start);
                    let end = probe.anchor(block.key, range.end);
                    probe.select_range(&start, &end)
                });
                if let Some(selected) = selected {
                    word = Some(selected.text.clone());
                    app.selection = Some(selected);
                    break;
                }
            }
        } else if let Some(fixed) = &mut app.fixed {
            for page in 0..fixed.reading.count().min(8) {
                let layer = fixed.reading.page_text(page).unwrap();
                let selected = layer.words.iter().find(|w| {
                    let s = &layer.text[w.bytes.clone()];
                    (2..=128).contains(&s.chars().count()) && s.chars().any(char::is_alphabetic)
                });
                if let Some(selected) = selected {
                    word = Some(layer.text[selected.bytes.clone()].to_owned());
                    let b = selected.bounds;
                    app.pdf_selection = crate::fixed_session::PdfSelection::at(
                        page,
                        hayro::kurbo::Point::new(
                            f64::from((b.x0 + b.x1) / 2.0),
                            f64::from((b.y0 + b.y1) / 2.0),
                        ),
                        layer,
                    );
                    assert!(app.pdf_selection.is_some());
                    break;
                }
            }
        }
        let word = word.expect("readable source word");
        if let Some(selected) = app.pdf_selection.take() {
            app.follow_fixed(selected.page(), None).unwrap();
            app.pdf_selection = Some(selected);
        }
        app.record_position();
        let position = app.current_position().unwrap();
        let entry = app.vocabulary_entry(&word);
        assert!(entry.before.is_some() || entry.after.is_some());
        assert!(!entry.book.is_empty());
        assert_eq!(entry.highlight.as_deref(), Some(word.as_str()));
        let before = entry.before.clone();
        let after = entry.after.clone();
        app.update_lookup_history(|h| {
            if !h.vocabulary.contains(&word) {
                h.vocabulary.insert(0, word.clone());
            }
            h.review.remember(&word, entry, now());
        })
        .unwrap();
        app.vocabulary_command(Command::Open(word.clone())).unwrap();
        choose(&mut app, "Got it");
        choose(&mut app, "Undo last review");
        app.save().unwrap();
        let mut reopened = Reader::open(&root, &fixture.state, fonts.clone()).unwrap();
        assert_eq!(reopened.lookup_history.review.words[&word].before, before);
        assert_eq!(reopened.lookup_history.review.words[&word].after, after);
        reopened.activate(Action::Continue).unwrap();
        assert_eq!(reopened.current_position(), Some(position));
        assert_eq!(fs::read(&path).unwrap(), bytes);
        count += 1;
    }
    assert!(count >= 4);
}

#[test]
#[ignore = "requires vectors produced by the pinned upstream Lua scheduling method"]
fn upstream_vocabulary_schedule_vectors_match() {
    let path =
        std::env::var_os("READER_VOCABULARY_REFERENCE").expect("READER_VOCABULARY_REFERENCE");
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    assert!(rows.len() > 2000);
    for row in rows {
        let mut entry = Entry {
            reviews: row[0].as_u64().unwrap() as u32,
            streak: row[1].as_u64().unwrap() as u32,
            ..Default::default()
        };
        let got = row[2].as_bool().unwrap();
        let time = row[3].as_u64().unwrap();
        entry.review(got, time);
        assert_eq!(
            (
                entry.reviews as u64,
                entry.streak as u64,
                entry.due_at.unwrap()
            ),
            (
                row[4].as_u64().unwrap(),
                row[5].as_u64().unwrap(),
                row[6].as_u64().unwrap()
            )
        );
    }
}

#[test]
fn vocabulary_search_takes_koreaders_like_wildcards() {
    // Without wildcards the text may appear anywhere.
    assert!(word_matches("ide", "tide"));
    assert!(!word_matches("x", "tide"));
    // `%` any letters, `_` one letter, matched against the whole word.
    assert!(word_matches("t%", "tide"));
    assert!(!word_matches("t%", "estuary"));
    assert!(word_matches("t_de", "tide"));
    assert!(!word_matches("t_e", "tide"));
    assert!(word_matches("%ar%", "harbour"));
    assert!(word_matches("%", "anything"));
    assert!(word_matches("_a%r", "harbour"));
}

#[test]
fn a_saved_word_can_be_copied_like_koreader() {
    let fixture = Fixture::new();
    let (mut app, _) = reader(&fixture);
    app.update_lookup_history(|h| {
        h.save_word("dusk");
        h.review.remember("dusk", Entry::default(), 100);
    })
    .unwrap();
    app.clipboard_text = None;
    app.vocabulary_command(Command::Open("dusk".into()))
        .unwrap();
    assert!(
        app.items()
            .iter()
            .any(|item| matches!(item.action, Action::Vocabulary(Command::Copy)))
    );
    app.vocabulary_command(Command::Copy).unwrap();
    assert_eq!(app.clipboard_text.as_deref(), Some("dusk"));
    assert_eq!(app.notice.as_deref(), Some("Word copied to clipboard."));
}

#[test]
fn quick_deletion_removes_tapped_words_and_books_can_be_selected_in_bulk() {
    let fixture = Fixture::new();
    let (mut app, _) = reader(&fixture);
    app.update_lookup_history(|h| {
        for (word, book) in [("dusk", "Harbour"), ("tide", "Estuary")] {
            h.save_word(word);
            h.review.remember(
                word,
                Entry {
                    book: book.into(),
                    ..Entry::default()
                },
                100,
            );
        }
    })
    .unwrap();
    app.show(Screen::Vocabulary);
    app.vocabulary_command(Command::ToggleQuickDelete).unwrap();
    let row = app
        .items()
        .into_iter()
        .find(|item| item.title == "dusk")
        .unwrap();
    assert!(matches!(
        &row.action,
        Action::Vocabulary(Command::QuickRemove(word)) if word == "dusk"
    ));
    app.activate(row.action).unwrap();
    assert!(!app.lookup_history.review.words.contains_key("dusk"));
    assert!(app.lookup_history.review.words.contains_key("tide"));

    app.vocabulary_command(Command::DeselectAllBooks).unwrap();
    assert!(app.lookup_history.review.excluded_books.contains("Estuary"));
    app.vocabulary_command(Command::SelectAllBooks).unwrap();
    assert!(app.lookup_history.review.excluded_books.is_empty());
}

#[test]
fn listed_words_review_inline_and_look_up_on_tap_like_koreader() {
    let fixture = Fixture::new();
    let (mut app, _) = reader(&fixture);
    let at = now();
    app.update_lookup_history(|h| {
        h.review
            .remember("tide", Default::default(), at.saturating_sub(600));
    })
    .unwrap();
    app.show(Screen::Vocabulary);
    let (_, rows) = app.list_window();
    let tide = rows.iter().position(|item| item.title == "tide").unwrap();
    let row = app.list_geometry().row(tide);
    assert_eq!(app.vocabulary_row_buttons(&rows[tide], row).len(), 3);
    tap_row_button(&mut app, "tide", "Got it");
    assert_eq!(app.screen, Screen::Vocabulary);
    let reviewed = app.lookup_history.review.words["tide"].clone();
    assert_eq!(reviewed.streak, 1);
    assert!(reviewed.due_at.unwrap() > now());
    // Not due any more: only the details button stays.
    let (_, rows) = app.list_window();
    let tide = rows.iter().position(|item| item.title == "tide").unwrap();
    assert_eq!(app.vocabulary_row_buttons(&rows[tide], row).len(), 1);
    // The rest of the row looks the word up without counting a new lookup.
    choose(&mut app, "tide");
    assert_eq!(app.screen, Screen::Definition);
    assert_eq!(app.definition_word, "tide");
    assert_eq!(app.lookup_history.review.words["tide"], reviewed);
    let (_, close, _) = app.definition_layout();
    assert_eq!(
        app.input(Input::Tap((close.x + 10) as f32, (close.y + 10) as f32)),
        Change::Partial
    );
    assert_eq!(app.screen, Screen::Vocabulary);
    tap_row_button(&mut app, "tide", "…");
    assert_eq!(app.screen, Screen::VocabularyWord);
}

#[test]
fn overdue_words_show_how_long_they_waited_like_koreader() {
    let language = InterfaceLanguage::English;
    let at = now();
    let entry = |due: u64| Entry {
        due_at: Some(due),
        ..Default::default()
    };
    assert_eq!(due(&entry(at), language), "Due now");
    assert_eq!(due(&entry(at - 5 * 60), language), "Due 5 min ago");
    assert_eq!(due(&entry(at - 3 * 3600), language), "Due 3 h ago");
    assert_eq!(due(&entry(at - 86_400), language), "Due 1 day ago");
    assert_eq!(due(&entry(at - 4 * 86_400), language), "Due 4 days ago");
    assert_eq!(due(&entry(at + 600), language), "Due in 10 min");
}
