use std::fs;
use std::time::Instant;

use primitive_app::{App, frame};

use super::*;
use crate::app::WIDTH;
use crate::app::contents_position::ContentsNumbers;
use crate::app::tests::{Fixture, capture_test_screen, tap_contents_item, write_outline_fixture};
use crate::reading_controls::{ListDensity, ReadingControls};

fn reader(fixture: &Fixture) -> Reader {
    Reader::open(
        &fixture.root,
        &fixture.state,
        vec![
            crate::test_fixture("fonts/NotoSans-Regular.ttf"),
            crate::test_fixture("fonts/NotoSans-Bold.ttf"),
        ],
    )
    .unwrap()
}

fn numbers<'a>(app: &'a Reader, title: &str) -> &'a ContentsNumbers {
    let view = app.contents_view.as_ref().unwrap();
    let index = view
        .entries
        .iter()
        .position(|entry| entry.title == title)
        .unwrap();
    view.positions.as_ref().unwrap().numbers(index).unwrap()
}

#[test]
fn unavailable_contents_chapter_lengths_use_koreaders_dash_placeholder() {
    assert_eq!(super::row_metadata::chapter_length_text(Some(12)), "(12)");
    assert_eq!(super::row_metadata::chapter_length_text(None), "(–)");
}

#[test]
fn vertical_epub_contents_can_request_nonblocking_chapter_lengths() {
    let fixture = Fixture::new();
    fs::copy(crate::test_fixture("vertical-chapters.epub"), &fixture.book).unwrap();
    let mut app = reader(&fixture);
    app.open_path(&fixture.book).unwrap();
    let reading = &mut app.active.as_mut().unwrap().reading;
    let mut settings = reading.config.settings;
    settings.status_header_height = 0;
    reading.reflow(settings).unwrap();
    assert!(reading.probe.screen_page_sources.is_none());
    app.controls.contents_chapter_lengths = true;
    app.show(Screen::Contents);

    assert!(app.contents_chapter_lengths_demand());
    assert!(app.needs_screen_page_count());
    assert!(
        app.active
            .as_ref()
            .unwrap()
            .reading
            .probe
            .screen_page_sources
            .is_some()
    );
    let origin = app.current_position();
    let timeout = Instant::now() + std::time::Duration::from_secs(30);
    while app
        .active
        .as_ref()
        .unwrap()
        .reading
        .whole_book_screen_pages()
        .is_none()
    {
        assert!(
            Instant::now() < timeout,
            "vertical EPUB page count did not finish"
        );
        app.tick(Instant::now());
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(app.current_position(), origin);
}

#[test]
fn scroll_epub_contents_can_request_nonblocking_chapter_lengths() {
    let fixture = Fixture::new();
    fs::copy(crate::test_fixture("field-notes-epub3.epub"), &fixture.book).unwrap();
    let mut app = reader(&fixture);
    app.open_path(&fixture.book).unwrap();
    let reading = &mut app.active.as_mut().unwrap().reading;
    let mut settings = reading.config.settings;
    settings.status_header_height = 0;
    reading.reflow(settings).unwrap();
    reading.set_scroll(true).unwrap();
    assert!(reading.config.scroll);
    app.controls.contents_chapter_lengths = true;
    app.show(Screen::Contents);

    assert!(app.contents_chapter_lengths_demand());
    assert!(app.needs_screen_page_count());
    assert!(
        app.active
            .as_ref()
            .unwrap()
            .reading
            .probe
            .screen_page_sources
            .is_some()
    );
    let origin = app.current_position();
    let timeout = Instant::now() + std::time::Duration::from_secs(30);
    while app
        .active
        .as_ref()
        .unwrap()
        .reading
        .whole_book_screen_pages()
        .is_none()
    {
        assert!(
            Instant::now() < timeout,
            "scroll EPUB page count did not finish"
        );
        app.tick(Instant::now());
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(app.current_position(), origin);
}

#[test]
fn facing_epub_contents_can_request_nonblocking_leaf_lengths() {
    let fixture = Fixture::new();
    fs::copy(crate::test_fixture("field-notes-epub3.epub"), &fixture.book).unwrap();
    let mut app = reader(&fixture);
    app.open_path(&fixture.book).unwrap();
    let reading = &mut app.active.as_mut().unwrap().reading;
    let mut settings = reading.config.settings;
    settings.status_header_height = 0;
    reading.reflow(settings).unwrap();
    reading.set_facing_pages(true).unwrap();
    assert!(reading.uses_facing_pages());
    app.controls.contents_chapter_lengths = true;
    app.show(Screen::Contents);

    assert!(app.contents_chapter_lengths_demand());
    assert!(app.needs_screen_page_count());
    assert!(
        app.active
            .as_ref()
            .unwrap()
            .reading
            .probe
            .screen_page_sources
            .is_some()
    );
    let origin = app.current_position();
    let timeout = Instant::now() + std::time::Duration::from_secs(30);
    while app
        .active
        .as_ref()
        .unwrap()
        .reading
        .whole_book_screen_pages()
        .is_none()
    {
        assert!(
            Instant::now() < timeout,
            "facing EPUB leaf count did not finish"
        );
        app.tick(Instant::now());
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(app.current_position(), origin);
}

fn tap(app: &mut Reader, rect: Rect) -> Change {
    app.input(Input::Tap(
        (rect.x + rect.w / 2) as f32,
        (rect.y + rect.h / 2) as f32,
    ))
}

#[test]
fn fixed_contents_shows_print_labels_and_depth_lengths_without_changing_jumps() {
    let fixture = Fixture::new();
    let path = fixture.root.join("Nested chart.pdf");
    fs::write(
        &path,
        crate::fixed::tests::pdf_objects(&[
            "<< /Type /Catalog /Pages 2 0 R /Outlines 6 0 R /PageLabels << /Nums [0 << /S /r >> 2 << /S /D /St 10 >>] >> >>",
            "<< /Type /Pages /Kids [3 0 R 4 0 R 5 0 R] /Count 3 >>",
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 180 200] >>",
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 180 200] >>",
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 180 200] >>",
            "<< /Type /Outlines /First 7 0 R /Last 9 0 R /Count 3 >>",
            "<< /Title (Part A) /Dest [3 0 R /Fit] /Parent 6 0 R /First 8 0 R /Last 8 0 R /Count 1 /Next 9 0 R >>",
            "<< /Title (Chart detail) /Dest [4 0 R /Fit] /Parent 7 0 R >>",
            "<< /Title (Appendix) /Dest [5 0 R /Fit] /Parent 6 0 R /Prev 7 0 R >>",
        ]),
    )
    .unwrap();
    let mut app = reader(&fixture);
    app.open_path(&path).unwrap();
    let origin = app.current_position();
    app.show(Screen::FixedContents);
    let [lengths, dots] = app.contents_metadata_settings_items();
    assert_eq!(lengths.detail.as_deref(), Some("Off"));
    assert_eq!(dots.detail.as_deref(), Some("On"));

    // The parent's complete length also includes its collapsed child.
    for (title, label, length) in [
        ("Part A", "i", 2),
        ("Chart detail", "ii", 1),
        ("Appendix", "10", 1),
    ] {
        assert_eq!(
            numbers(&app, title),
            &ContentsNumbers {
                page_label: Some(label.into()),
                chapter_length: Some(length)
            }
        );
    }
    app.activate(lengths.action).unwrap();
    let (part_a, _) = app.contents_branch_button(0).unwrap();
    assert_eq!(tap(&mut app, part_a), Change::Partial);
    let fonts: Vec<_> = app
        .fonts
        .iter()
        .map(|path| path.display().to_string())
        .collect();
    let with_dots = frame(
        &app,
        &mut Canvas::new(WIDTH, HEIGHT, &fonts).unwrap(),
        false,
    );
    capture_test_screen(
        &app,
        &app.fonts,
        "READER_CONTENTS_NUMBERED_PDF_SCREEN",
        false,
    );

    let [_, dots] = app.contents_metadata_settings_items();
    app.activate(dots.action).unwrap();
    let without_dots = frame(
        &app,
        &mut Canvas::new(WIDTH, HEIGHT, &fonts).unwrap(),
        false,
    );
    assert_ne!(with_dots, without_dots);
    assert_eq!(app.current_position(), origin);
    assert!(app.back.is_empty());

    let detail = app
        .items()
        .into_iter()
        .find(|row| row.title == "Chart detail")
        .unwrap();
    assert!(matches!(detail.action, Action::FixedOutline(1)));
    app.activate(detail.action).unwrap();
    assert_eq!(app.fixed.as_ref().unwrap().reading.page(), 1);
    app.activate(Action::ReturnToLocation).unwrap();
    assert_eq!(app.current_position(), origin);

    let reopened = reader(&fixture);
    let [lengths, dots] = reopened.contents_metadata_settings_items();
    assert_eq!(lengths.detail.as_deref(), Some("On"));
    assert_eq!(dots.detail.as_deref(), Some("Off"));
}

