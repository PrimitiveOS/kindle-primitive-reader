use super::*;
use crate::app::tests::Fixture;
use crate::session::ReadingViewport;
use primitive_app::App;

pub(super) fn center(rect: Rect) -> Input {
    Input::Tap((rect.x + rect.w / 2) as f32, (rect.y + rect.h / 2) as f32)
}
pub(super) fn fixture(variable: Option<&str>, pdf: bool) -> (Fixture, Reader, PathBuf, bool) {
    let fixture = Fixture::new();
    let external = variable.and_then(std::env::var_os).map(PathBuf::from);
    let path = external.clone().unwrap_or_else(|| {
        if pdf {
            let p = fixture.root.join("Estuary.pdf");
            std::fs::write(&p, crate::fixed::tests::document()).unwrap();
            p
        } else {
            fixture.book.clone()
        }
    });
    let font = crate::test_fixture("fonts/NotoSans-Regular.ttf");
    let mut reader =
        Reader::open(path.parent().unwrap(), &fixture.state, vec![font.clone()]).unwrap();
    if pdf {
        reader.open_new_fixed_books_at_page_width();
    }
    reader.open_path(&path).unwrap();
    (fixture, reader, font, external.is_some())
}

fn save_tide_highlight(app: &mut Reader) -> (TextSelection, u64) {
    let selection = {
        let probe = &app.active.as_ref().unwrap().reading.probe;
        let fragment = probe.fragment("tide-note").unwrap();
        let block = probe
            .source
            .blocks
            .iter()
            .find(|block| block.key == fragment.block)
            .unwrap();
        let start = probe.anchor(block.key, fragment.offset);
        let end = probe.anchor(block.key, start.offset + "The first step".len());
        probe.select_range(&start, &end).unwrap()
    };
    assert_eq!(selection.text, "The first step");
    app.selection = Some(selection.clone());
    app.save_highlight(Some("Keep this note".into())).unwrap();
    let id = app.open_book_id().unwrap();
    app.library.state_mut(id).unwrap().highlights[0].style =
        crate::highlight_style::HighlightStyle::Underline;
    (selection, id)
}

fn open_saved_highlight_actions(
    app: &mut Reader,
    selection: &TextSelection,
    continuous: bool,
) -> super::super::HistoryLocation {
    app.show(Screen::Book);
    if continuous {
        app.active
            .as_mut()
            .unwrap()
            .reading
            .set_continuous(true)
            .unwrap();
    }
    let chapter = app
        .active
        .as_ref()
        .unwrap()
        .reading
        .probe
        .chapter_index(&selection.start.chapter)
        .unwrap();
    app.restore_position(&ReadingPosition {
        chapter,
        page: 0,
        anchor: Some(selection.start.clone()),
    })
    .unwrap();
    let origin = app.current_history_location().unwrap();
    let rect = app
        .active
        .as_ref()
        .unwrap()
        .reading
        .highlight_rects(selection)[0];
    assert_eq!(
        app.input(Input::Tap(
            (rect.x + rect.width / 2) as f32,
            (rect.y + rect.height / 2) as f32,
        )),
        Change::Partial
    );
    assert!(matches!(
        app.saved_popup.as_ref().unwrap().view,
        View::Note(0)
    ));
    assert_eq!(app.saved_popup.as_ref().unwrap().pages.get(), 1);
    app.input(center(app.saved_layout().button(1, 2)));
    assert!(matches!(
        app.saved_popup.as_ref().unwrap().view,
        View::Actions(0)
    ));
    origin
}

fn capture(reader: &Reader, canvas: &mut Canvas, env: &str, external: bool) {
    if !external && let Some(path) = std::env::var_os(env) {
        let frame = primitive_app::frame(reader, canvas, false);
        primitive_app::write_png(std::path::Path::new(&path), WIDTH, HEIGHT, &frame).unwrap();
    }
}

#[test]
fn saved_mark_toolbar_shares_space_and_press_targets_only_between_available_actions() {
    use crate::app::selection_viewport_tests::press;
    let (_fixture, mut app, font, _) = fixture(None, false);
    let (selection, _) = save_tide_highlight(&mut app);
    open_saved_highlight_actions(&mut app, &selection, false);
    let layout = app.saved_layout();
    let mut canvas = Canvas::new(WIDTH, HEIGHT, &[font.display().to_string()]).unwrap();
    for control in [
        layout.close(),
        layout.manage_button(false),
        layout.style_action(),
        layout.boundary_button(1),
        layout.button(3, 4),
    ] {
        assert!(control.w >= 100 && control.h >= 100);
        press(&app, &mut canvas, control, false);
        press(&app, &mut canvas, control, true);
    }
    assert_eq!(
        layout.button(1, 4).w,
        0,
        "Reset text is unavailable on an unedited mark"
    );
    assert_eq!(layout.button(0, 4).right(), layout.button(2, 4).x);
    assert_eq!(layout.button(2, 4).right(), layout.button(3, 4).x);
    app.input(center(layout.button(3, 4)));
    assert!(matches!(
        app.saved_popup.as_ref().unwrap().view,
        View::RemoveMark(0)
    ));
    app.input(center(app.saved_layout().button(0, 2)));
    assert!(matches!(
        app.saved_popup.as_ref().unwrap().view,
        View::Actions(0)
    ));
    app.input(center(app.saved_layout().close()));
    assert!(app.saved_popup.is_none());
    assert_eq!(app.mark_text(0).unwrap().0, selection.text);
}

#[test]
fn tap_saved_epub_highlights_chooses_overlaps_and_reads_and_edits_the_note_in_place() {
    let (_fixture, mut app, font, external) = fixture(Some("READER_TEST_TAP_EPUB"), false);
    let chapter = if external {
        std::env::var("READER_TEST_TAP_CHAPTER")
            .unwrap_or_else(|_| "1".into())
            .parse::<usize>()
            .unwrap()
    } else {
        1
    };
    let probe = app
        .active
        .as_ref()
        .unwrap()
        .reading
        .config
        .chapter(chapter)
        .unwrap();
    let (block, words) = if external {
        probe
            .source
            .blocks
            .iter()
            .find_map(|block| {
                let words = crate::selection::word_ranges(&block.text).collect::<Vec<_>>();
                let chosen = words.windows(3).find(|words| {
                    words
                        .iter()
                        .all(|word| block.text[word.clone()].chars().any(char::is_alphanumeric))
                        && block.links.iter().all(|link| {
                            link.bytes.end <= words[0].start || words[2].end <= link.bytes.start
                        })
                })?;
                Some((block, chosen.to_vec()))
            })
            .expect("The selected chapter needs three consecutive unlinked words")
    } else {
        let anchor = probe.fragment("door").unwrap();
        let block = probe
            .source
            .blocks
            .iter()
            .find(|b| b.key == anchor.block)
            .unwrap();
        (
            block,
            crate::selection::word_ranges(&block.text).take(7).collect(),
        )
    };
    let span = |from: usize, to: usize| {
        probe
            .select_range(
                &probe.anchor(block.key, words[from].start),
                &probe.anchor(block.key, words[to].end),
            )
            .unwrap()
    };
    let middle = if external { 1 } else { 2 };
    let overlap = span(middle, middle);
    let long_note = [
            "The open door appears twice in this chapter. Both times Linh leaves the notebook beside it. On my next reading, I want to follow where she puts her hands as the light changes.",
            "The harbor is easier to hear after dusk. In the first chapter she measures one step against the tide. Here, beside the same water, she waits long enough to hear the boats coming home.",
            "For the reading group, compare the lantern beside the door with the lamps across the water. Does either light change what Linh can see, or only what she expects to find?"
        ].join("\n\n");
    app.selection = Some(span(0, if external { 1 } else { 6 }));
    app.save_highlight(Some(long_note.clone())).unwrap();
    app.selection = Some(span(middle, if external { 2 } else { 6 }));
    app.save_highlight(None).unwrap();
    app.restore_position(&ReadingPosition {
        chapter,
        page: 0,
        anchor: Some(overlap.start.clone()),
    })
    .unwrap();
    let raw = app
        .active
        .as_ref()
        .unwrap()
        .reading
        .highlight_rects(&overlap)[0];
    let hit = Input::Tap(
        (raw.x + raw.width / 2) as f32,
        (raw.y + raw.height / 2) as f32,
    );
    let origin = app.current_history_location().unwrap();
    let history = app.back.clone();
    let mut canvas = Canvas::new(WIDTH, HEIGHT, &[font.display().to_string()]).unwrap();
    let frame = primitive_app::frame(&app, &mut canvas, false);
    app.input(hit);
    let p = app.saved_popup.as_ref().unwrap();
    assert!(p.view == View::Choices && p.hits == [0, 1]);
    capture(&app, &mut canvas, "READER_TAP_OVERLAP_SCREENSHOT", external);
    let row = center(app.saved_layout().row(0));
    app.input(row);
    assert!(
        app.saved_popup
            .as_ref()
            .is_some_and(|p| p.view == View::Note(0))
    );
    let _ = primitive_app::frame(&app, &mut canvas, false);
    assert!(app.saved_popup.as_ref().unwrap().pages.get() > 1);
    capture(&app, &mut canvas, "READER_TAP_NOTE_SCREENSHOT", external);
    app.input(Input::PageForward);
    assert_eq!(app.saved_popup.as_ref().unwrap().page, 1);
    app.input(Input::PageBack);
    assert_eq!(app.saved_popup.as_ref().unwrap().page, 0);
    let edit = center(app.saved_layout().button(1, 4));
    app.input(edit);
    assert!(app.screen == Screen::EditNote && app.editor.string() == long_note.trim());
    app.input(Input::PageBack);
    assert!(app.saved_popup_over_book());
    let close = center(app.saved_layout().close());
    app.input(close);
    assert!(
        app.saved_popup.is_none()
            && app.back == history
            && app.current_history_location().as_ref() == Some(&origin)
    );
    assert!(primitive_app::frame(&app, &mut canvas, false) == frame);
    app.input(hit);
    let row = center(app.saved_layout().row(1));
    app.input(row);
    let p = app.saved_popup.as_ref().unwrap();
    assert!(p.view == View::Actions(1));
    let extend = center(app.saved_layout().manage_button(true));
    app.input(extend);
    assert!(app.range_edit.is_some());
    app.input(Input::Tap(125.0, HEIGHT as f32 - 43.0));
    assert!(
        app.saved_popup_over_book() && app.saved_popup.as_ref().unwrap().view == View::Actions(1)
    );
    assert!(app.current_history_location().as_ref() == Some(&origin));
    let remove = center(app.saved_layout().button(3, 4));
    app.input(remove);
    assert!(app.saved_popup.as_ref().unwrap().view == View::RemoveMark(1));
    let confirm = center(app.saved_layout().button(1, 2));
    app.input(confirm);
    assert!(app.saved_popup.is_none() && app.screen == Screen::Book);
    app.input(hit);
    assert!(app.saved_popup.as_ref().unwrap().view == View::Note(0));
    app.input(Input::Tap(18.0, 580.0));
    assert!(app.saved_popup.is_none());
    app.input(Input::Tap(30.0, 890.0));
    app.tick(Instant::now() + Duration::from_secs(2));
    assert!(app.saved_popup.is_none());
    assert!(app.current_history_location().as_ref() != Some(&origin));
}

