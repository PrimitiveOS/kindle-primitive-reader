use super::*;
use crate::app::tests::Fixture;
use std::fs::OpenOptions;
use std::io::{Cursor, Read, Write};
use std::path::PathBuf;
use std::time::Duration;
use zip::{ZipArchive, ZipWriter};

fn epub_with_missing_first_chapter(fixture: &Fixture) -> PathBuf {
    let source = crate::test_fixture("field-notes-epub2.epub");
    let book = crate::epub::Book::open(&source).unwrap();
    let first_chapter = book.chapters[0].href.clone();
    let mut bytes = std::fs::read(source).unwrap();
    let mut archive = ZipArchive::new(Cursor::new(&bytes)).unwrap();
    let missing = archive.by_name(&first_chapter).unwrap();
    let remove = missing.header_start() as usize
        ..(missing.data_start() + missing.compressed_size()) as usize;
    drop(missing);
    drop(archive);
    bytes.drain(remove);

    let damaged = fixture.root.join("Missing chapter.epub");
    std::fs::write(&damaged, bytes).unwrap();
    damaged
}

fn epub_with_css_hidden_passage(fixture: &Fixture) -> PathBuf {
    let source = crate::test_fixture("field-notes-epub2.epub");
    let book = crate::epub::Book::open(&source).unwrap();
    let chapter_path = book.chapters[0].href.clone();
    let input = std::fs::File::open(source).unwrap();
    let mut archive = ZipArchive::new(input).unwrap();
    let path = fixture.root.join("Hidden EPUB position.epub");
    let output = std::fs::File::create(&path).unwrap();
    let mut writer = ZipWriter::new(output);
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).unwrap();
        let name = entry.name().to_owned();
        let options =
            zip::write::SimpleFileOptions::default().compression_method(entry.compression());
        if name == chapter_path {
            let mut xhtml = String::new();
            entry.read_to_string(&mut xhtml).unwrap();
            drop(entry);
            let body_end = xhtml.rfind("</body>").unwrap();
            xhtml.insert_str(
                body_end,
                "<p><span style='display:none'>CSS-hidden resume marker</span></p>",
            );
            writer.start_file(name, options).unwrap();
            writer.write_all(xhtml.as_bytes()).unwrap();
        } else {
            writer.raw_copy_file(entry).unwrap();
        }
    }
    writer.finish().unwrap();
    path
}

fn unavailable_saved_position() -> (
    Fixture,
    Reader,
    u64,
    ReadingPosition,
    Vec<Bookmark>,
    Vec<Highlight>,
) {
    let fixture = Fixture::new();
    let mut app = fixture.app();
    app.open_path(&fixture.book).unwrap();
    let id = app.open_book_id().unwrap();
    app.active
        .as_mut()
        .unwrap()
        .reading
        .jump(1, Some("door"))
        .unwrap();
    let highlight = {
        let reading = &app.active.as_ref().unwrap().reading;
        let first = reading.probe.fragment("door").unwrap();
        let block = reading
            .probe
            .source
            .blocks
            .iter()
            .find(|block| block.key == first.block)
            .unwrap();
        let last = reading.probe.anchor(block.key, block.text.len());
        reading.probe.select_range(&first, &last).unwrap()
    };
    app.selection = Some(highlight);
    app.save_highlight(Some("Keep this recovery note".into()))
        .unwrap();
    app.add_bookmark().unwrap();
    let bookmarks = app.library.state(id).unwrap().bookmarks.clone();
    let highlights = app.library.state(id).unwrap().highlights.clone();
    app.save().unwrap();

    let mut invalid = app.library.state(id).unwrap().position.clone().unwrap();
    let anchor = invalid
        .anchor
        .as_mut()
        .expect("EPUB position has a source anchor");
    anchor.revision = anchor.revision.wrapping_add(1);
    app.library.state_mut(id).unwrap().position = Some(invalid.clone());
    app.mark_dirty();
    app.save().unwrap();
    drop(app);

    let mut app = fixture.app();
    app.open_path(&fixture.book).unwrap();
    assert!(app.resume_recovery.is_some());
    assert!(app.active.is_none());
    (fixture, app, id, invalid, bookmarks, highlights)
}