#[test]
fn reflow_contents_uses_existing_layout_and_exact_publisher_targets() {
    let fixture = Fixture::new();
    let nav = br##"<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><body>
        <nav epub:type="toc"><ol>
          <li><a href="first.xhtml#passage1">Part A</a><ol>
            <li><a href="first.xhtml#passage10">Study notes</a></li>
          </ol></li>
          <li><a href="second.xhtml">Part B</a><ol>
            <li><a href="second.xhtml#unlaid">Unlaid notes</a></li>
          </ol></li>
        </ol></nav>
        <nav epub:type="page-list"><ol>
          <li><a href="first.xhtml#passage1">iv</a></li>
          <li><a href="first.xhtml#passage7">7a</a></li>
          <li><a href="second.xhtml">11</a></li>
        </ol></nav></body></html>"##;
    write_outline_fixture(&fixture.book, Some(nav), None);
    let mut app = reader(&fixture);
    app.open_path(&fixture.book).unwrap();
    let origin = app.current_position();
    let reading = &app.active.as_ref().unwrap().reading;
    let probe = &reading.probe;
    let start = probe
        .page_for(&probe.fragment("passage1").unwrap())
        .unwrap();
    let note = probe
        .page_for(&probe.fragment("passage10").unwrap())
        .unwrap();
    let local_end = probe.page_count();
    app.show(Screen::Contents);
    assert_eq!(
        numbers(&app, "Part A"),
        &ContentsNumbers {
            page_label: Some(format!("1:{}", start + 1)),
            chapter_length: Some(local_end - start),
        }
    );
    assert_eq!(
        numbers(&app, "Study notes"),
        &ContentsNumbers {
            page_label: Some(format!("1:{}", note + 1)),
            chapter_length: Some(local_end - note),
        }
    );
    assert_eq!(numbers(&app, "Part B").page_label.as_deref(), Some("2:1"));
    assert_eq!(numbers(&app, "Part B").chapter_length, None);
    assert_eq!(numbers(&app, "Unlaid notes"), &ContentsNumbers::default());

    app.toggle_publisher_labels(false).unwrap();
    let [lengths, _] = app.contents_metadata_settings_items();
    app.activate(lengths.action).unwrap();
    app.show(Screen::Contents);
    for (title, label, length) in [
        ("Part A", "iv", 2),
        ("Study notes", "7a", 1),
        ("Part B", "11", 1),
    ] {
        assert_eq!(
            numbers(&app, title),
            &ContentsNumbers {
                page_label: Some(label.into()),
                chapter_length: Some(length)
            }
        );
    }
    capture_test_screen(
        &app,
        &app.fonts,
        "READER_CONTENTS_NUMBERED_EPUB_SCREEN",
        false,
    );
    capture_test_screen(
        &app,
        &app.fonts,
        "READER_CONTENTS_NUMBERED_DARK_SCREEN",
        true,
    );
    assert_eq!(app.current_position(), origin);
    assert!(app.back.is_empty());

    let row = app
        .items()
        .into_iter()
        .find(|item| item.title == "Part B")
        .unwrap();
    let Action::ContentsJump(target) = &row.action else {
        panic!("lost reflow destination");
    };
    assert!(target.path.ends_with("second.xhtml"));
    assert_eq!(target.fragment, None);
    app.activate(row.action).unwrap();
    assert_eq!(app.current_position().unwrap().chapter, 1);
    app.activate(Action::ReturnToLocation).unwrap();
    assert_eq!(app.current_position(), origin);
}