#[test]
fn saved_highlight_text_can_be_edited_reset_and_filtered() {
    let (fixture, mut app, font, external) = fixture(None, false);
    let selection = {
        let probe = app
            .active
            .as_ref()
            .unwrap()
            .reading
            .config
            .chapter(1)
            .unwrap();
        let anchor = probe.fragment("door").unwrap();
        let block = probe
            .source
            .blocks
            .iter()
            .find(|block| block.key == anchor.block)
            .unwrap();
        let words = crate::selection::word_ranges(&block.text)
            .take(3)
            .collect::<Vec<_>>();
        probe
            .select_range(
                &probe.anchor(block.key, words[0].start),
                &probe.anchor(block.key, words[2].end),
            )
            .unwrap()
    };
    app.selection = Some(selection.clone());
    app.save_highlight(None).unwrap();
    let id = app.open_book_id().unwrap();
    app.show(Screen::Book);
    app.restore_position(&ReadingPosition {
        chapter: 1,
        page: 0,
        anchor: Some(selection.start.clone()),
    })
    .unwrap();
    let rect = app
        .active
        .as_ref()
        .unwrap()
        .reading
        .highlight_rects(&selection)[0];
    app.input(Input::Tap(
        (rect.x + rect.width / 2) as f32,
        (rect.y + rect.height / 2) as f32,
    ));
    assert!(app.saved_popup.as_ref().unwrap().view == View::Actions(0));

    app.input(center(app.saved_layout().button(0, 4)));
    assert!(app.editing_highlight_text);
    assert_eq!(app.editor.string(), selection.text);
    app.editor.text = "A corrected quote".chars().collect();
    app.editor.caret = app.editor.text.len();
    let mut canvas = Canvas::new(WIDTH, HEIGHT, &[font.display().to_string()]).unwrap();
    capture(
        &app,
        &mut canvas,
        "READER_HIGHLIGHT_TEXT_EDITOR_SCREENSHOT",
        external,
    );
    app.update_highlight_text("A corrected quote".into())
        .unwrap();
    assert!(!app.editing_highlight_text);
    assert_eq!(app.mark_text(0).unwrap().0, "A corrected quote");
    assert!(app.saved_popup.as_ref().unwrap().view == View::Actions(0));

    let extend = center(app.saved_layout().manage_button(true));
    app.input(extend);
    assert!(
        app.range_edit.is_none(),
        "edited quotes cannot extend source text"
    );
    assert!(app.saved_popup.as_ref().unwrap().view == View::Actions(0));
    assert!(app.activate(Action::ExtendHighlight).is_err());
    assert!(app.range_edit.is_none());

    app.input(center(app.saved_layout().button(1, 4)));
    assert_eq!(app.mark_text(0).unwrap().0, selection.text);
    assert!(
        app.library.state(id).unwrap().highlights[0]
            .edited_text
            .is_none()
    );

    app.input(center(app.saved_layout().button(0, 4)));
    app.update_highlight_text("A corrected quote".into())
        .unwrap();
    app.library
        .state_mut(id)
        .unwrap()
        .highlights
        .push(crate::library::Highlight {
            edited_text: None,
            updated_at: None,
            chapter_title: None,
            created_at: None,
            style: Default::default(),
            color: Default::default(),
            selection: selection.clone(),
            note: None,
        });
    app.show(Screen::Highlights);
    assert!(
        app.items()
            .iter()
            .any(|item| matches!(item.action, Action::ToggleEditedHighlightsFilter))
    );
    app.activate(Action::ToggleEditedHighlightsFilter).unwrap();
    let visible_highlights = app
        .items()
        .into_iter()
        .filter_map(|item| match item.action {
            Action::Highlight(index) => Some(index),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(visible_highlights, [0]);
    assert_eq!(
        app.library.state(id).unwrap().highlights[0]
            .edited_text
            .as_deref(),
        Some("A corrected quote")
    );
    capture(
        &app,
        &mut canvas,
        "READER_EDITED_HIGHLIGHT_FILTER_SCREENSHOT",
        external,
    );

    app.save_library().unwrap();
    drop(app);
    let mut reopened = Reader::open(&fixture.root, &fixture.state, vec![font]).unwrap();
    reopened.open_path(&fixture.book).unwrap();
    assert_eq!(
        reopened.library.state(id).unwrap().highlights[0]
            .edited_text
            .as_deref(),
        Some("A corrected quote")
    );
}

#[test]
fn saved_highlight_popup_boundary_tap_steps_a_word_and_persists_the_mark() {
    let (fixture, mut app, font, _) = fixture(None, false);
    let (original, id) = save_tide_highlight(&mut app);
    let origin = open_saved_highlight_actions(&mut app, &original, false);

    app.input(center(app.saved_layout().boundary_button(1))); // Start+
    assert!(matches!(
        app.saved_popup.as_ref().unwrap().view,
        View::Actions(0)
    ));
    assert!(!app.saved_popup.as_ref().unwrap().move_by_character);
    let saved = &app.library.state(id).unwrap().highlights[0];
    assert_eq!(saved.selection.text, "first step");
    assert_eq!(saved.note.as_deref(), Some("Keep this note"));
    assert_eq!(
        saved.style,
        crate::highlight_style::HighlightStyle::Underline
    );
    assert_eq!(app.current_history_location().as_ref(), Some(&origin));

    let mut canvas = Canvas::new(WIDTH, HEIGHT, &[font.display().to_string()]).unwrap();
    capture(
        &app,
        &mut canvas,
        "READER_SAVED_POPUP_BOUNDARY_WORD_SCREENSHOT",
        false,
    );
    app.save().unwrap();
    drop(app);

    let mut reopened = Reader::open(&fixture.root, &fixture.state, vec![font]).unwrap();
    reopened.open_path(&fixture.book).unwrap();
    let saved = &reopened.library.state(id).unwrap().highlights[0];
    assert_eq!(saved.selection.text, "first step");
    assert_eq!(saved.note.as_deref(), Some("Keep this note"));
    assert_eq!(
        saved.style,
        crate::highlight_style::HighlightStyle::Underline
    );
}

#[test]
fn saved_highlight_popup_hold_switches_to_character_steps_in_continuous_view() {
    let (_fixture, mut app, font, _) = fixture(None, false);
    let (original, id) = save_tide_highlight(&mut app);
    let origin = open_saved_highlight_actions(&mut app, &original, true);
    let Input::Tap(x, y) = center(app.saved_layout().boundary_button(1)) else {
        unreachable!();
    };

    assert_eq!(app.input(Input::LongTap(x, y)), Change::Partial);
    assert!(app.saved_popup.as_ref().unwrap().move_by_character);
    assert_eq!(
        app.library.state(id).unwrap().highlights[0].selection.text,
        "he first step"
    );
    assert_eq!(app.current_history_location().as_ref(), Some(&origin));
    let mut canvas = Canvas::new(WIDTH, HEIGHT, &[font.display().to_string()]).unwrap();
    capture(
        &app,
        &mut canvas,
        "READER_SAVED_POPUP_BOUNDARY_CHARACTER_SCREENSHOT",
        false,
    );

    assert_eq!(app.input(Input::Tap(x, y)), Change::Partial);
    assert!(app.saved_popup.as_ref().unwrap().move_by_character);
    let saved = &app.library.state(id).unwrap().highlights[0];
    assert_eq!(saved.selection.text, "e first step");
    assert_eq!(saved.note.as_deref(), Some("Keep this note"));
}

#[test]
fn saved_highlight_popup_steps_an_offscreen_start_and_restores_the_reading_page() {
    let fixture = Fixture::new();
    let path = fixture.root.join("Long Chapter.epub");
    std::fs::write(
        &path,
        include_bytes!("../../tests/fixtures/long-chapter.epub"),
    )
    .unwrap();
    let font = crate::test_fixture("fonts/NotoSans-Regular.ttf");
    let mut app = Reader::open(&fixture.root, &fixture.state, vec![font.clone()]).unwrap();
    app.open_path(&path).unwrap();
    let (original, target_page) = {
        let probe = &app.active.as_ref().unwrap().reading.probe;
        let start = probe.fragment("station-001").unwrap();
        let start_block = probe
            .source
            .blocks
            .iter()
            .find(|block| block.key == start.block)
            .unwrap();
        let middle = probe.fragment("station-010").unwrap();
        let end = probe.fragment("station-020").unwrap();
        let end_block = probe
            .source
            .blocks
            .iter()
            .find(|block| block.key == end.block)
            .unwrap();
        let selection = probe
            .select_range(
                &probe.anchor(start_block.key, start.offset),
                &probe.anchor(end_block.key, end_block.text.len()),
            )
            .unwrap();
        let first_page = probe.page_for(&selection.start).unwrap();
        let last_page = probe.page_for(&selection.end).unwrap();
        let target_page = probe
            .page_for(&probe.anchor(middle.block, middle.offset))
            .unwrap();
        assert!(first_page < target_page && target_page < last_page);
        (selection, target_page)
    };
    assert!(original.text.starts_with("Observation 001."));
    app.selection = Some(original.clone());
    app.save_highlight(Some("Keep this note".into())).unwrap();
    let id = app.open_book_id().unwrap();
    app.library.state_mut(id).unwrap().highlights[0].style =
        crate::highlight_style::HighlightStyle::Underline;

    app.show(Screen::Book);
    app.restore_position(&ReadingPosition {
        chapter: 0,
        page: target_page,
        anchor: None,
    })
    .unwrap();
    let origin = app.current_history_location().unwrap();
    let rect = app
        .active
        .as_ref()
        .unwrap()
        .reading
        .highlight_rects(&original)
        .into_iter()
        .next()
        .expect("the saved highlight is visible on the middle page");
    assert_eq!(
        app.input(Input::Tap(
            (rect.x + rect.width / 2) as f32,
            (rect.y + rect.height / 2) as f32,
        )),
        Change::Partial
    );
    assert!(matches!(
        app.saved_popup.as_ref().unwrap().view,
        View::Note(0)
    ));
    app.input(center(app.saved_layout().button(1, 2)));
    assert!(matches!(
        app.saved_popup.as_ref().unwrap().view,
        View::Actions(0)
    ));

    app.input(center(app.saved_layout().boundary_button(1))); // Start+
    let saved = &app.library.state(id).unwrap().highlights[0];
    assert_eq!(
        saved.selection.text,
        original.text.strip_prefix("Observation").unwrap()
    );
    assert_eq!(saved.note.as_deref(), Some("Keep this note"));
    assert_eq!(
        saved.style,
        crate::highlight_style::HighlightStyle::Underline
    );
    assert!(matches!(
        app.saved_popup.as_ref().unwrap().view,
        View::Actions(0)
    ));
    assert_eq!(
        app.active.as_ref().unwrap().reading.page,
        target_page,
        "the popup edit restores the user's original paged-text location"
    );
    assert_eq!(app.current_history_location().as_ref(), Some(&origin));

    app.save().unwrap();
    drop(app);
    let mut reopened = Reader::open(&fixture.root, &fixture.state, vec![font]).unwrap();
    reopened.open_path(&path).unwrap();
    let saved = &reopened.library.state(id).unwrap().highlights[0];
    assert_eq!(
        saved.selection.text,
        original.text.strip_prefix("Observation").unwrap()
    );
    assert_eq!(saved.note.as_deref(), Some("Keep this note"));
    assert_eq!(
        saved.style,
        crate::highlight_style::HighlightStyle::Underline
    );
}

#[test]
fn saved_highlight_popup_steps_an_offscreen_start_across_a_spine_edge() {
    let fixture = Fixture::new();
    let path = fixture.root.join("Spine Quote.epub");
    std::fs::write(
        &path,
        include_bytes!("../../tests/fixtures/quote-spine.epub"),
    )
    .unwrap();
    let font = crate::test_fixture("fonts/NotoSans-Regular.ttf");
    let mut app = Reader::open(&fixture.root, &fixture.state, vec![font.clone()]).unwrap();
    app.open_path(&path).unwrap();
    let original = {
        let reading = &app.active.as_ref().unwrap().reading;
        let first = reading.config.chapter(0).unwrap();
        let start = first.matches("Case Start").into_iter().next().unwrap();
        let second = reading.config.chapter(1).unwrap();
        let end_start = second.matches("Case Across").into_iter().next().unwrap();
        let end = second.anchor(end_start.block, end_start.offset + "Case".len());
        reading.anchored_quote(&start, &end).unwrap()
    };
    assert!(original.start.chapter < original.end.chapter);
    assert!(original.text.starts_with("Case Start"));
    app.selection = Some(original.clone());
    app.save_highlight(Some("Keep this note".into())).unwrap();
    let id = app.open_book_id().unwrap();
    app.library.state_mut(id).unwrap().highlights[0].style =
        crate::highlight_style::HighlightStyle::Underline;

    let target_page = {
        let reading = &app.active.as_ref().unwrap().reading;
        let chapter = reading
            .config
            .chapter(reading.probe.chapter_index(&original.end.chapter).unwrap())
            .unwrap();
        chapter.page_for(&original.end).unwrap()
    };
    let target_chapter = app
        .active
        .as_ref()
        .unwrap()
        .reading
        .probe
        .chapter_index(&original.end.chapter)
        .unwrap();
    app.show(Screen::Book);
    app.restore_position(&ReadingPosition {
        chapter: target_chapter,
        page: target_page,
        anchor: Some(original.end.clone()),
    })
    .unwrap();
    let origin = app.current_history_location().unwrap();
    let rect = app
        .active
        .as_ref()
        .unwrap()
        .reading
        .highlight_rects(&original)
        .into_iter()
        .next()
        .expect("the saved highlight reaches the current spine chapter");
    assert_eq!(
        app.input(Input::Tap(
            (rect.x + rect.width / 2) as f32,
            (rect.y + rect.height / 2) as f32,
        )),
        Change::Partial
    );
    assert!(matches!(
        app.saved_popup.as_ref().unwrap().view,
        View::Note(0)
    ));
    app.input(center(app.saved_layout().button(1, 2)));
    assert!(matches!(
        app.saved_popup.as_ref().unwrap().view,
        View::Actions(0)
    ));

    app.input(center(app.saved_layout().boundary_button(1))); // Start+
    let saved = &app.library.state(id).unwrap().highlights[0];
    assert_eq!(
        saved.selection.text,
        original.text.strip_prefix("Case").unwrap()
    );
    assert_eq!(saved.selection.start.chapter, original.start.chapter);
    assert_eq!(saved.selection.end.chapter, original.end.chapter);
    assert_eq!(saved.note.as_deref(), Some("Keep this note"));
    assert_eq!(
        saved.style,
        crate::highlight_style::HighlightStyle::Underline
    );
    assert!(matches!(
        app.saved_popup.as_ref().unwrap().view,
        View::Actions(0)
    ));
    assert_eq!(
        app.active.as_ref().unwrap().reading.chapter,
        target_chapter,
        "the popup edit restores the user's original spine chapter"
    );
    assert_eq!(app.current_history_location().as_ref(), Some(&origin));

    app.save().unwrap();
    drop(app);
    let mut reopened = Reader::open(&fixture.root, &fixture.state, vec![font]).unwrap();
    reopened.open_path(&path).unwrap();
    let saved = &reopened.library.state(id).unwrap().highlights[0];
    assert_eq!(
        saved.selection.text,
        original.text.strip_prefix("Case").unwrap()
    );
    assert_eq!(saved.selection.start.chapter, original.start.chapter);
    assert_eq!(saved.selection.end.chapter, original.end.chapter);
    assert_eq!(saved.note.as_deref(), Some("Keep this note"));
    assert_eq!(
        saved.style,
        crate::highlight_style::HighlightStyle::Underline
    );
}

#[test]
fn saved_highlight_popup_can_shrink_its_end_across_a_spine_edge() {
    let fixture = Fixture::new();
    let path = fixture.root.join("Spine Quote.epub");
    std::fs::write(
        &path,
        include_bytes!("../../tests/fixtures/quote-spine.epub"),
    )
    .unwrap();
    let font = crate::test_fixture("fonts/NotoSans-Regular.ttf");
    let mut app = Reader::open(&fixture.root, &fixture.state, vec![font.clone()]).unwrap();
    app.open_path(&path).unwrap();
    let original = {
        let reading = &app.active.as_ref().unwrap().reading;
        let first = reading.config.chapter(0).unwrap();
        let start = first.matches("Case Start").into_iter().next().unwrap();
        let second = reading.config.chapter(1).unwrap();
        let end_start = second.matches("Case Across").into_iter().next().unwrap();
        let end = second.anchor(end_start.block, end_start.offset + "Case".len());
        reading.anchored_quote(&start, &end).unwrap()
    };
    assert!(original.start.chapter < original.end.chapter);
    assert!(original.text.starts_with("Case Start"));
    app.selection = Some(original.clone());
    app.save_highlight(Some("Keep this note".into())).unwrap();
    let id = app.open_book_id().unwrap();
    app.library.state_mut(id).unwrap().highlights[0].style =
        crate::highlight_style::HighlightStyle::Underline;
    let origin = open_saved_highlight_actions(&mut app, &original, false);

    app.input(center(app.saved_layout().boundary_button(2))); // End-
    let first_trimmed = &app.library.state(id).unwrap().highlights[0];
    assert!(first_trimmed.selection.text.len() < original.text.len());
    assert_eq!(first_trimmed.selection.end.chapter, original.end.chapter);
    assert_eq!(first_trimmed.note.as_deref(), Some("Keep this note"));
    assert_eq!(
        first_trimmed.style,
        crate::highlight_style::HighlightStyle::Underline
    );
    assert!(matches!(
        app.saved_popup.as_ref().unwrap().view,
        View::Actions(0)
    ));
    assert_eq!(app.current_history_location().as_ref(), Some(&origin));

    app.input(center(app.saved_layout().boundary_button(2))); // End- across spine
    let saved = &app.library.state(id).unwrap().highlights[0];
    assert_eq!(saved.selection.end.chapter, original.start.chapter);
    assert!(!saved.selection.text.is_empty());
    assert_eq!(saved.note.as_deref(), Some("Keep this note"));
    assert_eq!(
        saved.style,
        crate::highlight_style::HighlightStyle::Underline
    );
    assert!(matches!(
        app.saved_popup.as_ref().unwrap().view,
        View::Actions(0)
    ));
    assert_eq!(app.current_history_location().as_ref(), Some(&origin));

    let final_selection = saved.selection.clone();
    app.save().unwrap();
    drop(app);
    let mut reopened = Reader::open(&fixture.root, &fixture.state, vec![font]).unwrap();
    reopened.open_path(&path).unwrap();
    let reopened_state = reopened.library.state(id).unwrap();
    assert_eq!(reopened_state.highlights[0].selection, final_selection);
    assert_eq!(
        reopened_state.highlights[0].note.as_deref(),
        Some("Keep this note")
    );
    assert_eq!(
        reopened_state.highlights[0].style,
        crate::highlight_style::HighlightStyle::Underline
    );
}

#[test]
fn saved_highlight_popup_can_expand_its_start_across_a_spine_edge() {
    let fixture = Fixture::new();
    let path = fixture.root.join("Spine Quote.epub");
    std::fs::write(
        &path,
        include_bytes!("../../tests/fixtures/quote-spine.epub"),
    )
    .unwrap();
    let font = crate::test_fixture("fonts/NotoSans-Regular.ttf");
    let mut app = Reader::open(&fixture.root, &fixture.state, vec![font.clone()]).unwrap();
    app.open_path(&path).unwrap();
    let (original, previous_chapter) = {
        let reading = &app.active.as_ref().unwrap().reading;
        let previous = reading.config.chapter(0).unwrap();
        let last = previous.reading_edge_word(false).unwrap();
        let next = reading.config.chapter(1).unwrap();
        let start = next.matches("Case Across").into_iter().next().unwrap();
        let end_start = next.matches("Normal quote").into_iter().next().unwrap();
        let end = next.anchor(end_start.block, end_start.offset + "Normal quote".len());
        (next.select_range(&start, &end).unwrap(), last.start.chapter)
    };
    app.selection = Some(original.clone());
    app.save_highlight(Some("Keep this note".into())).unwrap();
    let id = app.open_book_id().unwrap();
    app.library.state_mut(id).unwrap().highlights[0].style =
        crate::highlight_style::HighlightStyle::Underline;
    let origin = open_saved_highlight_actions(&mut app, &original, false);

    app.input(center(app.saved_layout().boundary_button(0))); // Start-
    let saved = &app.library.state(id).unwrap().highlights[0];
    assert_eq!(saved.selection.start.chapter, previous_chapter);
    assert_eq!(saved.selection.end.chapter, original.end.chapter);
    assert!(saved.selection.text.len() > original.text.len());
    assert_eq!(saved.note.as_deref(), Some("Keep this note"));
    assert_eq!(
        saved.style,
        crate::highlight_style::HighlightStyle::Underline
    );
    assert!(matches!(
        app.saved_popup.as_ref().unwrap().view,
        View::Actions(0)
    ));
    assert_eq!(app.current_history_location().as_ref(), Some(&origin));

    let final_selection = saved.selection.clone();
    app.save().unwrap();
    drop(app);
    let mut reopened = Reader::open(&fixture.root, &fixture.state, vec![font]).unwrap();
    reopened.open_path(&path).unwrap();
    let reopened_state = reopened.library.state(id).unwrap();
    assert_eq!(reopened_state.highlights[0].selection, final_selection);
    assert_eq!(
        reopened_state.highlights[0].note.as_deref(),
        Some("Keep this note")
    );
    assert_eq!(
        reopened_state.highlights[0].style,
        crate::highlight_style::HighlightStyle::Underline
    );
}

#[test]
fn saved_highlight_popup_can_expand_its_end_across_a_spine_edge() {
    let fixture = Fixture::new();
    let path = fixture.root.join("Spine Quote.epub");
    std::fs::write(
        &path,
        include_bytes!("../../tests/fixtures/quote-spine.epub"),
    )
    .unwrap();
    let font = crate::test_fixture("fonts/NotoSans-Regular.ttf");
    let mut app = Reader::open(&fixture.root, &fixture.state, vec![font.clone()]).unwrap();
    app.open_path(&path).unwrap();
    let (original, next_chapter) = {
        let reading = &app.active.as_ref().unwrap().reading;
        let first = reading.config.chapter(0).unwrap();
        let start = first.matches("Case Start").into_iter().next().unwrap();
        let last = first.reading_edge_word(false).unwrap();
        let next = reading.config.chapter(1).unwrap();
        let next_start = next.matches("Case Across").into_iter().next().unwrap();
        (
            reading.anchored_quote(&start, &last.end).unwrap(),
            next_start.chapter,
        )
    };
    assert_eq!(original.start.chapter, original.end.chapter);
    app.selection = Some(original.clone());
    app.save_highlight(Some("Keep this note".into())).unwrap();
    let id = app.open_book_id().unwrap();
    app.library.state_mut(id).unwrap().highlights[0].style =
        crate::highlight_style::HighlightStyle::Underline;
    let origin = open_saved_highlight_actions(&mut app, &original, false);

    app.input(center(app.saved_layout().boundary_button(3))); // End+
    let saved = &app.library.state(id).unwrap().highlights[0];
    assert_eq!(saved.selection.end.chapter, next_chapter);
    assert!(saved.selection.text.len() > original.text.len());
    assert_eq!(saved.note.as_deref(), Some("Keep this note"));
    assert_eq!(
        saved.style,
        crate::highlight_style::HighlightStyle::Underline
    );
    assert!(matches!(
        app.saved_popup.as_ref().unwrap().view,
        View::Actions(0)
    ));
    assert_eq!(app.current_history_location().as_ref(), Some(&origin));

    let final_selection = saved.selection.clone();
    app.save().unwrap();
    drop(app);
    let mut reopened = Reader::open(&fixture.root, &fixture.state, vec![font]).unwrap();
    reopened.open_path(&path).unwrap();
    let reopened_state = reopened.library.state(id).unwrap();
    assert_eq!(reopened_state.highlights[0].selection, final_selection);
    assert_eq!(
        reopened_state.highlights[0].note.as_deref(),
        Some("Keep this note")
    );
    assert_eq!(
        reopened_state.highlights[0].style,
        crate::highlight_style::HighlightStyle::Underline
    );
}

#[test]
fn saved_highlight_popup_boundary_skips_a_hidden_flow_and_stays_in_the_regular_flow() {
    use std::io::{Read as _, Write as _};

    let fixture = Fixture::new();
    let path = fixture.root.join("Flow boundary.epub");
    let original_epub = include_bytes!("../../tests/fixtures/long-chapter.epub");
    let mut source = zip::ZipArchive::new(std::io::Cursor::new(original_epub.as_slice())).unwrap();
    let mut output = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let mut changed = false;
    for index in 0..source.len() {
        let mut entry = source.by_index(index).unwrap();
        let name = entry.name().to_owned();
        let compression = entry.compression();
        let mut contents = Vec::new();
        entry.read_to_end(&mut contents).unwrap();
        if name == "EPUB/chapters/walk.xhtml" {
            let text = String::from_utf8(contents).unwrap();
            let paged = text.replace(
                "<p id=\"station-",
                "<p style=\"break-before:page\" id=\"station-",
            );
            assert_ne!(paged, text);
            contents = paged.into_bytes();
            changed = true;
        }
        output
            .start_file(
                name,
                zip::write::SimpleFileOptions::default().compression_method(compression),
            )
            .unwrap();
        output.write_all(&contents).unwrap();
    }
    assert!(changed, "the paged fixture must contain station paragraphs");
    std::fs::write(&path, output.finish().unwrap().into_inner()).unwrap();

    let font = crate::test_fixture("fonts/NotoSans-Regular.ttf");
    let mut app = Reader::open(&fixture.root, &fixture.state, vec![font.clone()]).unwrap();
    app.open_path(&path).unwrap();
    let (original, hidden_point, regular_point, hidden_page, regular_page) = {
        let reading = &app.active.as_ref().unwrap().reading;
        let probe = &reading.probe;
        let hidden = probe.fragment("station-020").unwrap();
        let hidden_anchor = probe.anchor(hidden.block, hidden.offset);
        let regular = probe.fragment("station-050").unwrap();
        let regular_block = probe
            .source
            .blocks
            .iter()
            .find(|block| block.key == regular.block)
            .unwrap();
        let regular_anchor = probe.anchor(regular.block, regular.offset);
        let end = probe.anchor(regular_block.key, regular_block.text.len());
        let selection = probe.select_range(&regular_anchor, &end).unwrap();
        let hidden_page = probe.page_for(&hidden_anchor).unwrap();
        let regular_page = probe.page_for(&regular_anchor).unwrap();
        assert!(regular_page > hidden_page + 1);
        let previous = reading
            .adjacent_saved_word(
                &regular_anchor,
                crate::selection::AdjacentWord::Before,
                true,
                None,
            )
            .unwrap();
        assert!(probe.page_for(&previous.start).unwrap() < regular_page);
        (
            selection,
            ReadingPosition {
                chapter: 0,
                page: hidden_page,
                anchor: Some(hidden_anchor),
            },
            ReadingPosition {
                chapter: 0,
                page: regular_page,
                anchor: Some(regular_anchor),
            },
            hidden_page,
            regular_page,
        )
    };
    app.selection = Some(original.clone());
    app.save_highlight(Some("Keep this note".into())).unwrap();
    let id = app.open_book_id().unwrap();
    app.library.state_mut(id).unwrap().highlights[0].style =
        crate::highlight_style::HighlightStyle::Underline;

    let mut flows = crate::library::hidden_flows::HiddenFlows::default();
    flows.enabled = true;
    flows
        .toggle(hidden_point, None)
        .expect("hidden flow begins at its saved source point");
    flows
        .toggle(regular_point, None)
        .expect("regular flow restarts at its saved source point");
    app.library.state_mut(id).unwrap().hidden_flows = flows.clone();
    app.active
        .as_mut()
        .unwrap()
        .reading
        .set_hidden_flows(flows)
        .unwrap();
    let map = app
        .active
        .as_ref()
        .unwrap()
        .reading
        .custom_flow_map()
        .unwrap();
    assert_ne!(map.flow(hidden_page), 0);
    assert_eq!(map.flow(regular_page), 0);
    assert_ne!(map.flow(regular_page - 1), 0);
    let (previous_hidden, previous_regular) = {
        let reading = &app.active.as_ref().unwrap().reading;
        let previous_hidden = reading
            .adjacent_saved_word(
                &original.start,
                crate::selection::AdjacentWord::Before,
                true,
                None,
            )
            .unwrap();
        let previous_regular = reading
            .adjacent_saved_word(
                &original.start,
                crate::selection::AdjacentWord::Before,
                true,
                Some(0),
            )
            .unwrap();
        (previous_hidden, previous_regular)
    };
    let previous_hidden_page = app
        .active
        .as_ref()
        .unwrap()
        .reading
        .probe
        .page_for(&previous_hidden.start)
        .unwrap();
    let previous_regular_page = app
        .active
        .as_ref()
        .unwrap()
        .reading
        .probe
        .page_for(&previous_regular.start)
        .unwrap();
    assert_ne!(map.flow(previous_hidden_page), 0);
    assert_eq!(map.flow(previous_regular_page), 0);

    app.show(Screen::Book);
    app.restore_position(&ReadingPosition {
        chapter: 0,
        page: regular_page,
        anchor: Some(original.start.clone()),
    })
    .unwrap();
    let origin = app.current_history_location().unwrap();
    let rect = app
        .active
        .as_ref()
        .unwrap()
        .reading
        .highlight_rects(&original)
        .into_iter()
        .next()
        .expect("the saved highlight is visible in the regular flow");
    app.input(Input::Tap(
        (rect.x + rect.width / 2) as f32,
        (rect.y + rect.height / 2) as f32,
    ));
    assert!(matches!(
        app.saved_popup.as_ref().unwrap().view,
        View::Note(0)
    ));
    app.input(center(app.saved_layout().button(1, 2)));
    assert!(matches!(
        app.saved_popup.as_ref().unwrap().view,
        View::Actions(0)
    ));

    assert_eq!(
        app.input(center(app.saved_layout().boundary_button(0))), // Start-
        Change::Partial
    );
    let saved = &app.library.state(id).unwrap().highlights[0];
    assert_eq!(saved.selection.start, previous_regular.start);
    assert_eq!(saved.selection.end, original.end);
    assert_eq!(saved.note.as_deref(), Some("Keep this note"));
    assert_eq!(
        saved.style,
        crate::highlight_style::HighlightStyle::Underline
    );
    assert_eq!(app.active.as_ref().unwrap().reading.page, regular_page);
    assert_eq!(app.current_history_location().as_ref(), Some(&origin));
    assert!(matches!(
        app.saved_popup.as_ref().unwrap().view,
        View::Actions(0)
    ));
    assert_eq!(app.notice.as_deref(), Some("Highlight extended"));

    let final_selection = saved.selection.clone();
    app.save().unwrap();
    drop(app);
    let mut reopened = Reader::open(&fixture.root, &fixture.state, vec![font]).unwrap();
    reopened.open_path(&path).unwrap();
    let reopened_state = reopened.library.state(id).unwrap();
    assert!(reopened_state.hidden_flows.enabled);
    assert_eq!(reopened_state.highlights[0].selection, final_selection);
    assert_eq!(
        reopened_state.highlights[0].note.as_deref(),
        Some("Keep this note")
    );
    assert_eq!(
        reopened_state.highlights[0].style,
        crate::highlight_style::HighlightStyle::Underline
    );
}

#[test]
fn saved_epub_highlight_boundaries_can_be_placed_at_character_carets() {
    let (_fixture, mut app, font, external) = fixture(None, false);
    let original = {
        let probe = &app.active.as_ref().unwrap().reading.probe;
        let fragment = probe.fragment("tide-note").unwrap();
        let block = probe
            .source
            .blocks
            .iter()
            .find(|block| block.key == fragment.block)
            .unwrap();
        let start = probe.anchor(block.key, fragment.offset + "The ".len());
        let end = probe.anchor(block.key, start.offset + "first".len());
        probe.select_range(&start, &end).unwrap()
    };
    app.selection = Some(original.clone());
    app.save_highlight(None).unwrap();
    app.highlight_index = 0;
    app.begin_extending_highlight().unwrap();

    let (start_point, start_anchor, after_start) = {
        let reading = &app.active.as_ref().unwrap().reading;
        let rect = reading.highlight_rects(&original)[0];
        let mut point = None;
        for y in rect.y..rect.y + rect.height {
            for x in rect.x..rect.x + rect.width {
                let Some(anchor) = reading
                    .probe
                    .text_position_at(reading.page, x as f32, y as f32)
                else {
                    continue;
                };
                if reading.probe.compare_text_anchors(&anchor, &original.start)
                    == Some(std::cmp::Ordering::Greater)
                    && reading.probe.compare_text_anchors(&anchor, &original.end)
                        == Some(std::cmp::Ordering::Less)
                {
                    let Ok(selection) = reading.anchored_quote(&anchor, &original.end) else {
                        continue;
                    };
                    point = Some(((x as f32, y as f32), anchor, selection));
                    break;
                }
            }
            if point.is_some() {
                break;
            }
        }
        let ((x, y), anchor, selection) = point.expect("highlight has a character caret");
        ((x, y), anchor, selection)
    };

    // The editor starts on the Start boundary (control 5 toggles it), so a page tap
    // fixes the first endpoint to the character caret chosen from the displayed page.
    app.range_input(Input::Tap(start_point.0, start_point.1));
    let current = match &app.range_edit.as_ref().unwrap().draft {
        super::extend_highlight::Draft::Text { current, .. } => current,
        super::extend_highlight::Draft::Fixed { .. } => panic!("EPUB uses text selection"),
    };
    assert_eq!(current, &after_start);
    assert_ne!(current.start, original.start);
    assert!(!current.text.is_empty());

    let (end_point, end_anchor, after_end) = {
        let reading = &app.active.as_ref().unwrap().reading;
        let current = match &app.range_edit.as_ref().unwrap().draft {
            super::extend_highlight::Draft::Text { current, .. } => current,
            super::extend_highlight::Draft::Fixed { .. } => unreachable!(),
        };
        let rects = reading.highlight_rects(current);
        let mut candidate = None;
        for rect in &rects {
            for y in rect.y..rect.y + rect.height {
                for x in rect.x..rect.x + rect.width {
                    let Some(anchor) =
                        reading
                            .probe
                            .text_position_at(reading.page, x as f32, y as f32)
                    else {
                        continue;
                    };
                    if reading.probe.compare_text_anchors(&current.start, &anchor)
                        != Some(std::cmp::Ordering::Less)
                        || reading.probe.compare_text_anchors(&anchor, &current.end)
                            != Some(std::cmp::Ordering::Less)
                    {
                        continue;
                    }
                    let Ok(selection) = reading.anchored_quote(&current.start, &anchor) else {
                        continue;
                    };
                    candidate = Some(((x as f32, y as f32), anchor, selection));
                    break;
                }
                if candidate.is_some() {
                    break;
                }
            }
            if candidate.is_some() {
                break;
            }
        }
        candidate.expect("edited highlight has a second character caret")
    };
    let set_end = center(app.range_controls()[5]);
    app.range_input(set_end);
    app.range_input(Input::Tap(end_point.0, end_point.1));
    let current = match &app.range_edit.as_ref().unwrap().draft {
        super::extend_highlight::Draft::Text { current, .. } => current,
        super::extend_highlight::Draft::Fixed { .. } => unreachable!(),
    };
    assert_eq!(current.start, start_anchor);
    assert_eq!(current, &after_end);
    assert_eq!(current.end, end_anchor);
    assert!(!current.text.is_empty());

    if !external {
        let mut canvas = Canvas::new(WIDTH, HEIGHT, &[font.display().to_string()]).unwrap();
        capture(
            &app,
            &mut canvas,
            "READER_HIGHLIGHT_BOUNDARY_SCREENSHOT",
            false,
        );
    }

    let unchanged = current.clone();
    assert!(app.set_text_boundary(current.start.clone()).is_err());
    let current = match &app.range_edit.as_ref().unwrap().draft {
        super::extend_highlight::Draft::Text { current, .. } => current,
        super::extend_highlight::Draft::Fixed { .. } => unreachable!(),
    };
    assert_eq!(
        current, &unchanged,
        "an empty range must not replace the draft"
    );
}

#[test]
fn saved_epub_highlight_can_trim_edge_words_without_losing_the_final_word() {
    let (_fixture, mut app, _font, _external) = fixture(None, false);
    let original = {
        let probe = &app.active.as_ref().unwrap().reading.probe;
        let fragment = probe.fragment("tide-note").unwrap();
        let block = probe
            .source
            .blocks
            .iter()
            .find(|block| block.key == fragment.block)
            .unwrap();
        let start = probe.anchor(block.key, fragment.offset);
        let end = probe.anchor(block.key, start.offset + "The first step".len());
        probe.select_range(&start, &end).unwrap()
    };
    assert_eq!(original.text, "The first step");
    app.selection = Some(original);
    app.save_highlight(None).unwrap();
    app.highlight_index = 0;
    app.begin_extending_highlight().unwrap();

    let word_point = |app: &Reader, offset: usize, length: usize| {
        let reading = &app.active.as_ref().unwrap().reading;
        let block = reading
            .probe
            .source
            .blocks
            .iter()
            .find(|block| block.key == reading.anchor().unwrap().block)
            .unwrap();
        let start = reading.probe.anchor(block.key, offset);
        let end = reading.probe.anchor(block.key, offset + length);
        let word = reading.probe.select_range(&start, &end).unwrap();
        let rect = reading.highlight_rects(&word)[0];
        (
            (rect.x + rect.width / 2) as f32,
            (rect.y + rect.height / 2) as f32,
        )
    };

    let first_word = word_point(
        &app,
        app.active
            .as_ref()
            .unwrap()
            .reading
            .anchor()
            .unwrap()
            .offset,
        3,
    );
    app.range_input(Input::LongTap(first_word.0, first_word.1));
    let current = match &app.range_edit.as_ref().unwrap().draft {
        super::extend_highlight::Draft::Text { current, .. } => current.clone(),
        super::extend_highlight::Draft::Fixed { .. } => unreachable!(),
    };
    assert_eq!(current.text, "first step");

    let fragment = app
        .active
        .as_ref()
        .unwrap()
        .reading
        .probe
        .fragment("tide-note")
        .unwrap();
    let last_word = word_point(&app, fragment.offset + "The first ".len(), 4);
    app.range_input(Input::LongTap(last_word.0, last_word.1));
    let current = match &app.range_edit.as_ref().unwrap().draft {
        super::extend_highlight::Draft::Text { current, .. } => current.clone(),
        super::extend_highlight::Draft::Fixed { .. } => unreachable!(),
    };
    assert_eq!(current.text, "first");

    let final_word = word_point(&app, current.start.offset, current.text.len());
    app.range_input(Input::LongTap(final_word.0, final_word.1));
    let unchanged = match &app.range_edit.as_ref().unwrap().draft {
        super::extend_highlight::Draft::Text { current, .. } => current,
        super::extend_highlight::Draft::Fixed { .. } => unreachable!(),
    };
    assert_eq!(unchanged.text, "first");
}

#[test]
fn saved_epub_highlight_boundary_buttons_step_words_in_both_directions() {
    let (_fixture, mut app, _font, _external) = fixture(None, false);
    let original = {
        let probe = &app.active.as_ref().unwrap().reading.probe;
        let fragment = probe.fragment("tide-note").unwrap();
        let block = probe
            .source
            .blocks
            .iter()
            .find(|block| block.key == fragment.block)
            .unwrap();
        let start = probe.anchor(block.key, fragment.offset);
        let end = probe.anchor(block.key, start.offset + "The first step".len());
        probe.select_range(&start, &end).unwrap()
    };
    assert_eq!(original.text, "The first step");
    app.selection = Some(original.clone());
    app.save_highlight(None).unwrap();
    app.highlight_index = 0;
    app.begin_extending_highlight().unwrap();

    let tap_control = |app: &mut Reader, index: usize| {
        let input = center(app.range_controls()[index]);
        app.range_input(input);
    };
    let Input::Tap(x, y) = center(app.range_controls()[2]) else {
        unreachable!();
    };
    app.range_input(Input::LongTap(x, y));
    let current = match &app.range_edit.as_ref().unwrap().draft {
        super::extend_highlight::Draft::Text { current, .. } => current,
        super::extend_highlight::Draft::Fixed { .. } => unreachable!(),
    };
    assert_eq!(
        current.text, original.text,
        "paged long press stays word-based"
    );

    tap_control(&mut app, 2); // Start+
    let current = match &app.range_edit.as_ref().unwrap().draft {
        super::extend_highlight::Draft::Text { current, .. } => current,
        super::extend_highlight::Draft::Fixed { .. } => unreachable!(),
    };
    assert_eq!(current.text, "first step");

    tap_control(&mut app, 1); // Start-
    tap_control(&mut app, 4); // End+
    tap_control(&mut app, 3); // End-
    let current = match &app.range_edit.as_ref().unwrap().draft {
        super::extend_highlight::Draft::Text { current, .. } => current,
        super::extend_highlight::Draft::Fixed { .. } => unreachable!(),
    };
    assert_eq!(current.text, original.text);
}

#[test]
fn saved_epub_highlight_boundary_long_press_steps_by_grapheme_in_continuous_view() {
    let (_fixture, mut app, _font, _external) = fixture(None, false);
    let original = {
        let probe = &app.active.as_ref().unwrap().reading.probe;
        let fragment = probe.fragment("tide-note").unwrap();
        let block = probe
            .source
            .blocks
            .iter()
            .find(|block| block.key == fragment.block)
            .unwrap();
        let start = probe.anchor(block.key, fragment.offset);
        let end = probe.anchor(block.key, start.offset + "The first step".len());
        probe.select_range(&start, &end).unwrap()
    };
    app.selection = Some(original.clone());
    app.save_highlight(None).unwrap();
    app.highlight_index = 0;
    app.begin_extending_highlight().unwrap();
    app.active
        .as_mut()
        .unwrap()
        .reading
        .set_continuous(true)
        .unwrap();

    let Input::Tap(x, y) = center(app.range_controls()[2]) else {
        unreachable!();
    };
    app.range_input(Input::LongTap(x, y));
    let current = match &app.range_edit.as_ref().unwrap().draft {
        super::extend_highlight::Draft::Text { current, .. } => current,
        super::extend_highlight::Draft::Fixed { .. } => unreachable!(),
    };
    assert_eq!(current.text, "he first step");
    assert_ne!(current.start, original.start);

    let Input::Tap(x, y) = center(app.range_controls()[1]) else {
        unreachable!();
    };
    app.range_input(Input::LongTap(x, y));
    let current = match &app.range_edit.as_ref().unwrap().draft {
        super::extend_highlight::Draft::Text { current, .. } => current,
        super::extend_highlight::Draft::Fixed { .. } => unreachable!(),
    };
    assert_eq!(current.text, original.text);
}

#[test]
fn saved_epub_highlight_nudge_reveals_an_offscreen_boundary_in_continuous_view() {
    let fixture = Fixture::new();
    let path = fixture.root.join("Long Chapter.epub");
    std::fs::write(
        &path,
        include_bytes!("../../tests/fixtures/long-chapter.epub"),
    )
    .unwrap();
    let font = crate::test_fixture("fonts/NotoSans-Regular.ttf");
    let mut app = Reader::open(&fixture.root, &fixture.state, vec![font]).unwrap();
    app.open_path(&path).unwrap();
    let original = {
        let probe = &app.active.as_ref().unwrap().reading.probe;
        let start = probe.fragment("station-001").unwrap();
        let block = probe
            .source
            .blocks
            .iter()
            .find(|block| block.key == start.block)
            .unwrap();
        let end = probe.anchor(
            block.key,
            start.offset + "Observation 001. Linh paused".len(),
        );
        probe.select_range(&start, &end).unwrap()
    };
    app.selection = Some(original.clone());
    app.save_highlight(None).unwrap();
    app.highlight_index = 0;
    app.begin_extending_highlight().unwrap();
    {
        let reading = &mut app.active.as_mut().unwrap().reading;
        reading.set_continuous(true).unwrap();
        let top = reading.scroll_history_top().unwrap();
        let end = reading.probe.scroll_end();
        assert!(end > top, "fixture spans multiple rolling screens");
        reading.drag_scroll(end - top).unwrap();
        assert!(reading.page > 0, "test setup moved away from the highlight");
    }

    let Input::Tap(x, y) = center(app.range_controls()[2]) else {
        unreachable!();
    };
    app.range_input(Input::Tap(x, y));
    let reading = &app.active.as_ref().unwrap().reading;
    assert_eq!(reading.page, 0, "the moved start edge returns into view");
    let current = match &app.range_edit.as_ref().unwrap().draft {
        super::extend_highlight::Draft::Text { current, .. } => current,
        super::extend_highlight::Draft::Fixed { .. } => unreachable!(),
    };
    assert_ne!(current.start, original.start);
    assert!(!current.text.is_empty());
}

#[test]
fn saved_epub_highlight_boundaries_step_across_a_spine_edge_in_continuous_view() {
    let fixture = Fixture::new();
    let path = fixture.root.join("Spine Quote.epub");
    std::fs::write(
        &path,
        include_bytes!("../../tests/fixtures/quote-spine.epub"),
    )
    .unwrap();
    let font = crate::test_fixture("fonts/NotoSans-Regular.ttf");
    let mut app = Reader::open(&fixture.root, &fixture.state, vec![font]).unwrap();
    app.open_path(&path).unwrap();
    let (original, previous_chapter) = {
        let reading = &app.active.as_ref().unwrap().reading;
        let previous = reading.config.chapter(0).unwrap();
        let last = previous.reading_edge_word(false).unwrap();
        let next = reading.config.chapter(1).unwrap();
        let start = next.matches("Case Across").into_iter().next().unwrap();
        let end_start = next.matches("Normal quote").into_iter().next().unwrap();
        let end = next.anchor(end_start.block, end_start.offset + "Normal quote".len());
        (next.select_range(&start, &end).unwrap(), last.start.chapter)
    };
    app.selection = Some(original.clone());
    app.save_highlight(None).unwrap();
    app.highlight_index = 0;

    for by_character in [true, false] {
        app.begin_extending_highlight().unwrap();
        app.active
            .as_mut()
            .unwrap()
            .reading
            .set_continuous(true)
            .unwrap();
        let Input::Tap(x, y) = center(app.range_controls()[1]) else {
            unreachable!();
        };
        let input = if by_character {
            Input::LongTap(x, y)
        } else {
            Input::Tap(x, y)
        };
        assert_eq!(app.range_input(input), Change::Partial);

        let reading = &app.active.as_ref().unwrap().reading;
        assert_eq!(
            reading.chapter, 0,
            "the moved edge is revealed in the prior chapter"
        );
        let super::extend_highlight::Draft::Text { current, .. } =
            &app.range_edit.as_ref().unwrap().draft
        else {
            panic!("expected an EPUB highlight")
        };
        assert_eq!(current.start.chapter, previous_chapter);
        assert!(current.text.len() > original.text.len());
        let Input::Tap(x, y) = center(app.range_controls()[0]) else {
            unreachable!();
        };
        assert_eq!(app.range_input(Input::Tap(x, y)), Change::Partial);
        assert_eq!(
            app.library
                .state(app.open_book_id().unwrap())
                .unwrap()
                .highlights[0]
                .selection,
            original,
            "cancelling keeps the saved range unchanged"
        );
    }
}

#[test]
fn saved_epub_highlight_end_can_shrink_back_across_a_spine_edge() {
    let fixture = Fixture::new();
    let path = fixture.root.join("Spine Quote.epub");
    std::fs::write(
        &path,
        include_bytes!("../../tests/fixtures/quote-spine.epub"),
    )
    .unwrap();
    let font = crate::test_fixture("fonts/NotoSans-Regular.ttf");
    let mut app = Reader::open(&fixture.root, &fixture.state, vec![font]).unwrap();
    app.open_path(&path).unwrap();
    let original = {
        let reading = &app.active.as_ref().unwrap().reading;
        let first = reading.config.chapter(0).unwrap();
        let start = first.matches("Case Start").into_iter().next().unwrap();
        let second = reading.config.chapter(1).unwrap();
        let end_start = second.matches("Case Across").into_iter().next().unwrap();
        let end = second.anchor(end_start.block, end_start.offset + "Case".len());
        reading.anchored_quote(&start, &end).unwrap()
    };
    app.selection = Some(original.clone());
    app.save_highlight(Some("Preserve this note".into()))
        .unwrap();
    app.highlight_index = 0;
    app.begin_extending_highlight().unwrap();
    app.active
        .as_mut()
        .unwrap()
        .reading
        .set_continuous(true)
        .unwrap();

    let Input::Tap(x, y) = center(app.range_controls()[3]) else {
        unreachable!();
    };
    assert_eq!(app.range_input(Input::Tap(x, y)), Change::Partial);
    let first_trimmed = match &app.range_edit.as_ref().unwrap().draft {
        super::extend_highlight::Draft::Text { current, .. } => current.clone(),
        super::extend_highlight::Draft::Fixed { .. } => unreachable!(),
    };
    assert_eq!(first_trimmed.end.chapter, original.end.chapter);
    assert!(first_trimmed.text.len() < original.text.len());

    assert_eq!(app.range_input(Input::Tap(x, y)), Change::Partial);
    let reading = &app.active.as_ref().unwrap().reading;
    assert_eq!(
        reading.chapter, 0,
        "the new end edge is revealed in the prior chapter"
    );
    let super::extend_highlight::Draft::Text { current, .. } =
        &app.range_edit.as_ref().unwrap().draft
    else {
        panic!("expected an EPUB highlight")
    };
    assert_eq!(current.end.chapter, original.start.chapter);
    assert!(!current.text.is_empty());
    let saved = current.clone();
    let Input::Tap(x, y) = center(app.range_controls()[6]) else {
        unreachable!();
    };
    assert_eq!(app.range_input(Input::Tap(x, y)), Change::Partial);
    let mark = &app
        .library
        .state(app.open_book_id().unwrap())
        .unwrap()
        .highlights[0];
    assert_eq!(mark.selection, saved);
    assert_eq!(mark.note.as_deref(), Some("Preserve this note"));
}

#[test]
fn saved_highlight_word_step_buttons_have_local_pressed_feedback_in_both_themes() {
    let (_fixture, mut app, font, _external) = fixture(None, false);
    let original = {
        let probe = &app.active.as_ref().unwrap().reading.probe;
        let fragment = probe.fragment("tide-note").unwrap();
        let block = probe
            .source
            .blocks
            .iter()
            .find(|block| block.key == fragment.block)
            .unwrap();
        let start = probe.anchor(block.key, fragment.offset);
        let end = probe.anchor(block.key, start.offset + "The first step".len());
        probe.select_range(&start, &end).unwrap()
    };
    app.selection = Some(original);
    app.save_highlight(None).unwrap();
    app.highlight_index = 0;
    app.begin_extending_highlight().unwrap();

    let font_paths = vec![font.display().to_string()];
    let controls = app.range_controls();
    assert!(
        controls[1..5]
            .iter()
            .all(|rect| rect.w >= 100 && rect.h >= 100)
    );
    for dark in [false, true] {
        let mut canvas = Canvas::new(WIDTH, HEIGHT, &font_paths).unwrap();
        for rect in controls[1..5].iter().copied() {
            let normal = primitive_app::frame(&app, &mut canvas, dark);
            assert!(canvas.press_at((rect.x + rect.w / 2) as f32, (rect.y + rect.h / 2) as f32,));
            let pressed = primitive_app::frame(&app, &mut canvas, dark);
            let mut changed = 0;
            for (index, (before, after)) in normal.iter().zip(&pressed).enumerate() {
                if before != after {
                    assert!(rect.contains(
                        (index % WIDTH as usize) as f32,
                        (index / WIDTH as usize) as f32,
                    ));
                    changed += 1;
                }
            }
            assert!(changed > 500, "boundary control {rect:?} did not reverse");
            canvas.clear_press();
        }
    }
}

#[test]
fn saved_pdf_highlight_boundaries_can_be_moved_to_words() {
    let fixture = Fixture::new();
    let path = fixture.root.join("Boundary words.pdf");
    let content = "BT /F1 24 Tf 48 340 Td (one two three four five six) Tj ET";
    let stream = format!(
        "<< /Length {} >>\nstream\n{content}\nendstream",
        content.len()
    );
    let bytes = crate::fixed::tests::pdf_objects(&[
        "<< /Type /Catalog /Pages 2 0 R >>",
        "<< /Type /Pages /Count 1 /Kids [3 0 R] >>",
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 622 430] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>",
        &stream,
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
    ]);
    std::fs::write(&path, bytes).unwrap();
    let font = crate::test_fixture("fonts/NotoSans-Regular.ttf");
    let mut app = Reader::open(&fixture.root, &fixture.state, vec![font.clone()]).unwrap();
    app.open_path(&path).unwrap();

    let (id, entry, text) = {
        let fixed = app.fixed.as_ref().unwrap();
        (
            fixed.id,
            fixed.entry.clone(),
            fixed.reading.page_text(0).unwrap(),
        )
    };
    let word_index = |expected: &str| {
        text.words
            .iter()
            .position(|word| text.text[word.bytes.clone()] == *expected)
            .unwrap_or_else(|| panic!("PDF text layer is missing {expected:?}: {}", text.text))
    };
    let first = word_index("two");
    let end = word_index("four");
    let selected_text = text.text[text.words[first].bytes.start..text.words[end].bytes.end].into();
    app.library
        .remember(&entry, id, &entry.title)
        .add_pdf_highlight(PdfHighlight {
            edited_text: None,
            updated_at: None,
            chapter_title: None,
            color: Default::default(),
            created_at: None,
            style: Default::default(),
            page: 0,
            bounds: text.words[first..=end]
                .iter()
                .map(|word| word.bounds)
                .collect(),
            continuation: vec![],
            text: selected_text,
            note: Some("Keep this note".into()),
        })
        .unwrap();
    app.highlight_index = 0;
    app.begin_extending_highlight().unwrap();

    let tap_control = |app: &mut Reader, index: usize| {
        let input = center(app.range_controls()[index]);
        app.range_input(input);
    };
    tap_control(&mut app, 2); // Start+
    let current = match &app.range_edit.as_ref().unwrap().draft {
        super::extend_highlight::Draft::Fixed { current, .. } => current,
        super::extend_highlight::Draft::Text { .. } => unreachable!(),
    };
    assert_eq!(current.text, "three four");
    assert_eq!(current.note.as_deref(), Some("Keep this note"));
    tap_control(&mut app, 1); // Start-
    tap_control(&mut app, 4); // End+
    tap_control(&mut app, 3); // End-
    let current = match &app.range_edit.as_ref().unwrap().draft {
        super::extend_highlight::Draft::Fixed { current, .. } => current,
        super::extend_highlight::Draft::Text { .. } => unreachable!(),
    };
    assert_eq!(current.text, "two three four");

    let point = |app: &Reader, index: usize| {
        let fixed = app.fixed.as_ref().unwrap();
        fixed
            .reading
            .visible_rectangle(0, text.words[index].bounds)
            .unwrap()
            .center()
    };
    // Control 5 toggles which boundary a page tap sets; the editor starts on Start.
    let toggle = center(app.range_controls()[5]);
    app.range_input(toggle);
    assert_eq!(app.notice.as_deref(), Some("Tap page to set end"));
    app.range_input(toggle);
    assert_eq!(app.notice.as_deref(), Some("Tap page to set start"));
    let invalid = point(&app, word_index("five"));
    app.range_input(Input::Tap(invalid.x as f32, invalid.y as f32));
    let current = match &app.range_edit.as_ref().unwrap().draft {
        super::extend_highlight::Draft::Fixed { current, .. } => current,
        super::extend_highlight::Draft::Text { .. } => unreachable!(),
    };
    assert_eq!(
        current.text, "two three four",
        "an inverted boundary is rejected"
    );
    let start = point(&app, word_index("three"));
    app.range_input(Input::Tap(start.x as f32, start.y as f32));
    let current = match &app.range_edit.as_ref().unwrap().draft {
        super::extend_highlight::Draft::Fixed { current, .. } => current,
        super::extend_highlight::Draft::Text { .. } => panic!("PDF uses fixed-page selection"),
    };
    assert_eq!(current.text, "three four");
    assert_eq!(current.note.as_deref(), Some("Keep this note"));
    let mut canvas = Canvas::new(WIDTH, HEIGHT, &[font.display().to_string()]).unwrap();
    capture(
        &app,
        &mut canvas,
        "READER_FIXED_HIGHLIGHT_BOUNDARY_SCREENSHOT",
        false,
    );

    let set_end = center(app.range_controls()[5]);
    app.range_input(set_end);
    let end = point(&app, word_index("three"));
    app.range_input(Input::Tap(end.x as f32, end.y as f32));
    let current = match &app.range_edit.as_ref().unwrap().draft {
        super::extend_highlight::Draft::Fixed { current, .. } => current,
        super::extend_highlight::Draft::Text { .. } => unreachable!(),
    };
    assert_eq!(current.text, "three");

    app.range_input(Input::Tap(WIDTH as f32 - 275.0, PAGE_HEIGHT as f32 + 35.0));
    assert!(app.range_edit.is_none());
    let saved = &app.library.state(id).unwrap().pdf_highlights[0];
    assert_eq!(saved.text, "three");
    assert_eq!(saved.note.as_deref(), Some("Keep this note"));
    assert!(saved.updated_at.is_some());
}

#[test]
fn saved_pdf_highlight_boundaries_step_across_pages_and_follow_the_moved_edge() {
    let fixture = Fixture::new();
    let path = fixture.root.join("Cross-page boundaries.pdf");
    let first_content = "BT /F1 24 Tf 48 340 Td (alpha beta) Tj ET";
    let second_content = "BT /F1 24 Tf 48 340 Td (gamma delta) Tj ET";
    let first_stream = format!(
        "<< /Length {} >>\nstream\n{}\nendstream",
        first_content.len(),
        first_content
    );
    let second_stream = format!(
        "<< /Length {} >>\nstream\n{}\nendstream",
        second_content.len(),
        second_content
    );
    let bytes = crate::fixed::tests::pdf_objects(&[
        "<< /Type /Catalog /Pages 2 0 R >>",
        "<< /Type /Pages /Count 2 /Kids [3 0 R 4 0 R] /Resources << /Font << /F1 7 0 R >> >> >>",
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 622 430] /Contents 5 0 R >>",
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 622 430] /Contents 6 0 R >>",
        &first_stream,
        &second_stream,
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
    ]);
    std::fs::write(&path, bytes).unwrap();
    let font = crate::test_fixture("fonts/NotoSans-Regular.ttf");
    let mut app = Reader::open(&fixture.root, &fixture.state, vec![font]).unwrap();
    app.open_path(&path).unwrap();
    let (id, entry, first_text, second_text) = {
        let fixed = app.fixed.as_ref().unwrap();
        (
            fixed.id,
            fixed.entry.clone(),
            fixed.reading.page_text(0).unwrap(),
            fixed.reading.page_text(1).unwrap(),
        )
    };
    let word = |text: &crate::fixed_text::PdfPageText, expected: &str| {
        text.words
            .iter()
            .position(|word| text.text[word.bytes.clone()] == *expected)
            .unwrap_or_else(|| panic!("PDF text layer is missing {expected:?}: {}", text.text))
    };
    let save_single_word =
        |app: &mut Reader, page: usize, text: &crate::fixed_text::PdfPageText, name: &str| {
            let index = word(text, name);
            app.library
                .remember(&entry, id, &entry.title)
                .add_pdf_highlight(PdfHighlight {
                    edited_text: None,
                    updated_at: None,
                    chapter_title: None,
                    color: Default::default(),
                    created_at: None,
                    style: Default::default(),
                    page,
                    bounds: vec![text.words[index].bounds],
                    text: name.to_owned(),
                    note: Some("Keep this note".into()),
                    continuation: Vec::new(),
                })
                .unwrap();
        };

    save_single_word(&mut app, 0, &first_text, "beta");
    app.highlight_index = 0;
    app.begin_extending_highlight().unwrap();
    let end_next = center(app.range_controls()[4]);
    app.range_input(end_next); // End+
    let current = match &app.range_edit.as_ref().unwrap().draft {
        super::extend_highlight::Draft::Fixed { current, .. } => current,
        super::extend_highlight::Draft::Text { .. } => unreachable!(),
    };
    assert_eq!(current.text, "beta\ngamma");
    assert_eq!(app.fixed.as_ref().unwrap().reading.page(), 1);
    assert_eq!(current.note.as_deref(), Some("Keep this note"));
    app.range_input(Input::PageBack);
    // E-ink page keys are queued until the refresh interval expires.
    app.tick(Instant::now() + Duration::from_secs(1));
    assert_eq!(app.fixed.as_ref().unwrap().reading.page(), 0);
    let end_next_offscreen = center(app.range_controls()[4]);
    app.range_input(end_next_offscreen);
    let current = match &app.range_edit.as_ref().unwrap().draft {
        super::extend_highlight::Draft::Fixed { current, .. } => current,
        super::extend_highlight::Draft::Text { .. } => unreachable!(),
    };
    assert_eq!(current.text, "beta\ngamma delta");
    assert_eq!(app.fixed.as_ref().unwrap().reading.page(), 1);
    let end_previous = center(app.range_controls()[3]);
    app.range_input(end_previous); // End−
    let current = match &app.range_edit.as_ref().unwrap().draft {
        super::extend_highlight::Draft::Fixed { current, .. } => current,
        super::extend_highlight::Draft::Text { .. } => unreachable!(),
    };
    assert_eq!(current.text, "beta\ngamma");
    let end_previous = center(app.range_controls()[3]);
    app.range_input(end_previous); // End− across the page edge
    let current = match &app.range_edit.as_ref().unwrap().draft {
        super::extend_highlight::Draft::Fixed { current, .. } => current,
        super::extend_highlight::Draft::Text { .. } => unreachable!(),
    };
    assert_eq!(current.text, "beta");
    assert_eq!(app.fixed.as_ref().unwrap().reading.page(), 0);
    let cancel = center(app.range_controls()[0]);
    app.range_input(cancel);
    assert_eq!(app.fixed.as_ref().unwrap().reading.page(), 0);

    save_single_word(&mut app, 1, &second_text, "gamma");
    app.highlight_index = 1;
    app.begin_extending_highlight().unwrap();
    let start_previous = center(app.range_controls()[1]);
    app.range_input(start_previous); // Start−
    let current = match &app.range_edit.as_ref().unwrap().draft {
        super::extend_highlight::Draft::Fixed { current, .. } => current,
        super::extend_highlight::Draft::Text { .. } => unreachable!(),
    };
    assert_eq!(current.text, "beta\ngamma");
    assert_eq!(app.fixed.as_ref().unwrap().reading.page(), 0);
    let start_next = center(app.range_controls()[2]);
    app.range_input(start_next); // Start+
    let current = match &app.range_edit.as_ref().unwrap().draft {
        super::extend_highlight::Draft::Fixed { current, .. } => current,
        super::extend_highlight::Draft::Text { .. } => unreachable!(),
    };
    assert_eq!(current.text, "gamma");
    assert_eq!(app.fixed.as_ref().unwrap().reading.page(), 1);
    let cancel = center(app.range_controls()[0]);
    app.range_input(cancel);
    assert_eq!(app.fixed.as_ref().unwrap().reading.page(), 0);
}

