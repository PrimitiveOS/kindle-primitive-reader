use super::*;
use crate::app::tests::Fixture;
use std::fs;

fn book(fixture: &Fixture, app: &mut Reader, folder: &str, name: &str, pages: usize) -> u64 {
    let dir = fixture.root.join(folder);
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    // Books are identified by content: each test book has its own page count.
    fs::write(&path, crate::fixed_session::tests::striped_pdf_bytes(pages)).unwrap();
    app.open_path(&path).unwrap();
    let id = app.open_book_id().unwrap();
    app.close_book_to_library();
    id
}

#[test]
fn collections_sort_arrange_bulk_edit_and_follow_folders_like_koreader() {
    let fixture = Fixture::new();
    let mut app = fixture.app();
    let a = book(&fixture, &mut app, "Shelf", "Beta.pdf", 2);
    let b = book(&fixture, &mut app, "Shelf", "Alpha notes.pdf", 3);
    let c = book(&fixture, &mut app, "Other", "Gamma survey.pdf", 4);
    app.library.scan().unwrap();
    app.library.create_collection("Coast").unwrap();
    app.library.create_collection("Inland").unwrap();
    for id in [a, b, c] {
        app.library
            .set_collection_membership("Coast", id, true)
            .unwrap();
    }
    app.activate(Action::ListBooks(BookList::Collection("Coast".into())))
        .unwrap();
    app.collection_tool_command(Command::Open).unwrap();
    assert_eq!(app.screen, Screen::CollectionTools(Page::Options));

    // Sort by title, then arrange by hand (which returns to manual order).
    app.collection_tool_command(Command::CycleSort).unwrap();
    let ids = |app: &Reader| -> Vec<u64> {
        app.library
            .collection_books("Coast")
            .iter()
            .map(|book| book.id)
            .collect()
    };
    let titles: Vec<_> = app
        .library
        .collection_books("Coast")
        .iter()
        .map(|book| book.title.to_lowercase())
        .collect();
    let mut sorted = titles.clone();
    sorted.sort();
    assert_eq!(titles, sorted);
    app.collection_tool_command(Command::Pick(c)).unwrap();
    app.collection_tool_command(Command::Pick(a)).unwrap();
    assert_eq!(
        app.library.collection("Coast").unwrap().book_ids(),
        &[c, a, b]
    );
    assert_eq!(
        app.library.collection("Coast").unwrap().sort,
        CollectionSort::Manual
    );
    assert_eq!(ids(&app), vec![c, a, b]);

    // Bulk copy, move and remove.
    app.collection_tool_command(Command::Toggle(a)).unwrap();
    app.collection_tool_command(Command::CopySelected("Inland".into()))
        .unwrap();
    assert!(app.library.collection("Inland").unwrap().contains(a));
    assert!(app.library.collection("Coast").unwrap().contains(a));
    app.collection_tool_command(Command::Toggle(b)).unwrap();
    app.collection_tool_command(Command::MoveSelected("Inland".into()))
        .unwrap();
    assert!(!app.library.collection("Coast").unwrap().contains(b));
    assert!(app.library.collection("Inland").unwrap().contains(b));
    app.collection_tool_command(Command::SelectAll).unwrap();
    app.collection_tool_command(Command::RemoveSelected)
        .unwrap();
    assert!(
        app.library
            .collection("Coast")
            .unwrap()
            .book_ids()
            .is_empty()
    );

    // Add a folder once, then connect one: new books there join on opening.
    app.collection_tool_command(Command::AddFolder).unwrap();
    assert_eq!(app.screen, Screen::CollectionTools(Page::ChooseFolder));
    app.collection_tool_command(Command::Browse("Shelf".into()))
        .unwrap();
    app.collection_tool_command(Command::UseFolder).unwrap();
    let coast = app.library.collection("Coast").unwrap();
    assert!(coast.contains(a) && coast.contains(b) && !coast.contains(c));
    app.collection_tool_command(Command::ConnectFolder).unwrap();
    app.collection_tool_command(Command::Browse("Other".into()))
        .unwrap();
    app.collection_tool_command(Command::UseFolder).unwrap();
    assert_eq!(app.screen, Screen::CollectionTools(Page::Folders));
    assert_eq!(
        app.library.collection("Coast").unwrap().folders,
        vec![PathBuf::from("Other")]
    );
    let d = book(&fixture, &mut app, "Other", "Delta.pdf", 5);
    app.library.scan().unwrap();
    app.activate(Action::ListBooks(BookList::Collection("Coast".into())))
        .unwrap();
    assert!(app.library.collection("Coast").unwrap().contains(d));
    app.collection_tool_command(Command::Disconnect("Other".into()))
        .unwrap();
    assert!(app.library.collection("Coast").unwrap().folders.is_empty());

    // A default collection opens straight from "Open collections".
    app.collection_tool_command(Command::ToggleDefault).unwrap();
    assert_eq!(app.library.default_collection(), Some("Coast"));
    app.show(Screen::Book);
    app.dispatch_gesture_binding(crate::app::gestures::Binding::OpenCollections, None);
    assert_eq!(app.screen, Screen::BookList);
    assert!(matches!(&app.book_list, Some(BookList::Collection(name)) if name == "Coast"));
    app.collection_tool_command(Command::ToggleDefault).unwrap();
    assert_eq!(app.library.default_collection(), None);

    // The collection list can be arranged too.
    app.show(Screen::CollectionTools(Page::ArrangeCollections));
    app.collection_tool_command(Command::PickCollection("Inland".into()))
        .unwrap();
    app.collection_tool_command(Command::PickCollection("Coast".into()))
        .unwrap();
    let names: Vec<_> = app
        .library
        .collections()
        .iter()
        .map(|collection| collection.name.as_str())
        .collect();
    assert_eq!(names, ["Inland", "Coast"]);
}