fn confirm_recovery(app: &mut Reader) -> Change {
    let button = Reader::resume_recovery_sheet().button(primitive_ui::SheetAction::Confirm);
    app.input(Input::Tap(
        (button.x + button.w / 2) as f32,
        (button.y + button.h / 2) as f32,
    ))
}

fn cancel_recovery(app: &mut Reader) -> Change {
    let button = Reader::resume_recovery_sheet().button(primitive_ui::SheetAction::Cancel);
    app.input(Input::Tap(
        (button.x + button.w / 2) as f32,
        (button.y + button.h / 2) as f32,
    ))
}

fn capture_recovery_prompt(fixture: &Fixture) {
    let documents = fixture.root.join("screenshot-documents");
    std::fs::create_dir(&documents).unwrap();
    let book = documents.join("Field Notes.epub");
    std::fs::copy(&fixture.book, &book).unwrap();
    let state = fixture.root.join("screenshot-library.json");
    std::fs::copy(&fixture.state, &state).unwrap();
    let fonts = [
        crate::test_fixture("fonts/NotoSans-Regular.ttf"),
        crate::test_fixture("fonts/NotoSans-Bold.ttf"),
    ];
    let mut app = Reader::open(&documents, &state, fonts.to_vec()).unwrap();
    app.open_path(&book).unwrap();
    assert!(app.resume_recovery.is_some());
    crate::app::tests::capture_test_screen(
        &app,
        &fonts,
        "READER_RESUME_RECOVERY_SCREENSHOT",
        false,
    );
}

#[test]
fn recovery_cancel_keeps_saved_data_and_confirmation_replaces_only_the_position() {
    let (fixture, mut app, id, invalid, bookmarks, highlights) = unavailable_saved_position();
    let saved_file = std::fs::read(&fixture.state).unwrap();
    capture_recovery_prompt(&fixture);

    assert_eq!(cancel_recovery(&mut app), Change::Partial);
    assert!(app.resume_recovery.is_none());
    assert!(app.active.is_none());
    assert_eq!(
        app.library.state(id).unwrap().position.as_ref(),
        Some(&invalid)
    );
    assert_eq!(app.library.state(id).unwrap().bookmarks, bookmarks);
    assert_eq!(app.library.state(id).unwrap().highlights, highlights);
    assert_eq!(std::fs::read(&fixture.state).unwrap(), saved_file);

    app.open_path(&fixture.book).unwrap();
    assert!(app.resume_recovery.is_some());
    assert_eq!(app.input(Input::PageBack), Change::Partial);
    assert!(app.resume_recovery.is_none());
    assert_eq!(
        app.library.state(id).unwrap().position.as_ref(),
        Some(&invalid)
    );
    assert_eq!(app.library.state(id).unwrap().bookmarks, bookmarks);
    assert_eq!(app.library.state(id).unwrap().highlights, highlights);
    assert_eq!(std::fs::read(&fixture.state).unwrap(), saved_file);

    app.open_path(&fixture.book).unwrap();
    assert!(app.resume_recovery.is_some());
    assert_eq!(confirm_recovery(&mut app), Change::Partial);
    assert!(app.resume_recovery.is_none());
    let reading = &app.active.as_ref().expect("confirmed book opens").reading;
    let recovered = position(reading);
    assert!(recovered.anchor.is_some());
    assert_ne!(recovered, invalid);
    assert_eq!(
        app.library.state(id).unwrap().position.as_ref(),
        Some(&recovered)
    );
    assert_eq!(app.library.state(id).unwrap().bookmarks, bookmarks);
    assert_eq!(app.library.state(id).unwrap().highlights, highlights);
    assert_eq!(app.screen, Screen::Book);
}