#[test]
fn tap_saved_pdf_highlights_matches_zoomed_page_geometry_and_preserves_the_viewport() {
    let (_fixture, mut app, font, external) = fixture(Some("READER_TEST_TAP_PDF"), true);
    let page = if external {
        std::env::var("READER_TEST_TAP_PAGE")
            .unwrap_or_else(|_| "1".into())
            .parse::<usize>()
            .unwrap()
    } else {
        1
    };
    let fixed = app.fixed.as_mut().unwrap();
    let id = fixed.id;
    let text = fixed.reading.page_text(page).unwrap();
    let word = text
        .words
        .iter()
        .find(|w| w.bounds.x1 - w.bounds.x0 > 0.007 && w.bounds.y1 - w.bounds.y0 > 0.004)
        .unwrap();
    let bounds = word.bounds;
    let quote = &text.text[word.bytes.clone()];
    let state = app.library.remember(&fixed.entry, id, &fixed.entry.title);
    for note in [Some("Sounding at the jetty".into()), None] {
        state
            .add_pdf_highlight(PdfHighlight {
                edited_text: None,
                updated_at: None,
                chapter_title: None,
                color: Default::default(),
                created_at: None,
                style: Default::default(),
                page,
                bounds: vec![bounds],
                continuation: vec![],
                text: quote.into(),
                note,
            })
            .unwrap();
    }
    let mut view = fixed.reading.preferences();
    view.zoom = 4;
    fixed.reading.restore_view(view).unwrap();
    app.jump_fixed(page, FixedJump::regions(&[bounds])).unwrap();
    let fixed = app.fixed.as_ref().unwrap();
    assert_eq!(fixed.reading.preferences().zoom, 4);
    let p = fixed
        .reading
        .visible_rectangle(page, bounds)
        .unwrap()
        .center();
    let hit = Input::Tap(p.x as f32, p.y as f32);
    let origin = app.current_history_location().unwrap();
    let history = app.back.clone();
    let mut canvas = Canvas::new(WIDTH, HEIGHT, &[font.display().to_string()]).unwrap();
    let frame = primitive_app::frame(&app, &mut canvas, false);
    app.input(hit);
    assert!(
        app.saved_popup
            .as_ref()
            .is_some_and(|p| p.view == View::Choices && p.hits.len() == 2)
    );
    let row = center(app.saved_layout().row(0));
    app.input(row);
    capture(
        &app,
        &mut canvas,
        "READER_TAP_ZOOMED_PDF_SCREENSHOT",
        external,
    );
    assert!(
        app.saved_popup
            .as_ref()
            .is_some_and(|p| p.view == View::Note(0))
    );
    let close = center(app.saved_layout().close());
    app.input(close);
    assert!(app.current_history_location().as_ref() == Some(&origin) && app.back == history);
    assert!(primitive_app::frame(&app, &mut canvas, false) == frame);
    // The gesture outside the selected word still goes to the document.
    let left = (22.0_f32, 820.0_f32);
    let bounds = app
        .fixed
        .as_ref()
        .unwrap()
        .reading
        .visible_rectangle(page, bounds)
        .unwrap();
    let y = if bounds.contains(hayro::kurbo::Point::new(left.0 as f64, left.1 as f64)) {
        1100.0
    } else {
        left.1
    };
    let before_page = app.fixed.as_ref().unwrap().reading.page();
    let before_view = app.fixed.as_ref().unwrap().reading.preferences();
    app.input(Input::Tap(left.0, y));
    app.tick(Instant::now() + Duration::from_secs(2));
    assert!(app.saved_popup.is_none());
    let reading = &app.fixed.as_ref().unwrap().reading;
    assert_eq!(reading.page(), before_page);
    let after_view = reading.preferences();
    assert!(
        after_view.offset_x != before_view.offset_x || after_view.offset_y != before_view.offset_y
    );
}