#[test]
fn collections_filter_by_status_and_author_like_koreader() {
    let fixture = Fixture::new();
    let mut app = fixture.app();
    let a = book(&fixture, &mut app, "Shelf", "Beta.pdf", 2);
    let b = book(&fixture, &mut app, "Shelf", "Alpha notes.pdf", 3);
    app.library.create_collection("Coast").unwrap();
    for id in [a, b] {
        app.library
            .set_collection_membership("Coast", id, true)
            .unwrap();
    }
    app.library
        .state_mut(a)
        .unwrap()
        .set_status(crate::library::ReadingStatus::Finished);
    app.library.state_mut(b).unwrap().author = Some("Mara Quay".into());
    app.activate(Action::ListBooks(BookList::Collection("Coast".into())))
        .unwrap();
    app.collection_tool_command(Command::Open).unwrap();
    let ids = |app: &Reader| -> Vec<u64> {
        app.library
            .collection_books("Coast")
            .iter()
            .map(|book| book.id)
            .collect()
    };
    assert_eq!(ids(&app).len(), 2);
    // Hide finished books (the fourth status).
    app.collection_tool_command(Command::ToggleStatus(3))
        .unwrap();
    assert_eq!(ids(&app), vec![b]);
    app.collection_tool_command(Command::ToggleStatus(3))
        .unwrap();
    app.collection_tool_command(Command::CycleAuthor).unwrap();
    assert_eq!(
        app.library.collection("Coast").unwrap().author.as_deref(),
        Some("Mara Quay")
    );
    assert_eq!(ids(&app), vec![b]);
    assert!(
        app.items()
            .iter()
            .any(|item| item.title == "Reset all filters")
    );
    app.collection_tool_command(Command::ResetFilters).unwrap();
    assert_eq!(ids(&app).len(), 2);
}

#[test]
fn list_search_matches_series_keywords_and_description_like_koreader() {
    let fixture = Fixture::new();
    let mut app = fixture.app();
    let id = book(&fixture, &mut app, "Shelf", "Plain.pdf", 2);
    let state = app.library.state_mut(id).unwrap();
    state.imported_document_properties.series = Some("Harbor Charts".into());
    state.imported_document_properties.keywords = Some("tides\nsoundings".into());
    state.imported_document_properties.description = Some("A pilot's survey.".into());
    let state = app.library.state(id).unwrap();
    assert!(crate::app::book_matches(state, "harbor"));
    assert!(crate::app::book_matches(state, "soundings"));
    assert!(crate::app::book_matches(state, "pilot survey"));
    assert!(!crate::app::book_matches(state, "lighthouse"));
}