#[test]
fn recovery_confirmation_rejects_a_changed_saved_position_without_overwriting_it() {
    let (fixture, mut app, id, invalid, bookmarks, highlights) = unavailable_saved_position();
    let replacement = ReadingPosition {
        chapter: invalid.chapter,
        page: invalid.page.saturating_add(1),
        anchor: None,
    };
    app.library.state_mut(id).unwrap().position = Some(replacement.clone());
    app.mark_dirty();
    app.save().unwrap();
    let before_confirmation = std::fs::read(&fixture.state).unwrap();

    assert_eq!(confirm_recovery(&mut app), Change::Partial);
    assert!(app.resume_recovery.is_none());
    assert!(app.active.is_none());
    let state = app.library.state(id).unwrap();
    assert_eq!(state.position.as_ref(), Some(&replacement));
    assert_eq!(state.bookmarks, bookmarks);
    assert_eq!(state.highlights, highlights);
    assert_eq!(std::fs::read(&fixture.state).unwrap(), before_confirmation);
    assert!(app
        .notice
        .as_deref()
        .is_some_and(|notice| notice.contains("changed")));
}

#[test]
fn recovery_confirmation_rejects_a_changed_epub_file_stamp() {
    let (fixture, mut app, id, invalid, bookmarks, highlights) = unavailable_saved_position();
    let previous_stamp = app.resume_recovery.as_ref().unwrap().stamp.clone();
    let modified = std::fs::metadata(&fixture.book)
        .unwrap()
        .modified()
        .unwrap();
    OpenOptions::new()
        .write(true)
        .open(&fixture.book)
        .unwrap()
        .set_times(std::fs::FileTimes::new().set_modified(modified + Duration::from_secs(5)))
        .unwrap();
    assert_ne!(
        FileStamp::read(&fixture.book).as_ref(),
        Some(&previous_stamp)
    );

    assert_eq!(confirm_recovery(&mut app), Change::Partial);
    assert!(app.resume_recovery.is_none());
    assert!(app.active.is_none());
    let state = app.library.state(id).unwrap();
    assert_eq!(state.position.as_ref(), Some(&invalid));
    assert_eq!(state.bookmarks, bookmarks);
    assert_eq!(state.highlights, highlights);
    assert!(app
        .notice
        .as_deref()
        .is_some_and(|notice| notice.contains("changed")));
}

#[test]
fn recovery_prompt_from_an_open_book_keeps_it_open_until_recovery_is_confirmed() {
    let (fixture, mut app, target_id, invalid, bookmarks, highlights) =
        unavailable_saved_position();
    assert_eq!(app.input(Input::PageBack), Change::Partial);

    let outgoing = fixture.root.join("Current Book.epub");
    std::fs::copy(crate::test_fixture("long-chapter.epub"), &outgoing).unwrap();
    app.open_path(&outgoing).unwrap();
    let outgoing_id = app.open_book_id().unwrap();
    let outgoing_position = app.current_position().unwrap();
    app.save().unwrap();

    app.open_path(&fixture.book).unwrap();
    assert!(app.resume_recovery.is_some());
    assert_eq!(app.open_book_id(), Some(outgoing_id));
    assert_eq!(app.current_position(), Some(outgoing_position.clone()));

    assert_eq!(cancel_recovery(&mut app), Change::Partial);
    assert!(app.resume_recovery.is_none());
    assert_eq!(app.open_book_id(), Some(outgoing_id));
    assert_eq!(app.current_position(), Some(outgoing_position));

    app.open_path(&fixture.book).unwrap();
    assert!(app.resume_recovery.is_some());
    assert_eq!(confirm_recovery(&mut app), Change::Partial);
    assert_eq!(app.open_book_id(), Some(target_id));
    assert_ne!(
        app.library.state(target_id).unwrap().position,
        Some(invalid)
    );
    assert_eq!(app.library.state(target_id).unwrap().bookmarks, bookmarks);
    assert_eq!(app.library.state(target_id).unwrap().highlights, highlights);
}