#[test]
fn taps_on_saved_text_links_follow_the_link_before_opening_the_highlight() {
    let (_fixture, mut app, _, _) = fixture(None, false);
    let active = app.active.as_ref().unwrap();
    let block = active
        .reading
        .probe
        .source
        .blocks
        .iter()
        .find(|b| b.links.iter().any(|l| l.href.ends_with("#tide-note")))
        .unwrap();
    let link = block
        .links
        .iter()
        .find(|l| l.href.ends_with("#tide-note"))
        .unwrap();
    let probe = &active.reading.probe;
    let selection = probe
        .select_range(
            &probe.anchor(block.key, link.bytes.start),
            &probe.anchor(block.key, link.bytes.end),
        )
        .unwrap();
    app.selection = Some(selection.clone());
    app.save_highlight(None).unwrap();
    app.restore_position(&ReadingPosition {
        chapter: 0,
        page: 0,
        anchor: Some(selection.start.clone()),
    })
    .unwrap();
    let rect = app
        .active
        .as_ref()
        .unwrap()
        .reading
        .highlight_rects(&selection)[0];
    let input = Input::Tap(
        (rect.x + rect.width / 2) as f32,
        (rect.y + rect.height / 2) as f32,
    );
    let Input::Tap(x, y) = input else {
        unreachable!()
    };
    assert!(app.active.as_ref().unwrap().reading.link_at(x, y).is_some());
    let origin = app.current_history_location().unwrap();
    app.input(input);
    assert!(app.saved_popup.is_none());
    assert!(
        app.footnote.is_some()
            || (app.current_history_location().as_ref() != Some(&origin)
                && app.back.contains(&origin))
    );
}

