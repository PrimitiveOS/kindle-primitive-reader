use super::*;
use crate::app::tests::Fixture;
use primitive_app::App;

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
    let today = last_read_label(crate::mark_time::now()).unwrap();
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
