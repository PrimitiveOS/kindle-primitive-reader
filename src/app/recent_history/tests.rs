use super::*;
use crate::app::tests::{Fixture, tap_reading_control};
use primitive_app::{App, Change};

#[test]
fn recently_read_shows_dates_stars_filters_and_removal_like_koreader() {
    let fixture = Fixture::new();
    let mut app = fixture.app();
    app.open_path(&fixture.book).unwrap();
    let id = app.open_book_id().unwrap();
    let entry = app.active.as_ref().unwrap().entry.clone();
    app.activate(Action::ToggleBookmark).unwrap();
    assert!(app.library.state(id).unwrap().last_read_at.is_some());
    app.library.create_collection("Coast").unwrap();
    app.library
        .set_collection_membership("Coast", id, true)
        .unwrap();
    app.save().unwrap();
    app.close_book_to_library();

    app.activate(Action::ListBooks(BookList::Recent)).unwrap();
    let items = app.items();
    let row = items
        .iter()
        .find(|item| matches!(item.action, Action::OpenTracked(book) if book == id))
        .expect("the opened book is in Recently read");
    let detail = row.detail.as_deref().unwrap();
    let today = last_read_label(app.library.state(id).unwrap().last_read_at, false, false).unwrap();
    assert!(detail.starts_with(&format!("☆ {today} · ")), "{detail}");
    assert!(
        items
            .iter()
            .any(|item| matches!(item.action, Action::RecentHistory(Command::ChooseFilter)))
    );

    // Filter by status: the book is being read, not finished.
    app.activate(Action::RecentHistory(Command::SetFilter(Filter::Status(
        ReadingStatus::Finished,
    ))))
    .unwrap();
    assert!(
        app.items()
            .iter()
            .all(|item| !matches!(item.action, Action::OpenTracked(_)))
    );
    app.activate(Action::RecentHistory(Command::SetFilter(
        Filter::Collection("Coast".into()),
    )))
    .unwrap();
    assert!(
        app.items()
            .iter()
            .any(|item| matches!(item.action, Action::OpenTracked(book) if book == id))
    );
    app.activate(Action::RecentHistory(Command::ChooseFilter))
        .unwrap();
    assert_eq!(app.screen, Screen::RecentFilter);
    assert!(
        app.items()
            .iter()
            .any(|item| item.title == "Coast" && item.detail.as_deref() == Some("Selected"))
    );
    app.activate(Action::RecentHistory(Command::SetFilter(Filter::All)))
        .unwrap();

    // Book details offer the book's bookmarks and its export, as the History hold does.
    app.organize_book(entry.clone(), Screen::BookList).unwrap();
    let rows = app.items_for(Screen::BookDetails);
    assert!(
        rows.iter()
            .any(|item| item.title == "Bookmarks and highlights")
    );
    let export = rows
        .into_iter()
        .find(|item| item.title == "Export highlights")
        .expect("Book details offer the export");
    app.activate(export.action).unwrap();
    assert_eq!(
        app.screen,
        Screen::LibraryExport(crate::app::library_export::Page::Options)
    );

    // Remove from history keeps the reading position.
    app.organize_book(entry.clone(), Screen::BookList).unwrap();
    let position = app.library.state(id).unwrap().position.clone();
    let remove = app
        .items_for(Screen::BookDetails)
        .into_iter()
        .find(|item| matches!(item.action, Action::RecentHistory(Command::Remove(_))))
        .expect("Book details offers Remove from history");
    app.activate(remove.action).unwrap();
    assert_eq!(app.notice.as_deref(), Some("Removed from history"));
    assert!(app.library.recently_read().all(|book| book.id != id));
    assert_eq!(app.library.state(id).unwrap().position, position);
    // Opening the book again brings it back.
    app.open_path(&fixture.book).unwrap();
    assert!(app.library.recently_read().any(|book| book.id == id));
}