#[test]
fn multiple_boxes_hit_once_and_a_note_can_be_removed_without_removing_the_passage() {
    let (_fixture, mut app, font, _) = fixture(None, true);
    let active = app.fixed.as_mut().unwrap();
    let id = active.id;
    let layer = active.reading.page_text(1).unwrap();
    let word = &layer.words[0];
    let state = app.library.remember(&active.entry, id, &active.entry.title);
    for index in 0..6 {
        state
            .add_pdf_highlight(PdfHighlight {
                edited_text: None,
                updated_at: None,
                chapter_title: None,
                color: Default::default(),
                created_at: None,
                style: Default::default(),
                page: 1,
                bounds: vec![word.bounds, word.bounds],
                text: layer.text[word.bytes.clone()].into(),
                note: Some(format!("Observation {index}")),
                continuation: vec![],
            })
            .unwrap();
    }
    app.jump_fixed(1, FixedJump::regions(&[word.bounds]))
        .unwrap();
    let pos = app
        .fixed
        .as_ref()
        .unwrap()
        .reading
        .visible_rectangle(1, word.bounds)
        .unwrap()
        .center();
    app.input(Input::Tap(pos.x as f32, pos.y as f32));
    let mut canvas = Canvas::new(WIDTH, HEIGHT, &[font.display().to_string()]).unwrap();
    let _ = primitive_app::frame(&app, &mut canvas, false);
    assert_eq!(app.saved_popup.as_ref().unwrap().hits.len(), 6);
    app.input(Input::PageForward);
    let row = center(app.saved_layout().row(0));
    app.input(row);
    let p = app.saved_popup.as_ref().unwrap();
    assert!(p.view == View::Note(4));
    let action = center(app.saved_layout().button(1, 2));
    app.input(action);
    let remove = center(app.saved_layout().button(2, 4));
    app.input(remove);
    let confirm = center(app.saved_layout().button(1, 2));
    app.input(confirm);
    assert!(app.saved_popup.as_ref().unwrap().view == View::Actions(4));
    let marks = &app.library.state(id).unwrap().pdf_highlights;
    assert!(
        marks.len() == 6
            && marks[4].note.is_none()
            && marks[3].note.is_some()
            && marks[5].note.is_some()
    );
}