#[test]
fn custom_reflow_contents_use_the_whole_book_index_for_saved_anchors() {
    let fixture = Fixture::new();
    write_outline_fixture(&fixture.book, None, None);
    let mut app = reader(&fixture);
    app.open_path(&fixture.book).unwrap();

    let headings: Vec<_> = ["passage1", "passage8", "passage14"]
        .into_iter()
        .map(|id| {
            let reading = &app.active.as_ref().unwrap().reading;
            let anchor = reading.probe.fragment(id).unwrap();
            let page = reading.probe.page_for(&anchor).unwrap();
            (id, anchor, page)
        })
        .collect();
    let paragraph = {
        let reading = &app.active.as_ref().unwrap().reading;
        (headings[1].2 + 1..headings[2].2)
            .find_map(|page| {
                let anchor = reading.probe.page_anchor(page)?;
                let location = reading.probe.page_for(&anchor)?;
                (location > headings[1].2 && location < headings[2].2).then_some((anchor, location))
            })
            .expect("a rendered paragraph page between the custom headings")
    };
    let book = app.open_book_id().unwrap();
    let custom = &mut app.library.state_mut(book).unwrap().custom_contents;
    custom.enabled = true;
    for (id, anchor, page) in &headings {
        custom
            .save(
                crate::library::ReadingPosition {
                    chapter: 0,
                    page: *page,
                    anchor: Some(anchor.clone()),
                },
                id,
            )
            .unwrap();
    }
    custom
        .save(
            crate::library::ReadingPosition {
                chapter: 0,
                page: paragraph.1,
                anchor: Some(paragraph.0.clone()),
            },
            "Paragraph note",
        )
        .unwrap();
    app.controls.contents_chapter_lengths = true;
    let origin = app.current_position();
    app.show(Screen::Contents);
    assert!(app.needs_screen_page_count());

    let timeout = Instant::now() + std::time::Duration::from_secs(30);
    let total = loop {
        if let Some((_, total)) = app
            .active
            .as_ref()
            .unwrap()
            .reading
            .whole_book_screen_pages()
        {
            break total;
        }
        assert!(
            Instant::now() < timeout,
            "whole-book page index did not finish"
        );
        app.tick(Instant::now());
        std::thread::sleep(std::time::Duration::from_millis(10));
    };

    assert_eq!(
        numbers(&app, "passage1").chapter_length,
        Some(headings[1].2 - headings[0].2)
    );
    assert_eq!(
        numbers(&app, "passage8").chapter_length,
        Some(paragraph.1 - headings[1].2)
    );
    assert_eq!(
        numbers(&app, "Paragraph note").chapter_length,
        Some(headings[2].2 - paragraph.1)
    );
    assert_eq!(
        numbers(&app, "passage14").chapter_length,
        Some(total - headings[2].2)
    );
    assert_eq!(app.current_position(), origin);
}

