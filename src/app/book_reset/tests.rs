use super::*;
use crate::app::tests::Fixture;
use primitive_app::App;

#[test]
fn reset_forgets_only_the_chosen_parts_of_a_book_like_koreader() {
    let fixture = Fixture::new();
    let mut app = fixture.app();
    app.open_path(&fixture.book).unwrap();
    app.activate(Action::ToggleBookmark).unwrap();
    let entry = app.active.as_ref().unwrap().entry.clone();
    let id = app.open_book_id().unwrap();
    let state = app.library.track(&entry, id);
    state.imported_document_properties.title = Some("Harbor notes".into());
    state.favorite = true;
    app.library.create_collection("Coast").unwrap();
    app.library
        .set_collection_membership("Coast", id, true)
        .unwrap();
    assert!(!app.library.state(id).unwrap().bookmarks.is_empty());

    // The open book cannot be reset, as in KOReader's file browser.
    app.organize_book(entry.clone(), Screen::Book).unwrap();
    assert!(
        app.items_for(Screen::BookDetails)
            .iter()
            .all(|item| !matches!(item.action, Action::BookReset(_)))
    );
    assert!(app.book_reset_command(Command::Open).is_err());

    app.save().unwrap();
    app.close_book_to_library();
    app.organize_book(entry.clone(), Screen::Library).unwrap();
    assert!(
        app.items_for(Screen::BookDetails)
            .iter()
            .any(|item| matches!(item.action, Action::BookReset(Command::Open)))
    );
    app.activate(Action::BookReset(Command::Open)).unwrap();
    assert_eq!(app.screen, Screen::BookReset);
    // Settings and metadata are saved; no custom cover.
    assert!(app.book_reset_checked(Part::Settings));
    assert!(app.book_reset_checked(Part::Metadata));
    assert!(!app.book_reset_checked(Part::Cover));
    let cover_row = app
        .items()
        .into_iter()
        .find(|item| item.title == "Custom cover image")
        .unwrap();
    assert!(matches!(cover_row.action, Action::Heading));

    // Keep the metadata, forget the reading data.
    app.activate(Action::BookReset(Command::Toggle(Part::Metadata)))
        .unwrap();
    app.activate(Action::BookReset(Command::Confirm)).unwrap();
    assert_eq!(app.screen, Screen::BookDetails);
    assert_eq!(app.notice.as_deref(), Some("Book reset"));
    let state = app.library.state(id).unwrap();
    assert!(state.bookmarks.is_empty());
    assert!(state.position.is_none());
    assert_eq!(
        state.imported_document_properties.title.as_deref(),
        Some("Harbor notes")
    );
    assert!(state.favorite);
    assert!(app.library.collections()[0].contains(id));

    // A second reset forgets the metadata too.
    app.activate(Action::BookReset(Command::Open)).unwrap();
    app.activate(Action::BookReset(Command::Toggle(Part::Settings)))
        .unwrap();
    app.activate(Action::BookReset(Command::Confirm)).unwrap();
    assert!(
        app.library
            .state(id)
            .unwrap()
            .imported_document_properties
            .title
            .is_none()
    );
    app.activate(Action::BookReset(Command::Open)).unwrap();
    for part in [Part::Settings, Part::Metadata] {
        if app.book_reset_checked(part) {
            app.activate(Action::BookReset(Command::Toggle(part)))
                .unwrap();
        }
    }
    assert!(app.book_reset_command(Command::Confirm).is_err());
}