#[test]
fn an_annotated_pdf_link_in_a_custom_gesture_corner_still_follows_the_destination() {
    let fixture = Fixture::new();
    let path = fixture.root.join("Cove map.pdf");
    let content = "BT /F1 12 Tf 4 480 Td (Cove) Tj ET\n";
    let stream = format!(
        "<< /Length {} >>\nstream\n{content}endstream",
        content.len()
    );
    let original = crate::fixed::tests::pdf_objects(&[
        "<< /Type /Catalog /Pages 2 0 R >>",
        "<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >>",
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 380 500] /Annots [5 0 R] /Contents 6 0 R /Resources << /Font << /F1 7 0 R >> >> >>",
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 380 500] >>",
        "<< /Type /Annot /Subtype /Link /Rect [0 445 55 500] /Dest [4 0 R /Fit] >>",
        &stream,
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
    ]);
    std::fs::write(&path, original).unwrap();
    let mut app = Reader::open(
        &fixture.root,
        &fixture.state,
        vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")],
    )
    .unwrap();
    app.open_path(&path).unwrap();
    let fixed = app.fixed.as_ref().unwrap();
    let text = fixed.reading.page_text(0).unwrap();
    let word = &text.words[0];
    let point = fixed
        .reading
        .visible_rectangle(0, word.bounds)
        .unwrap()
        .center();
    assert!(
        fixed
            .reading
            .link_at(point.x as f32, point.y as f32)
            .is_some()
    );
    app.library
        .remember(&fixed.entry, fixed.id, &fixed.entry.title)
        .add_pdf_highlight(PdfHighlight {
            edited_text: None,
            updated_at: None,
            chapter_title: None,
            color: Default::default(),
            created_at: None,
            style: Default::default(),
            page: 0,
            bounds: vec![word.bounds],
            text: text.text[word.bytes.clone()].into(),
            note: None,
            continuation: vec![],
        })
        .unwrap();
    app.gestures
        .set(Gesture::TapTopLeft, Binding::Contents)
        .unwrap();
    let hit = Input::Tap(point.x as f32, point.y as f32);
    assert!(app.assigned_gesture(hit, None).is_some());
    assert_eq!(app.screen, Screen::FixedContents);
    app.show(Screen::Fixed);
    app.input(hit);
    assert!(app.screen == Screen::Fixed && app.saved_popup.is_none());
    assert_eq!(app.fixed.as_ref().unwrap().reading.page(), 1);
    app.activate(Action::ReturnToLocation).unwrap();
    assert_eq!(app.fixed.as_ref().unwrap().reading.page(), 0);
}