#[test]
fn damaged_epub_shows_missing_chapter_then_resumes_the_following_chapter() {
    let fixture = Fixture::new();
    let damaged = epub_with_missing_first_chapter(&fixture);
    let fonts = vec![
        crate::test_fixture("fonts/NotoSans-Regular.ttf"),
        crate::test_fixture("fonts/NotoSans-Bold.ttf"),
    ];
    let mut app = Reader::open(&fixture.root, &fixture.state, fonts.clone()).unwrap();
    app.open_path(&damaged).unwrap();

    let active = app.active.as_ref().unwrap();
    assert_eq!(active.reading.chapter, 0);
    assert!(active
        .reading
        .probe
        .source
        .blocks
        .iter()
        .any(|block| block.text.contains("Chapter unavailable")));
    crate::app::tests::capture_test_screen(
        &app,
        &fonts,
        "READER_MISSING_EPUB_CHAPTER_SCREENSHOT",
        false,
    );

    app.add_bookmark().unwrap();
    let turn = app.input(Input::PageForward);
    if let Some(due) = app.active.as_ref().unwrap().reading.deadline() {
        assert_eq!(app.tick(due + Duration::from_secs(1)), Change::Partial);
    } else {
        assert_eq!(turn, Change::Partial);
    }
    assert_eq!(app.active.as_ref().unwrap().reading.chapter, 1);
    assert!(!app
        .active
        .as_ref()
        .unwrap()
        .reading
        .probe
        .source
        .blocks
        .is_empty());
    let id = app.open_book_id().unwrap();
    app.save().unwrap();
    drop(app);

    let mut reopened = Reader::open(&fixture.root, &fixture.state, fonts).unwrap();
    reopened.activate(Action::Continue).unwrap();
    let active = reopened.active.as_ref().unwrap();
    assert_eq!(active.id, id);
    assert_eq!(active.reading.chapter, 1);
    assert_eq!(reopened.library.state(id).unwrap().bookmarks.len(), 1);
}

#[test]
fn saved_epub_anchor_remains_authoritative_when_its_passage_is_css_hidden() {
    let fixture = Fixture::new();
    let path = epub_with_css_hidden_passage(&fixture);
    let fonts = vec![
        crate::test_fixture("fonts/NotoSans-Regular.ttf"),
        crate::test_fixture("fonts/NotoSans-Bold.ttf"),
    ];
    let mut app = Reader::open(&fixture.root, &fixture.state, fonts.clone()).unwrap();
    app.open_path(&path).unwrap();
    let active = app.active.as_ref().unwrap();
    let id = active.id;
    let block = active
        .reading
        .probe
        .source
        .blocks
        .iter()
        .find(|block| block.text.contains("CSS-hidden resume marker"))
        .unwrap();
    let anchor = active.reading.probe.anchor(
        block.key,
        block.text.find("CSS-hidden resume marker").unwrap(),
    );
    assert_eq!(
        active.reading.probe.source_presentation(&anchor),
        Some(crate::SourcePresentation::CssOmitted)
    );
    assert!(active.reading.probe.restore_anchor(&anchor).is_some());
    app.library.state_mut(id).unwrap().position = Some(ReadingPosition {
        chapter: 0,
        page: 0,
        anchor: Some(anchor.clone()),
    });
    app.library.persist().unwrap();
    drop(app);

    let mut reopened = Reader::open(&fixture.root, &fixture.state, fonts.clone()).unwrap();
    reopened.open_path(&path).unwrap();
    assert_eq!(
        reopened.current_position().unwrap().anchor,
        Some(anchor.clone())
    );
    assert_eq!(
        reopened
            .active
            .as_ref()
            .unwrap()
            .reading
            .probe
            .source_presentation(&anchor),
        Some(crate::SourcePresentation::CssOmitted)
    );
    crate::app::tests::capture_test_screen(
        &reopened,
        &fonts,
        "READER_CSS_HIDDEN_RESUME_SCREENSHOT",
        false,
    );
}