#[test]
fn collections_also_sort_by_series_and_rating_like_koreader() {
    let fixture = Fixture::new();
    let mut app = fixture.app();
    let a = book(&fixture, &mut app, "Shelf", "One.pdf", 2);
    let b = book(&fixture, &mut app, "Shelf", "Two.pdf", 3);
    app.library.create_collection("Coast").unwrap();
    for id in [a, b] {
        app.library
            .set_collection_membership("Coast", id, true)
            .unwrap();
    }
    let state = app.library.state_mut(a).unwrap();
    state.imported_document_properties.series = Some("Tides".into());
    state.imported_document_properties.series_index = Some("2".into());
    state.rating = Some(2);
    let state = app.library.state_mut(b).unwrap();
    state.imported_document_properties.series = Some("Tides".into());
    state.imported_document_properties.series_index = Some("1".into());
    state.rating = Some(5);
    let ids = |app: &Reader| -> Vec<u64> {
        app.library
            .collection_books("Coast")
            .iter()
            .map(|book| book.id)
            .collect()
    };
    app.library
        .set_collection_sort("Coast", CollectionSort::Series)
        .unwrap();
    assert_eq!(ids(&app), vec![b, a]);
    app.library
        .set_collection_sort("Coast", CollectionSort::Rating)
        .unwrap();
    assert_eq!(ids(&app), vec![b, a]);
    app.library
        .state_mut(a)
        .unwrap()
        .imported_document_properties
        .keywords = Some("anchors".into());
    app.library
        .state_mut(b)
        .unwrap()
        .imported_document_properties
        .keywords = Some("tides, wind".into());
    app.library
        .set_collection_sort("Coast", CollectionSort::Keywords)
        .unwrap();
    assert_eq!(ids(&app), vec![a, b]);
}

#[test]
fn collections_filter_by_series_language_and_keyword_like_koreader() {
    let fixture = Fixture::new();
    let mut app = fixture.app();
    let a = book(&fixture, &mut app, "Shelf", "One.pdf", 2);
    let b = book(&fixture, &mut app, "Shelf", "Two.pdf", 3);
    app.library.create_collection("Coast").unwrap();
    for id in [a, b] {
        app.library
            .set_collection_membership("Coast", id, true)
            .unwrap();
    }
    let properties = &mut app
        .library
        .state_mut(a)
        .unwrap()
        .imported_document_properties;
    properties.series = Some("Tides".into());
    properties.language = Some("fr".into());
    properties.keywords = Some("harbor, pilots".into());
    app.activate(Action::ListBooks(BookList::Collection("Coast".into())))
        .unwrap();
    app.collection_tool_command(Command::Open).unwrap();
    let ids = |app: &Reader| -> Vec<u64> {
        app.library
            .collection_books("Coast")
            .iter()
            .map(|book| book.id)
            .collect()
    };
    for which in 0..3 {
        app.collection_tool_command(Command::CycleProperty(which))
            .unwrap();
        assert_eq!(ids(&app), vec![a], "filter {which}");
        app.collection_tool_command(Command::ResetFilters).unwrap();
        assert_eq!(ids(&app).len(), 2);
    }
    app.collection_tool_command(Command::CycleProperty(2))
        .unwrap();
    assert_eq!(
        app.library.collection("Coast").unwrap().keyword.as_deref(),
        Some("harbor")
    );
}

#[test]
fn connected_folders_can_add_only_one_file_type_like_koreader() {
    let fixture = Fixture::new();
    let mut app = fixture.app();
    let shelf = fixture.root.join("Shelf");
    fs::create_dir_all(&shelf).unwrap();
    fs::write(
        shelf.join("Chart.pdf"),
        crate::fixed_session::tests::striped_pdf_bytes(2),
    )
    .unwrap();
    fs::write(shelf.join("Notes.txt"), "Tide.").unwrap();
    app.library.scan().unwrap();
    app.library.create_collection("Coast").unwrap();
    app.activate(Action::ListBooks(BookList::Collection("Coast".into())))
        .unwrap();
    app.collection_tool_command(Command::Open).unwrap();
    app.collection_tool_command(Command::CycleFolderType)
        .unwrap();
    app.collection_tool_command(Command::CycleFolderType)
        .unwrap();
    assert_eq!(
        app.library
            .collection("Coast")
            .unwrap()
            .folder_type
            .as_deref(),
        Some("pdf")
    );
    app.collection_tool_command(Command::ConnectFolder).unwrap();
    app.collection_tool_command(Command::Browse("Shelf".into()))
        .unwrap();
    app.collection_tool_command(Command::UseFolder).unwrap();
    let titles: Vec<_> = app
        .library
        .collection_books("Coast")
        .iter()
        .map(|book| book.path.clone())
        .collect();
    assert_eq!(titles, [PathBuf::from("Shelf/Chart.pdf")]);
}