#[test]
fn dense_contents_keeps_stable_labels_lengths_and_actions_visible() {
    let fixture = Fixture::new();
    fs::copy(crate::test_fixture("many-chapters.epub"), &fixture.book).unwrap();
    let mut app = reader(&fixture);
    app.open_path(&fixture.book).unwrap();
    let origin = app.current_position();
    let chapter_count = app.active.as_ref().unwrap().reading.probe.chapter_count();
    app.activate(Action::SetCharacterPages(Some(500))).unwrap();
    for _ in 0..chapter_count {
        app.step_character_pages(Instant::now()).unwrap();
    }
    assert!(app.numbering_scan.is_none());
    let expected: Vec<_> = app
        .active
        .as_ref()
        .unwrap()
        .numbering
        .as_ref()
        .unwrap()
        .chapters
        .iter()
        .map(|chapter| ((chapter.first + 1).to_string(), chapter.points.len()))
        .collect();

    app.activate(Action::SetReadingControls(ReadingControls {
        contents_density: ListDensity {
            rows_per_page: Some(24),
            ..Default::default()
        },
        ..app.controls
    }))
    .unwrap();
    app.show(Screen::ContentsSettings);
    let items = app.items();
    assert_eq!(items.len(), 5);
    assert!(
        items
            .iter()
            .any(|item| matches!(item.action, Action::ToggleAlternativeContents))
    );
    tap_contents_item(&mut app, "Show chapter length");
    assert!(app.controls.contents_chapter_lengths);
    assert!(app.controls.contents_dot_leaders.unwrap_or(true));
    app.show(Screen::Contents);
    let (_, lines) = app.contents_window(0, 24);
    assert_eq!(lines.len(), 24);
    let headings: Vec<_> = lines.iter().filter(|line| line.heading.is_some()).collect();
    assert_eq!(headings.len(), 24);
    for (line, (label, length)) in headings.iter().zip(&expected) {
        let data = numbers(&app, &line.item.title);
        assert_eq!(data.page_label.as_ref(), Some(label));
        assert_eq!(data.chapter_length, Some(*length));
    }
    assert_eq!(app.current_position(), origin);
    capture_test_screen(
        &app,
        &app.fonts,
        "READER_CONTENTS_NUMBERED_DENSE_SCREEN",
        false,
    );
    let last_title = &headings.last().unwrap().item.title;
    tap_contents_item(&mut app, last_title);
    assert_eq!(app.screen, Screen::Book);
    assert_eq!(app.current_position().unwrap().chapter, 23);
    app.activate(Action::ReturnToLocation).unwrap();
    assert_eq!(app.current_position(), origin);
}