#[test]
fn finished_books_can_keep_their_history_place_like_koreader() {
    let fixture = Fixture::new();
    let mut app = fixture.app();
    app.open_path(&fixture.book).unwrap();
    let id = app.open_book_id().unwrap();
    app.library
        .state_mut(id)
        .unwrap()
        .set_status(crate::library::ReadingStatus::Finished);
    app.library.state_mut(id).unwrap().last_read_at = Some(1_000);
    app.save().unwrap();
    app.close_book_to_library();
    app.activate(Action::ListBooks(BookList::Recent)).unwrap();
    let toggle = app
        .items()
        .into_iter()
        .find(|item| item.title == "Freeze finished books")
        .unwrap();
    app.activate(toggle.action).unwrap();
    assert!(app.controls.freeze_finished_history);
    assert!(app.library.freeze_finished);
    app.open_path(&fixture.book).unwrap();
    assert_eq!(app.library.state(id).unwrap().last_read_at, Some(1_000));
}

#[test]
fn books_removed_outside_reader_stay_dimmed_in_history_until_cleared_like_koreader() {
    let fixture = Fixture::new();
    let mut app = fixture.app();
    app.open_path(&fixture.book).unwrap();
    let id = app.open_book_id().unwrap();
    app.activate(Action::ToggleBookmark).unwrap();
    app.save().unwrap();
    app.close_book_to_library();
    // The file goes away over USB, not through Reader.
    std::fs::remove_file(&fixture.book).unwrap();

    app.activate(Action::ListBooks(BookList::Recent)).unwrap();
    let items = app.items();
    let row = items
        .iter()
        .find(|item| matches!(item.action, Action::OpenTracked(book) if book == id))
        .expect("a gone book stays in History");
    assert!(row.dim);
    let detail = row.detail.as_deref().unwrap();
    assert!(detail.starts_with("Deleted "), "{detail}");
    // KOReader's date and time: "2026-12-24 18:03".
    let when = last_read_label(app.library.state(id).unwrap().last_read_at, false, false).unwrap();
    assert_eq!(when.len(), 16);
    assert!(detail.contains(&when), "{detail}");
    let clear = items
        .iter()
        .find(|item| {
            matches!(
                item.action,
                Action::RecentHistory(Command::ConfirmClearDeleted)
            )
        })
        .expect("Clear history of deleted files");
    assert_eq!(clear.title, "Clear history of deleted files");
    assert_eq!(clear.detail.as_deref(), Some("1 book"));
    crate::app::tests::capture_test_screen(
        &app,
        &[crate::test_fixture("fonts/NotoSans-Regular.ttf")],
        "READER_HISTORY_DELETED_SCREENSHOT",
        false,
    );

    // The filter counts books by status, with gone books under Deleted only.
    app.activate(Action::RecentHistory(Command::ChooseFilter))
        .unwrap();
    let titles = app
        .items()
        .into_iter()
        .map(|item| item.title)
        .collect::<Vec<_>>();
    assert!(titles.contains(&"All books (1)".to_owned()), "{titles:?}");
    assert!(titles.contains(&"Deleted (1)".to_owned()), "{titles:?}");
    assert!(titles.contains(&"Reading (0)".to_owned()), "{titles:?}");
    app.activate(Action::RecentHistory(Command::SetFilter(Filter::Deleted)))
        .unwrap();
    assert!(
        app.items()
            .iter()
            .any(|item| matches!(item.action, Action::OpenTracked(book) if book == id))
    );

    // Shorten date/time: yy-mm-dd.
    let controls = app.controls;
    app.activate(Action::SetReadingControls(
        crate::reading_controls::ReadingControls {
            history_short_dates: true,
            ..controls
        },
    ))
    .unwrap();
    let short = last_read_label(app.library.state(id).unwrap().last_read_at, true, false).unwrap();
    assert_eq!(short.len(), 8);
    assert!(app.items().iter().any(|item| {
        item.detail
            .as_deref()
            .is_some_and(|detail| detail.contains(&short))
    }));

    // Clear asks first, then removes the gone book; its reading data stays.
    app.activate(Action::RecentHistory(Command::ConfirmClearDeleted))
        .unwrap();
    crate::app::tests::capture_test_screen(
        &app,
        &[crate::test_fixture("fonts/NotoSans-Regular.ttf")],
        "READER_CONFIRM_PROMPT_SCREENSHOT",
        false,
    );
    let confirm = app.confirm_prompt_button().expect("confirmation");
    assert_eq!(
        app.input(primitive_ui::Input::Tap(
            (confirm.x + confirm.w / 2) as f32,
            (confirm.y + confirm.h / 2) as f32,
        )),
        primitive_app::Change::Partial
    );
    assert!(app.confirm_prompt.is_none());
    assert!(app.library.state(id).unwrap().history_hidden);
    assert!(app.library.state(id).unwrap().bookmarks.len() == 1);
    assert_eq!(app.recent_filter, Filter::All);
}