#[test]
fn selection_viewport_pdf_notes_hit_the_painted_marker_and_restore_the_reading_page() {
    use crate::app::selection_popup::SelectionAction;
    use crate::app::selection_viewport_tests::{adopt, capture, key, press, tap};
    use primitive_ui::Key;

    let fixture = Fixture::new();
    let file = fixture.root.join("Harbor Survey.pdf");
    let content = "BT /F1 24 Tf 52 358 Td (Harbor Survey) Tj /F1 16 Tf 0 -44 Td (The tide reached the outer jetty at 15:30.) Tj 0 -29 Td (Clear weather let us observe the moored boats.) Tj ET";
    fs::write(&file, crate::fixed::tests::pdf_objects(&[
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        "<< /Type /Pages /Count 1 /Kids [3 0 R] >>".to_owned(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 622 430] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>".to_owned(),
        format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len()),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_owned(),
    ])).unwrap();
    let fonts = [
        crate::test_fixture("fonts/NotoSans-Regular.ttf"),
        crate::test_fixture("fonts/NotoSans-Bold.ttf"),
    ];
    let mut app = Reader::open(&fixture.root, &fixture.state, fonts.to_vec()).unwrap();
    app.open_path(&file).unwrap();
    app.controls.dictionary_on_single_word = Some(false);
    app.controls.note_marker = NoteMarker::Sidemark;
    let mut canvas = adopt(&mut app, ReadingViewport::LANDSCAPE, 2);
    let original = app.current_history_location();
    let reading = &app.fixed.as_ref().unwrap().reading;
    let text = reading.page_text(0).unwrap();
    let word = text
        .words
        .iter()
        .find(|word| &text.text[word.bytes.clone()] == "tide")
        .unwrap();
    let word_bounds = word.bounds;
    let point = reading.visible_rectangle(0, word_bounds).unwrap().center();
    assert_eq!(
        app.input(Input::LongTap(point.x as f32, point.y as f32)),
        Change::Partial
    );
    assert_eq!(app.pdf_selection.as_ref().unwrap().text(), "tide");
    let note = app.selection_button(SelectionAction::Note);
    press(&app, &mut canvas, note, false);
    tap(&mut app, note);
    for ch in "tidal mark".chars() {
        let rect = key(
            &app,
            if ch == ' ' { Key::Space } else { Key::Char(ch) },
            "Save",
        );
        tap(&mut app, rect);
    }
    let save = key(&app, Key::Go, "Save");
    assert!(save.x > WIDTH as i32);
    tap(&mut app, save);
    assert_eq!(app.screen, Screen::Fixed);

    let reading = &app.fixed.as_ref().unwrap().reading;
    let area = reading.annotation_rectangle(0, word_bounds).unwrap();
    let rect = crate::selection::HighlightRect {
        x: area.x0.floor() as i32,
        y: area.y0.floor() as i32,
        width: area.width().ceil() as i32,
        height: area.height().ceil() as i32,
    };
    let width = app.reading_viewport().dimensions().0;
    let margin = crate::note_marker::margin(width, 0, 0, NoteMarker::Sidemark, true);
    let marker =
        crate::note_marker::bounds(rect, NoteMarker::Sidemark, margin, true, width).unwrap();
    assert!(marker.x > WIDTH as i32);
    tap(
        &mut app,
        Rect::new(marker.x, marker.y, marker.width, marker.height),
    );
    assert!(app.saved_popup.as_ref().unwrap().view == View::Note(0));
    assert_eq!(app.mark_text(0), Some(("tide", Some("tidal mark"))));
    assert!(
        app.saved_layout().rect.h <= 400,
        "brief notes leave room for the page"
    );
    let close = app.saved_layout().close();
    assert!(close.right() > WIDTH as i32);
    app.controls.night_pages = true;
    press(&app, &mut canvas, close, true);
    capture(&app, &mut canvas, "landscape-saved-note-dark.png", true);

    let edit = app.saved_layout().button(0, 2);
    tap(&mut app, edit);
    assert_eq!(app.screen, Screen::EditNote);
    let back = app.reading_editor_back();
    tap(&mut app, back);
    assert!(app.saved_popup_over_book());
    tap(&mut app, close);
    assert!(app.saved_popup.is_none());
    assert_eq!(app.current_history_location(), original);
}

