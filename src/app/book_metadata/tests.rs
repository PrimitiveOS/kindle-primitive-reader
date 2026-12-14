use super::*;
use crate::app::{Action, tests::Fixture};
use primitive_app::App;
use std::fs;

fn tap(rect: Rect) -> Input {
    Input::Tap((rect.x + rect.w / 2) as f32, (rect.y + rect.h / 2) as f32)
}

fn settle_metadata(app: &mut Reader) {
    for _ in 0..16 {
        let Some(deadline) = app.bookmark_metadata_deadline() else {
            return;
        };
        app.tick(deadline);
    }
}

#[test]
fn descriptive_metadata_edits_persist_without_changing_source_documents() {
    let fixture = Fixture::new();
    let original = fs::read(&fixture.book).unwrap();
    let mut app = fixture.app();
    let entry = app
        .library
        .resolve(std::path::Path::new("Field Notes.epub"))
        .unwrap();
    let id = app.library.identify(&entry).unwrap();
    let book_path = entry.path.clone();
    app.organize_book(entry, Screen::Library).unwrap();
    app.activate(Action::EditBookMetadata).unwrap();

    for (field, value) in [
        (Field::Title, "Field Notes: Revised"),
        (Field::Authors, "Ada Reader"),
        (Field::Series, "Coastal Guides"),
        (Field::SeriesIndex, "3.5"),
        (Field::Language, "en"),
        (Field::Keywords, "tides, navigation"),
        (Field::Description, "A practical guide.\nUpdated edition."),
    ] {
        app.open_book_metadata_field(field).unwrap();
        let editor = app
            .book_metadata_draft
            .as_mut()
            .unwrap()
            .editor
            .as_mut()
            .unwrap();
        editor.editor.text = value.chars().collect();
        editor.editor.caret = editor.editor.text.len();
        let save_field = app.navigation_layout().horizontal(SAVE_FIELD);
        assert_eq!(
            app.book_metadata_input(tap(save_field)),
            Some(Change::Partial)
        );
        assert_eq!(app.screen, Screen::BookMetadataEdit);
    }

    app.activate(Action::SaveBookMetadata).unwrap();
    assert_eq!(app.screen, Screen::BookDetails);
    settle_metadata(&mut app);
    let saved = app
        .library
        .state(id)
        .unwrap()
        .imported_document_properties
        .clone();
    assert_eq!(saved.title.as_deref(), Some("Field Notes: Revised"));
    assert_eq!(saved.authors.as_deref(), Some("Ada Reader"));
    assert_eq!(saved.series.as_deref(), Some("Coastal Guides"));
    assert_eq!(saved.series_index.as_deref(), Some("3.5"));
    assert_eq!(saved.language.as_deref(), Some("en"));
    assert_eq!(saved.keywords.as_deref(), Some("tides, navigation"));
    assert_eq!(
        saved.description.as_deref(),
        Some("A practical guide.\nUpdated edition.")
    );
    assert!(app.bookmark_browser.book_description(id).is_some());
    assert_eq!(
        app.library
            .entries()
            .iter()
            .find(|book| book.path == book_path)
            .unwrap()
            .title,
        "Field Notes: Revised"
    );
    assert_eq!(fs::read(&fixture.book).unwrap(), original);

    app.save().unwrap();
    let reopened = Reader::open(
        &fixture.root,
        &fixture.state,
        vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")],
    )
    .unwrap();
    assert_eq!(
        reopened
            .library
            .state(id)
            .unwrap()
            .imported_document_properties,
        saved
    );
}

#[test]
fn canceling_a_metadata_field_discards_only_its_open_editor() {
    let fixture = Fixture::new();
    let mut app = fixture.app();
    let entry = app
        .library
        .resolve(std::path::Path::new("Field Notes.epub"))
        .unwrap();
    let id = app.library.identify(&entry).unwrap();
    app.organize_book(entry, Screen::Library).unwrap();
    app.activate(Action::EditBookMetadata).unwrap();
    app.book_metadata_draft
        .as_mut()
        .unwrap()
        .properties
        .series = Some("Existing series".to_owned());

    app.open_book_metadata_field(Field::Series).unwrap();
    let editor = app
        .book_metadata_draft
        .as_mut()
        .unwrap()
        .editor
        .as_mut()
        .unwrap();
    editor.editor.text = "Unsaved change".chars().collect();
    editor.editor.caret = editor.editor.text.len();
    let cancel = app.navigation_layout().horizontal(CANCEL);
    assert_eq!(app.book_metadata_input(tap(cancel)), Some(Change::Partial));
    assert_eq!(app.screen, Screen::BookMetadataEdit);
    let draft = app.book_metadata_draft.as_ref().unwrap();
    assert_eq!(draft.properties.series.as_deref(), Some("Existing series"));
    assert!(draft.editor.is_none());
    assert!(app.library.state(id).is_none());
}