#[test]
fn auto_remove_clears_gone_books_from_history_like_koreader() {
    let fixture = Fixture::new();
    let mut app = fixture.app();
    app.open_path(&fixture.book).unwrap();
    let id = app.open_book_id().unwrap();
    app.save().unwrap();
    app.close_book_to_library();
    std::fs::remove_file(&fixture.book).unwrap();
    assert!(app.library.history().any(|book| book.id == id));

    let controls = app.controls;
    app.activate(Action::SetReadingControls(
        crate::reading_controls::ReadingControls {
            history_autoremove_deleted: true,
            ..controls
        },
    ))
    .unwrap();
    assert!(app.library.state(id).unwrap().history_hidden);
    app.activate(Action::ListBooks(BookList::Recent)).unwrap();
    assert!(
        app.items()
            .iter()
            .all(|item| !matches!(item.action, Action::OpenTracked(book) if book == id))
    );
}

#[test]
fn last_and_previous_documents_name_their_file_and_ask_on_hold_like_koreader() {
    let fixture = Fixture::new();
    let second = fixture.root.join("Sea Wall.epub");
    std::fs::write(
        &second,
        include_bytes!("../../../tests/fixtures/long-chapter.epub"),
    )
    .unwrap();
    let mut app = fixture.app();
    app.open_path(&fixture.book).unwrap();
    let first = app.open_book_id().unwrap();
    let first_name = fixture
        .book
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    app.save().unwrap();
    app.open_path(&second).unwrap();
    app.save().unwrap();

    assert_eq!(app.previous_document_title(), "Open previous document");
    let controls = app.controls;
    app.activate(Action::SetReadingControls(
        crate::reading_controls::ReadingControls {
            last_file_names: true,
            ..controls
        },
    ))
    .unwrap();
    assert_eq!(
        app.previous_document_title(),
        format!("Previous: {first_name}")
    );

    // Holding Open previous document asks first, naming the file.
    app.open_reading_edge(true, 630.);
    assert_eq!(tap_reading_control(&mut app, "More"), Change::Partial);
    assert_eq!(tap_reading_control(&mut app, "Library"), Change::Partial);
    let row = app.visible_setting(&app.previous_document_title()).unwrap();
    app.input(primitive_ui::Input::LongTap(
        (row.x + row.w / 2) as f32,
        (row.y + row.h / 2) as f32,
    ));
    let prompt = app.confirm_prompt.as_ref().expect("confirmation");
    assert_eq!(prompt.title, "Open previous document");
    assert!(
        prompt
            .body
            .starts_with("Would you like to open the previous document: ")
            && prompt.body.ends_with(&format!("{first_name}?")),
        "{}",
        prompt.body
    );
    let confirm = app.confirm_prompt_button().unwrap();
    app.input(primitive_ui::Input::Tap(
        (confirm.x + confirm.w / 2) as f32,
        (confirm.y + confirm.h / 2) as f32,
    ));
    assert_eq!(app.open_book_id(), Some(first));

    // The library's Continue reading row becomes "Last: file".
    app.close_book_to_library();
    let continue_row = app
        .library_items()
        .find(|item| matches!(item.action, Action::Continue))
        .expect("Continue reading");
    assert_eq!(continue_row.title, format!("Last: {first_name}"));
}