#[test]
fn note_editor_paste_inserts_the_highlighted_text_like_koreader() {
    let (_fixture, mut app, _, _) = fixture(None, false);
    save_tide_highlight(&mut app);
    app.clipboard_text = None;
    app.highlight_index = 0;
    app.activate(Action::EditNote).unwrap();
    assert_eq!(app.screen, Screen::EditNote);
    assert_eq!(app.editor.string(), "Keep this note");
    // KOReader's Paste inserts the highlight's own text.
    assert!(app.can_paste_text());
    app.paste_text();
    assert_eq!(app.editor.string(), "Keep this noteThe first step");
    // A copied text still takes precedence.
    app.clipboard_text = Some(" copied".into());
    app.paste_text();
    assert_eq!(app.editor.string(), "Keep this noteThe first step copied");
}

#[test]
fn saved_highlight_more_button_reopens_the_full_selection_menu_like_koreader() {
    let (_fixture, mut app, _, _) = fixture(None, false);
    let (selection, _) = save_tide_highlight(&mut app);
    open_saved_highlight_actions(&mut app, &selection, false);
    assert!(matches!(
        app.saved_popup.as_ref().unwrap().view,
        View::Actions(0)
    ));
    let more = app.saved_layout().more_action();
    app.input(center(more));
    assert!(app.saved_popup.is_none());
    assert_eq!(
        app.selection
            .as_ref()
            .map(|selection| selection.text.as_str()),
        Some("The first step")
    );
}

#[test]
fn markdown_and_html_notes_show_formatted_with_a_plain_text_switch_like_koreader() {
    let (_fixture, mut app, _font, _) = fixture(None, false);
    let (selection, id) = save_tide_highlight(&mut app);
    app.library.state_mut(id).unwrap().highlights[0].note =
        Some("# Plan\n\n* **first** step".into());
    app.show(Screen::Book);
    let chapter = app
        .active
        .as_ref()
        .unwrap()
        .reading
        .probe
        .chapter_index(&selection.start.chapter)
        .unwrap();
    app.restore_position(&ReadingPosition {
        chapter,
        page: 0,
        anchor: Some(selection.start.clone()),
    })
    .unwrap();
    let rect = app
        .active
        .as_ref()
        .unwrap()
        .reading
        .highlight_rects(&selection)[0];
    app.input(Input::Tap(
        (rect.x + rect.width / 2) as f32,
        (rect.y + rect.height / 2) as f32,
    ));
    let popup = app.saved_popup.as_ref().unwrap();
    assert!(matches!(popup.view, View::Note(0)));
    assert!(!popup.plain);
    let formatted = crate::note_format::formatted_text("# Plan\n\n* **first** step").unwrap();
    assert!(!formatted.contains("**"));
    // Edit, Plain text, Actions.
    assert_eq!(
        app.input(center(app.saved_layout().button(1, 3))),
        Change::Partial
    );
    assert!(app.saved_popup.as_ref().unwrap().plain);
    assert_eq!(
        app.input(center(app.saved_layout().button(1, 3))),
        Change::Partial
    );
    assert!(!app.saved_popup.as_ref().unwrap().plain);
    app.input(center(app.saved_layout().button(2, 3)));
    assert!(matches!(
        app.saved_popup.as_ref().unwrap().view,
        View::Actions(0)
    ));
}

#[test]
fn saved_highlight_details_button_opens_the_mark_details_like_koreader() {
    let (_fixture, mut app, _, _) = fixture(None, false);
    let (selection, _) = save_tide_highlight(&mut app);
    open_saved_highlight_actions(&mut app, &selection, false);
    let layout = app.saved_layout();
    let (style, details, more) = (
        layout.style_action(),
        layout.details_action(),
        layout.more_action(),
    );
    assert!(style.right() < details.x && details.right() < more.x);
    app.input(center(details));
    assert!(app.saved_popup.is_none());
    assert_eq!(app.screen, Screen::Annotation);
    assert_eq!(app.highlight_index, 0);
}

#[test]
fn saved_pdf_highlight_more_button_reopens_the_selection_like_koreader() {
    let (_fixture, mut app, _, _) = fixture(None, true);
    let page = 1;
    let fixed = app.fixed.as_mut().unwrap();
    let id = fixed.id;
    let text = fixed.reading.page_text(page).unwrap();
    let word = text
        .words
        .iter()
        .find(|w| w.bounds.x1 - w.bounds.x0 > 0.007 && w.bounds.y1 - w.bounds.y0 > 0.004)
        .unwrap();
    let quote = text.text[word.bytes.clone()].to_owned();
    let bounds = vec![word.bounds];
    let state = app.library.remember(&fixed.entry, id, &fixed.entry.title);
    state
        .add_pdf_highlight(PdfHighlight {
            edited_text: None,
            updated_at: None,
            chapter_title: None,
            color: Default::default(),
            created_at: None,
            style: Default::default(),
            page,
            bounds: bounds.clone(),
            continuation: vec![],
            text: quote.clone(),
            note: None,
        })
        .unwrap();
    app.jump_fixed(page, FixedJump::regions(&bounds)).unwrap();
    let selection = app.saved_pdf_selection(0).expect("the mark is on screen");
    assert_eq!(selection.text(), quote);
    let point = app
        .fixed
        .as_ref()
        .unwrap()
        .reading
        .visible_rectangle(page, bounds[0])
        .unwrap()
        .center();
    app.input(Input::Tap(point.x as f32, point.y as f32));
    assert!(matches!(
        app.saved_popup.as_ref().map(|popup| popup.view),
        Some(View::Actions(0) | View::Note(0))
    ));
    if matches!(app.saved_popup.as_ref().unwrap().view, View::Note(0)) {
        app.input(center(app.saved_layout().button(1, 2)));
    }
    app.input(center(app.saved_layout().more_action()));
    assert!(app.saved_popup.is_none());
    assert_eq!(
        app.pdf_selection
            .as_ref()
            .map(|selection| selection.text().to_owned()),
        Some(quote)
    );
}