#[test]
fn reflow_contents_lists_whole_book_page_numbers_once_the_book_is_counted() {
    // KOReader's contents list shows whole-book page numbers (seen beside the
    // pinned runtime 2026-12-19). Reader shows chapter:page until its
    // background count is ready, then the whole-book page.
    let fixture = Fixture::new();
    let nav = br##"<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><body>
        <nav epub:type="toc"><ol>
          <li><a href="first.xhtml#passage1">Part A</a></li>
          <li><a href="second.xhtml">Part B</a></li>
        </ol></nav></body></html>"##;
    write_outline_fixture(&fixture.book, Some(nav), None);
    let mut app = reader(&fixture);
    app.open_path(&fixture.book).unwrap();
    let first_chapter_pages = app.active.as_ref().unwrap().reading.probe.page_count();
    app.controls.contents_chapter_lengths = true;
    app.show(Screen::Contents);
    let timeout = Instant::now() + std::time::Duration::from_secs(30);
    while app
        .active
        .as_ref()
        .unwrap()
        .reading
        .whole_book_screen_pages()
        .is_none()
    {
        assert!(Instant::now() < timeout, "page count did not finish");
        app.tick(Instant::now());
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    app.show(Screen::Contents);
    let expected = (first_chapter_pages + 1).to_string();
    assert_eq!(
        numbers(&app, "Part B").page_label.as_deref(),
        Some(expected.as_str())
    );
}

#[test]
fn reflow_bookmarks_list_whole_book_page_numbers_once_the_book_is_counted() {
    // KOReader's bookmark list shows whole-book page numbers (seen beside the
    // pinned runtime 2026-12-19). Reader numbers from the chapter start until
    // its background count is ready, then by whole-book page.
    let fixture = Fixture::new();
    write_outline_fixture(&fixture.book, None, None);
    let mut app = reader(&fixture);
    app.open_path(&fixture.book).unwrap();
    let (entry, id, title, first_chapter_pages) = {
        let active = app.active.as_ref().unwrap();
        (
            active.entry.clone(),
            active.id,
            active.entry.title.clone(),
            active.reading.probe.page_count(),
        )
    };
    app.library.remember(&entry, id, &title).bookmarks = vec![crate::library::Bookmark {
        note: None,
        updated_at: None,
        chapter_title: Some("Part B".into()),
        created_at: Some(10),
        label: "Second part".into(),
        position: crate::library::ReadingPosition {
            chapter: 1,
            page: 0,
            anchor: None,
        },
    }];
    let detail = |app: &Reader| {
        app.items()
            .into_iter()
            .find(|item| matches!(item.action, Action::Bookmark(0)))
            .and_then(|item| item.detail)
            .unwrap()
    };
    app.show(Screen::Bookmarks);
    assert!(detail(&app).ends_with("Page 1"), "{}", detail(&app));
    // Reading with a whole-book footer counts the book in the background.
    app.controls.footer_scope = crate::reading_controls::ProgressScope::Book;
    app.show(Screen::Book);
    let timeout = Instant::now() + std::time::Duration::from_secs(30);
    while app
        .active
        .as_ref()
        .unwrap()
        .reading
        .whole_book_screen_pages()
        .is_none()
    {
        assert!(Instant::now() < timeout, "page count did not finish");
        app.tick(Instant::now());
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    app.show(Screen::Bookmarks);
    let expected = format!("Page {}", first_chapter_pages + 1);
    assert!(detail(&app).ends_with(&expected), "{}", detail(&app));
}

#[test]
fn a_reflow_books_whole_book_page_total_is_saved_for_the_library() {
    // KOReader keeps the page count in the sidecar for its file browser;
    // Reader saves the whole-book total once its background count is ready.
    let fixture = Fixture::new();
    write_outline_fixture(&fixture.book, None, None);
    let mut app = reader(&fixture);
    app.open_path(&fixture.book).unwrap();
    app.controls.footer_scope = crate::reading_controls::ProgressScope::Book;
    app.show(Screen::Book);
    let timeout = Instant::now() + std::time::Duration::from_secs(30);
    let total = loop {
        if let Some((_, total)) = app
            .active
            .as_ref()
            .unwrap()
            .reading
            .whole_book_screen_pages()
        {
            break total;
        }
        assert!(Instant::now() < timeout, "page count did not finish");
        app.tick(Instant::now());
        std::thread::sleep(std::time::Duration::from_millis(10));
    };
    app.record_position();
    let id = app.active.as_ref().unwrap().id;
    assert_eq!(
        app.library.state(id).unwrap().reflow_page_count,
        u32::try_from(total).ok()
    );
}
