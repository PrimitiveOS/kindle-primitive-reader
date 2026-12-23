//! Transient page preview over the current reading view.

use primitive_app::{App, Change, HEIGHT, PanPhase, TouchPan, WIDTH};
use primitive_ui::{Canvas, Icon, Input, Rect, TextStyle};

use super::bar_icons::{BOOKMARK, FIRST_PAGE, LAST_PAGE};
use super::chapter_navigation::Direction;
use super::{Action, HistoryLocation, Reader, ReadingPosition, Screen, fixed_page_label};
use crate::fixed_session::FixedJump;
use crate::reading_controls::SkimPosition;
use crate::session::{Reading, ReadingViewport};

const FLIP_STEPS: [usize; 8] = [0, 1, 2, 5, 10, 20, 50, 100];

fn proportional_flip_step(distance: f32, extent: f32) -> usize {
    if !distance.is_finite() || !extent.is_finite() || extent <= 0.0 || distance == 0.0 {
        return 0;
    }
    let portion = (distance.abs() / extent).clamp(0.0, 1.0);
    let step = (FLIP_STEPS.len() as f32 * portion).ceil() as usize;
    FLIP_STEPS[step.saturating_sub(1).min(FLIP_STEPS.len() - 1)]
}

pub(super) struct Layout {
    mirrored: bool,
    pub(super) panel: Rect,
    pub(super) track: Rect,
    previous_ten: Rect,
    previous: Rect,
    number: Rect,
    origin: Rect,
    next: Rect,
    next_ten: Rect,
    chapters: [Rect; 2],
    marks: [Rect; 3],
    pub(super) cancel: Rect,
    pub(super) commit: Rect,
    mark_mode: Option<Rect>,
}

#[cfg(test)]
mod placement_tests {
    use super::*;
    use crate::app::{
        Action,
        tests::{Fixture, capture_test_screen},
    };
    use std::time::Duration;

    fn tap(rect: Rect) -> Input {
        Input::Tap((rect.x + rect.w / 2) as f32, (rect.y + rect.h / 2) as f32)
    }

    fn hold(rect: Rect) -> Input {
        let Input::Tap(x, y) = tap(rect) else {
            unreachable!();
        };
        Input::LongTap(x, y)
    }

    fn twelve_page_pdf() -> Vec<u8> {
        let page_ids = (0..12).map(|index| 4 + index * 2).collect::<Vec<_>>();
        let kids = page_ids
            .iter()
            .map(|id| format!("{id} 0 R"))
            .collect::<Vec<_>>()
            .join(" ");
        let mut objects = vec![
            "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
            format!(
                "<< /Type /Pages /Count 12 /Kids [{kids}] /MediaBox [0 0 600 800] /Resources << /Font << /F1 3 0 R >> >> >>"
            ),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_owned(),
        ];
        for (index, page_id) in page_ids.into_iter().enumerate() {
            let content_id = page_id + 1;
            let content = format!(
                "BT /F1 36 Tf 50 700 Td (Scanned page {:02}) Tj ET",
                index + 1
            );
            objects.push(format!(
                "<< /Type /Page /Parent 2 0 R /Contents {content_id} 0 R >>"
            ));
            objects.push(format!(
                "<< /Length {} >>\nstream\n{}\nendstream",
                content.len(),
                content
            ));
        }
        crate::fixed::tests::pdf_objects(&objects)
    }

    #[test]
    fn proportional_flip_steps_match_koreaders_distance_ladder() {
        for (distance, expected) in [
            (1.0, 0),
            (125.0, 0),
            (126.0, 1),
            (250.0, 1),
            (251.0, 2),
            (500.0, 5),
            (875.0, 50),
            (1000.0, 100),
            (1400.0, 100),
        ] {
            assert_eq!(proportional_flip_step(distance, 1000.0), expected);
        }
        assert_eq!(proportional_flip_step(f32::NAN, 1000.0), 0);
        assert_eq!(proportional_flip_step(20.0, 0.0), 0);
    }

    #[test]
    fn proportional_skimming_shows_whole_fixed_pages_and_cancel_restores_origin_and_zoom() {
        let fixture = Fixture::new();
        let pdf = fixture.root.join("Twelve page scan.pdf");
        std::fs::write(&pdf, twelve_page_pdf()).unwrap();
        let fonts = vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")];
        let mut app = Reader::open(&fixture.root, &fixture.state, fonts.clone()).unwrap();
        app.open_path(&pdf).unwrap();
        let fixed = app.fixed.as_mut().unwrap();
        assert!(fixed.reading.set_zoom(4).unwrap());
        let zoom = fixed.reading.preferences().zoom;
        let origin = app.current_position().unwrap();

        app.activate(Action::Skim).unwrap();
        let horizontal = Input::Swipe {
            dx: -(WIDTH as f32 * 0.26),
            dy: 0.0,
            start_y: 100.0,
        };
        assert_eq!(app.swipe(horizontal, 100.0), Change::Partial);
        assert_eq!(app.current_position().unwrap().page, 2);
        // KOReader's skim mode shows the whole page (onEnterSkimMode).
        assert_eq!(app.fixed.as_ref().unwrap().reading.preferences().zoom, 0);
        capture_test_screen(
            &app,
            &fonts,
            "READER_SKIM_PROPORTIONAL_FIXED_SCREENSHOT",
            false,
        );

        let vertical = Input::Swipe {
            dx: 0.0,
            dy: -(HEIGHT as f32 * 0.25),
            start_y: 100.0,
        };
        assert_eq!(app.swipe(vertical, 100.0), Change::Partial);
        assert_eq!(app.current_position().unwrap().page, 5);
        // KOReader's skim mode shows the whole page (onEnterSkimMode).
        assert_eq!(app.fixed.as_ref().unwrap().reading.preferences().zoom, 0);
        assert!(app.back.is_empty());

        let cancel = app.skim_layout().cancel;
        assert_eq!(app.input(tap(cancel)), Change::Partial);
        assert_eq!(app.current_position().unwrap(), origin);
        assert_eq!(app.fixed.as_ref().unwrap().reading.preferences().zoom, zoom);
    }

    #[test]
    fn skim_progress_track_previews_during_pan_and_cancel_restores_its_start() {
        let fixture = Fixture::new();
        let pdf = fixture.root.join("Twelve page scan.pdf");
        std::fs::write(&pdf, twelve_page_pdf()).unwrap();
        let fonts = vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")];
        let mut app = Reader::open(&fixture.root, &fixture.state, fonts.clone()).unwrap();
        app.open_path(&pdf).unwrap();
        app.fixed.as_mut().unwrap().reading.set_zoom(4).unwrap();
        let zoom = app.fixed.as_ref().unwrap().reading.preferences().zoom;
        let origin = app.current_position().unwrap();
        app.activate(Action::Skim).unwrap();

        let track = app.skim_layout().track;
        let start = (
            track.x as f32 + track.w as f32 * 0.2,
            track.y as f32 + track.h as f32 / 2.0,
        );
        let pan = |fraction, phase| TouchPan {
            start,
            end: (track.x as f32 + track.w as f32 * fraction, start.1),
            elapsed: Duration::from_millis(80),
            phase,
        };

        assert_eq!(app.touch_pan(pan(0.65, PanPhase::Move)), Change::Partial);
        assert_eq!(app.current_position().unwrap().page, 7);
        // The whole page while skimming; the reader's zoom returns on cancel.
        assert_eq!(app.fixed.as_ref().unwrap().reading.preferences().zoom, 0);
        assert_eq!(app.screen, Screen::Skim);
        capture_test_screen(&app, &fonts, "READER_SKIM_LIVE_PAN_SCREENSHOT", false);

        assert_eq!(app.touch_pan(pan(0.85, PanPhase::Move)), Change::Partial);
        assert_eq!(app.current_position().unwrap().page, 9);
        assert_eq!(app.touch_pan(pan(0.85, PanPhase::Cancel)), Change::Partial);
        assert_eq!(app.current_position().unwrap(), origin);
        // Still in Skim, so still the whole page; closing Skim restores the zoom.
        assert_eq!(app.screen, Screen::Skim);
        assert_eq!(app.fixed.as_ref().unwrap().reading.preferences().zoom, 0);
        let cancel = app.skim_layout().cancel;
        assert_eq!(app.input(tap(cancel)), Change::Partial);
        assert_eq!(app.fixed.as_ref().unwrap().reading.preferences().zoom, zoom);
        assert!(app.back.is_empty());
    }

    #[test]
    fn page_flipping_previews_live_commits_on_release_and_restores_on_cancel() {
        let fixture = Fixture::new();
        let pdf = fixture.root.join("Twelve page flip scan.pdf");
        std::fs::write(&pdf, twelve_page_pdf()).unwrap();
        let mut app = fixture.app();
        app.open_path(&pdf).unwrap();
        // Enter flipping as the reader does, so the page takes its flipping view.
        app.activate(Action::TogglePageFlipping).unwrap();
        let origin = app.current_position().unwrap();
        let start = (700.0, 600.0);
        let pan = |end_x, phase| TouchPan {
            start,
            end: (end_x, start.1),
            elapsed: Duration::from_millis(200),
            phase,
        };

        assert_eq!(app.touch_pan(pan(170.0, PanPhase::Move)), Change::Partial);
        assert_eq!(app.screen, Screen::Skim);
        assert_eq!(app.current_position().unwrap().page, 5);

        assert_eq!(app.touch_pan(pan(170.0, PanPhase::Cancel)), Change::Partial);
        assert_eq!(app.screen, Screen::Fixed);
        assert_eq!(app.current_position().unwrap(), origin);
        assert!(app.back.is_empty());

        assert_eq!(app.touch_pan(pan(170.0, PanPhase::Move)), Change::Partial);
        assert_eq!(app.screen, Screen::Skim);
        assert_eq!(
            app.touch_pan(pan(170.0, PanPhase::Release)),
            Change::Partial
        );
        assert_eq!(app.screen, Screen::Fixed);
        assert_eq!(app.current_position().unwrap().page, 5);
        assert_eq!(
            app.back.last().map(|location| location.position.clone()),
            Some(origin)
        );

        drop(app);
        let mut swipe_app = fixture.app();
        swipe_app.open_path(&pdf).unwrap();
        swipe_app.activate(Action::TogglePageFlipping).unwrap();
        let swipe_origin = swipe_app.current_position().unwrap();
        assert_eq!(
            swipe_app.swipe(
                Input::Swipe {
                    dx: 0.0,
                    dy: -(HEIGHT as f32 * 0.5),
                    start_y: HEIGHT as f32 * 0.5,
                },
                700.0,
            ),
            Change::Partial
        );
        assert_eq!(swipe_app.screen, Screen::Fixed);
        assert_eq!(swipe_app.current_position().unwrap().page, 6);
        assert_eq!(
            swipe_app
                .back
                .last()
                .map(|location| location.position.clone()),
            Some(swipe_origin)
        );
    }

    #[test]
    fn page_flipping_pans_zoomed_fixed_pages_and_cancel_restores_the_saved_view() {
        let fixture = Fixture::new();
        let pdf = fixture.root.join("Twelve page zoomed flip scan.pdf");
        std::fs::write(&pdf, twelve_page_pdf()).unwrap();
        let mut app = fixture.app();
        app.open_path(&pdf).unwrap();
        app.controls.page_flipping = true;
        app.fixed.as_mut().unwrap().reading.set_zoom(4).unwrap();
        let origin_page = app.current_position().unwrap().page;
        let origin_view = app.fixed.as_ref().unwrap().reading.preferences();
        assert!(app.fixed.as_ref().unwrap().reading.page_flip_uses_pan());
        let start = (700.0, 600.0);
        let pan = |end, phase| TouchPan {
            start,
            end,
            elapsed: Duration::from_millis(120),
            phase,
        };

        assert_eq!(
            app.touch_pan(pan((790.0, 640.0), PanPhase::Move)),
            Change::Partial
        );
        assert_eq!(app.screen, Screen::Fixed);
        assert_eq!(app.current_position().unwrap().page, origin_page);
        let preview = app.fixed.as_ref().unwrap().reading.preferences();
        assert!(
            preview.offset_x != origin_view.offset_x || preview.offset_y != origin_view.offset_y
        );
        assert_eq!(
            app.touch_pan(pan((790.0, 640.0), PanPhase::Cancel)),
            Change::Partial
        );
        assert_eq!(app.current_position().unwrap().page, origin_page);
        assert_eq!(
            app.fixed.as_ref().unwrap().reading.preferences(),
            origin_view
        );

        assert_eq!(
            app.touch_pan(pan((790.0, 640.0), PanPhase::Move)),
            Change::Partial
        );
        assert_eq!(
            app.touch_pan(pan((790.0, 640.0), PanPhase::Release)),
            Change::Partial
        );
        assert_eq!(app.current_position().unwrap().page, origin_page);
        assert_ne!(
            app.fixed.as_ref().unwrap().reading.preferences(),
            origin_view
        );

        let mut swipe_app = fixture.app();
        swipe_app.open_path(&pdf).unwrap();
        swipe_app.controls.page_flipping = true;
        swipe_app
            .fixed
            .as_mut()
            .unwrap()
            .reading
            .set_zoom(4)
            .unwrap();
        let swipe_origin_page = swipe_app.current_position().unwrap().page;
        let swipe_origin_view = swipe_app.fixed.as_ref().unwrap().reading.preferences();
        assert_eq!(
            swipe_app.swipe(
                Input::Swipe {
                    dx: 90.0,
                    dy: 40.0,
                    start_y: 600.0,
                },
                700.0,
            ),
            Change::Partial
        );
        assert_eq!(
            swipe_app.current_position().unwrap().page,
            swipe_origin_page
        );
        assert_ne!(
            swipe_app.fixed.as_ref().unwrap().reading.preferences(),
            swipe_origin_view
        );

        let mut axis_app = fixture.app();
        axis_app.open_path(&pdf).unwrap();
        axis_app.controls.page_flipping = true;
        axis_app.fixed.as_mut().unwrap().reading.fit(true).unwrap();
        assert!(
            axis_app
                .fixed
                .as_ref()
                .unwrap()
                .reading
                .page_flip_uses_pan()
        );
        assert!(
            !axis_app
                .fixed
                .as_ref()
                .unwrap()
                .reading
                .swipe_pans(100.0, 0.0)
        );
        assert_eq!(
            axis_app.swipe(
                Input::Swipe {
                    dx: 100.0,
                    dy: 0.0,
                    start_y: 600.0,
                },
                700.0,
            ),
            Change::None
        );
        assert_eq!(axis_app.current_position().unwrap().page, 0);
    }

    #[test]
    fn page_flipping_vertical_drag_uses_book_proportion_and_restores_on_cancel() {
        let fixture = Fixture::new();
        let pdf = fixture.root.join("Twelve page vertical flip scan.pdf");
        std::fs::write(&pdf, twelve_page_pdf()).unwrap();
        let mut app = fixture.app();
        app.open_path(&pdf).unwrap();
        // Enter flipping as the reader does, so the page takes its flipping view.
        app.activate(Action::TogglePageFlipping).unwrap();
        let origin = app.current_position().unwrap();
        let start = (700.0, (HEIGHT / 2) as f32);
        let pan = |end_y, phase| TouchPan {
            start,
            end: (start.0, end_y),
            elapsed: Duration::from_millis(200),
            phase,
        };
        let end_y = start.1 - HEIGHT as f32 * 0.5;

        assert_eq!(app.touch_pan(pan(end_y, PanPhase::Move)), Change::Partial);
        assert_eq!(app.screen, Screen::Skim);
        assert_eq!(app.current_position().unwrap().page, 6);
        assert_eq!(app.touch_pan(pan(end_y, PanPhase::Cancel)), Change::Partial);
        assert_eq!(app.screen, Screen::Fixed);
        assert_eq!(app.current_position().unwrap(), origin);

        assert_eq!(app.touch_pan(pan(end_y, PanPhase::Move)), Change::Partial);
        assert_eq!(
            app.touch_pan(pan(end_y, PanPhase::Release)),
            Change::Partial
        );
        assert_eq!(app.screen, Screen::Fixed);
        assert_eq!(app.current_position().unwrap().page, 6);
        assert_eq!(
            app.back.last().map(|location| location.position.clone()),
            Some(origin)
        );
    }

    #[test]
    fn page_flipping_vertical_drag_previews_reflow_progress_and_restores_source_anchor() {
        let fixture = Fixture::new();
        std::fs::copy(crate::test_fixture("long-chapter.epub"), &fixture.book).unwrap();
        let fonts = vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")];
        let mut app = Reader::open(&fixture.root, &fixture.state, fonts).unwrap();
        app.open_path(&fixture.book).unwrap();
        app.controls.page_flipping = true;
        let origin = app.current_history_location().unwrap();
        let start = (700.0, (HEIGHT / 2) as f32);
        let pan = |end_y, phase| TouchPan {
            start,
            end: (start.0, end_y),
            elapsed: Duration::from_millis(200),
            phase,
        };
        let end_y = start.1 - HEIGHT as f32 * 0.5;

        assert_eq!(app.touch_pan(pan(end_y, PanPhase::Move)), Change::Partial);
        assert_eq!(app.screen, Screen::Skim);
        assert_ne!(app.current_history_location().as_ref(), Some(&origin));
        assert_eq!(app.touch_pan(pan(end_y, PanPhase::Cancel)), Change::Partial);
        assert_eq!(app.screen, Screen::Book);
        assert_eq!(app.current_history_location().as_ref(), Some(&origin));
        assert!(app.back.is_empty());
    }

    #[test]
    fn continuous_reflow_offset_survives_flip_cancel_and_back_forward_navigation() {
        let fixture = Fixture::new();
        std::fs::copy(crate::test_fixture("long-chapter.epub"), &fixture.book).unwrap();
        let fonts = vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")];
        let mut app = Reader::open(&fixture.root, &fixture.state, fonts).unwrap();
        app.open_path(&fixture.book).unwrap();
        app.activate(Action::ReadingMode(true)).unwrap();
        app.active
            .as_mut()
            .unwrap()
            .reading
            .drag_scroll(720.0)
            .unwrap();
        let origin = app.current_history_location().unwrap();
        let scroll_top = origin.reflow_scroll_top.unwrap();
        assert!(scroll_top > 0.0);
        app.controls.page_flipping = true;

        let start = (700.0, (HEIGHT / 2) as f32);
        let pan = |phase| TouchPan {
            start,
            end: (start.0, start.1 - HEIGHT as f32 * 0.45),
            elapsed: Duration::from_millis(200),
            phase,
        };

        assert_eq!(app.touch_pan(pan(PanPhase::Move)), Change::Partial);
        assert_eq!(app.screen, Screen::Skim);
        assert_ne!(app.current_history_location().as_ref(), Some(&origin));
        assert_eq!(app.touch_pan(pan(PanPhase::Cancel)), Change::Partial);
        assert_eq!(app.screen, Screen::Book);
        assert_eq!(app.current_history_location().as_ref(), Some(&origin));
        assert_eq!(
            app.active.as_ref().unwrap().reading.scroll_history_top(),
            Some(scroll_top)
        );
        assert!(app.back.is_empty());

        app.push_history(origin.clone());
        app.active
            .as_mut()
            .unwrap()
            .reading
            .drag_scroll(360.0)
            .unwrap();
        let later = app.current_history_location().unwrap();
        assert_ne!(later.reflow_scroll_top, Some(scroll_top));
        app.previous_location().unwrap();
        assert_eq!(app.current_history_location().as_ref(), Some(&origin));
        app.next_location().unwrap();
        assert_eq!(app.current_history_location().as_ref(), Some(&later));
    }

    #[test]
    fn skim_reflow_progress_pan_updates_live_and_restores_its_source_anchor() {
        let fixture = Fixture::new();
        std::fs::copy(crate::test_fixture("long-chapter.epub"), &fixture.book).unwrap();
        let fonts = vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")];
        let mut app = Reader::open(&fixture.root, &fixture.state, fonts).unwrap();
        app.open_path(&fixture.book).unwrap();
        let origin = app.current_position().unwrap();
        app.activate(Action::Skim).unwrap();

        let track = app.skim_layout().track;
        let start = (
            track.x as f32 + track.w as f32 * 0.1,
            track.y as f32 + track.h as f32 / 2.0,
        );
        let pan = |fraction, phase| TouchPan {
            start,
            end: (track.x as f32 + track.w as f32 * fraction, start.1),
            elapsed: Duration::from_millis(80),
            phase,
        };

        assert_eq!(app.touch_pan(pan(0.75, PanPhase::Move)), Change::Partial);
        assert_ne!(app.current_position().unwrap(), origin);
        assert_eq!(app.screen, Screen::Skim);
        assert_eq!(app.touch_pan(pan(0.75, PanPhase::Cancel)), Change::Partial);
        assert_eq!(app.current_position().unwrap(), origin);
        assert!(app.back.is_empty());
    }

    #[test]
    fn skim_chapters_and_boundaries_keep_the_opening_location_until_accepted() {
        let fixture = Fixture::new();
        std::fs::copy(crate::test_fixture("many-chapters.epub"), &fixture.book).unwrap();
        let fonts = vec![
            crate::test_fixture("fonts/NotoSans-Regular.ttf"),
            crate::test_fixture("fonts/NotoSans-Bold.ttf"),
        ];
        let mut app = Reader::open(&fixture.root, &fixture.state, fonts.clone()).unwrap();
        app.open_path(&fixture.book).unwrap();
        let origin = app.current_history_location().unwrap();
        app.activate(Action::Skim).unwrap();
        let layout = app.skim_layout();
        for position in [
            SkimPosition::Top,
            SkimPosition::Center,
            SkimPosition::Bottom,
        ] {
            app.controls.skim_position = position;
            let capture = match position {
                SkimPosition::Top => "READER_SKIM_SHORTCUTS_TOP",
                SkimPosition::Center => "READER_SKIM_SHORTCUTS_CENTER",
                SkimPosition::Bottom => "READER_SKIM_SHORTCUTS_BOTTOM",
            };
            capture_test_screen(&app, &fonts, capture, position == SkimPosition::Bottom);
        }
        app.controls.skim_position = SkimPosition::Center;

        assert_eq!(app.input(tap(layout.chapters[1])), Change::Partial);
        assert_eq!(app.screen, Screen::Skim);
        assert_eq!(app.current_position().unwrap().chapter, 1);
        assert_eq!(app.input(tap(layout.chapters[0])), Change::Partial);
        assert_eq!(app.current_history_location().as_ref(), Some(&origin));
        assert_eq!(app.input(hold(layout.chapters[1])), Change::Partial);
        let reading = &app.active.as_ref().unwrap().reading;
        assert_eq!(reading.chapter + 1, reading.probe.chapter_count());
        assert_eq!(reading.page + 1, reading.probe.page_count());
        assert_eq!(app.input(hold(layout.number)), Change::Partial);
        assert_eq!(app.current_history_location().as_ref(), Some(&origin));
        assert!(app.back.is_empty());
        assert_eq!(app.input(Input::Tap(8.0, 440.0)), Change::Partial);
        assert_eq!(app.screen, Screen::Book);
        assert_eq!(app.current_history_location().as_ref(), Some(&origin));
    }

    #[test]
    fn skim_marks_preview_a_pdf_highlight_and_page_bookmark() {
        let fixture = Fixture::new();
        let pdf = fixture.root.join("Tilted Scan.pdf");
        std::fs::copy(crate::test_fixture("tilted-scan.pdf"), &pdf).unwrap();
        let mut app = fixture.app();
        app.open_path(&pdf).unwrap();
        app.add_bookmark().unwrap();
        let origin = app.current_history_location().unwrap();
        let book = app.open_book_id().unwrap();
        app.library
            .state_mut(book)
            .unwrap()
            .pdf_highlights
            .push(crate::library::PdfHighlight {
                updated_at: None,
                chapter_title: None,
                created_at: None,
                style: Default::default(),
                color: Default::default(),
                page: 1,
                bounds: vec![crate::fixed_text::PdfTextRect {
                    x0: 0.1,
                    y0: 0.1,
                    x1: 0.4,
                    y1: 0.2,
                }],
                text: "Scan note".into(),
                edited_text: None,
                note: Some("A reference for this page".into()),
                continuation: Vec::new(),
            });
        app.activate(Action::Skim).unwrap();
        let layout = app.skim_layout();
        assert_eq!(app.input(tap(layout.marks[2])), Change::Partial);
        // Mark search runs on a worker; apply its result before checking the page.
        super::super::page_bookmark_navigation::settle_page_bookmark_search(&mut app);
        assert_eq!(app.current_position().unwrap().page, 1);
        assert!(!app.page_is_bookmarked());
        assert_eq!(app.input(tap(layout.marks[1])), Change::Partial);
        assert!(app.page_is_bookmarked());
        assert_eq!(app.screen, Screen::Skim);
        assert_eq!(app.input(tap(layout.marks[1])), Change::Partial);
        assert!(!app.page_is_bookmarked());
        assert_eq!(app.input(hold(layout.marks[0])), Change::Partial);
        super::super::page_bookmark_navigation::settle_page_bookmark_search(&mut app);
        // Inside Skim the view is the whole page; the place is the same.
        assert_eq!(
            app.current_history_location()
                .map(|location| location.position),
            Some(origin.position.clone())
        );
        assert_eq!(app.input(hold(layout.marks[2])), Change::Partial);
        super::super::page_bookmark_navigation::settle_page_bookmark_search(&mut app);
        assert_eq!(app.current_position().unwrap().page, 1);
        assert!(app.back.is_empty());
        assert_eq!(app.input(hold(layout.marks[1])), Change::Partial);
        assert_eq!(app.screen, Screen::FixedBookmarks);
        assert_eq!(app.back, [origin]);
    }

    #[test]
    fn skim_mark_browsing_restores_the_reflow_origin_without_adding_history() {
        let fixture = Fixture::new();
        let fonts = vec![
            crate::test_fixture("fonts/NotoSans-Regular.ttf"),
            crate::test_fixture("fonts/NotoSans-Bold.ttf"),
        ];
        let mut app = Reader::open(&fixture.root, &fixture.state, fonts.clone()).unwrap();
        app.open_path(&fixture.book).unwrap();
        let first = app.current_position().unwrap();
        app.add_bookmark().unwrap();
        app.activate(Action::LastPage).unwrap();
        let origin = app.current_history_location().unwrap();
        assert_ne!(origin.position, first);
        app.add_bookmark().unwrap();
        let history = app.back.clone();

        app.activate(Action::Skim).unwrap();
        let layout = app.skim_layout();
        let mark_mode = layout.mark_mode.expect("reflow Skim exposes mark browsing");
        assert_eq!(
            app.input(tap(mark_mode)),
            Change::Partial,
            "enter mark browsing"
        );
        capture_test_screen(&app, &fonts, "READER_SKIM_REFLOW_MARKS", false);
        assert_eq!(app.input(Input::PageBack), Change::Partial);
        super::super::page_bookmark_navigation::settle_page_bookmark_search(&mut app);
        assert_eq!(app.current_position(), Some(first));
        assert_eq!(app.back, history);

        assert_eq!(app.input(tap(mark_mode)), Change::Partial);
        assert_eq!(app.current_history_location(), Some(origin));
        assert_eq!(app.back, history);
    }

    #[test]
    fn skim_mark_browsing_restores_the_fixed_page_origin_without_adding_history() {
        let fixture = Fixture::new();
        let pdf = fixture.root.join("Twelve page bookmark scan.pdf");
        std::fs::write(&pdf, twelve_page_pdf()).unwrap();
        let mut app = fixture.app();
        app.open_path(&pdf).unwrap();

        app.add_bookmark().unwrap();
        app.fixed.as_mut().unwrap().reading.jump(5).unwrap();
        app.add_bookmark().unwrap();
        let origin = app.current_history_location().unwrap();
        let history = app.back.clone();

        app.activate(Action::Skim).unwrap();
        let layout = app.skim_layout();
        let mark_mode = layout
            .mark_mode
            .expect("fixed-page Skim exposes mark browsing");
        assert_eq!(app.input(tap(mark_mode)), Change::Partial);
        assert_eq!(app.input(Input::PageBack), Change::Partial);
        super::super::page_bookmark_navigation::settle_page_bookmark_search(&mut app);
        assert_eq!(app.current_position().unwrap().page, 0);
        assert_eq!(app.back, history);

        assert_eq!(app.input(Input::PageForward), Change::Partial);
        super::super::page_bookmark_navigation::settle_page_bookmark_search(&mut app);
        assert_eq!(app.current_position().unwrap().page, 5);
        assert_eq!(app.back, history);

        assert_eq!(app.input(tap(mark_mode)), Change::Partial);
        // Inside Skim the view is the whole page; the place is the same.
        assert_eq!(
            app.current_history_location()
                .map(|location| location.position),
            Some(origin.position)
        );
        assert_eq!(app.back, history);
    }

    #[test]
    fn skim_go_to_opens_the_existing_page_editor_and_saves_one_preview_origin() {
        let fixture = Fixture::new();
        let mut app = fixture.app();
        app.open_path(&fixture.book).unwrap();
        let origin = app.current_history_location().unwrap();
        app.activate(Action::Skim).unwrap();
        let layout = app.skim_layout();
        assert_eq!(app.input(tap(layout.chapters[1])), Change::Partial);
        assert!(app.back.is_empty());
        assert_eq!(app.input(tap(layout.number)), Change::Partial);
        assert_eq!(app.screen, Screen::GoToPage);
        assert_eq!(app.back, [origin]);
        app.editor.text = "1:1".chars().collect();
        app.jump_reflow_number().unwrap();
        assert_eq!(app.current_position().unwrap().chapter, 0);
    }

    #[test]
    fn skim_shortcut_press_changes_only_the_selected_button_in_each_theme() {
        let fixture = Fixture::new();
        let fonts = vec![
            crate::test_fixture("fonts/NotoSans-Regular.ttf"),
            crate::test_fixture("fonts/NotoSans-Bold.ttf"),
        ];
        let mut app = Reader::open(&fixture.root, &fixture.state, fonts.clone()).unwrap();
        app.open_path(&fixture.book).unwrap();
        app.activate(Action::Skim).unwrap();
        let layout = app.skim_layout();
        let paths: Vec<_> = fonts
            .iter()
            .map(|font| font.display().to_string())
            .collect();
        let mut canvas = Canvas::new(WIDTH, HEIGHT, &paths).unwrap();
        for dark in [false, true] {
            let normal = primitive_app::frame(&app, &mut canvas, dark);
            for button in layout
                .chapters
                .into_iter()
                .chain(layout.marks)
                .chain([layout.number])
            {
                let Input::Tap(x, y) = tap(button) else {
                    unreachable!();
                };
                assert!(canvas.press_at(x, y));
                let pressed = primitive_app::frame(&app, &mut canvas, dark);
                assert_ne!(normal, pressed);
                for (index, (a, b)) in normal.iter().zip(&pressed).enumerate() {
                    if a != b {
                        assert!(button.contains(
                            (index as u32 % WIDTH) as f32,
                            (index as u32 / WIDTH) as f32,
                        ));
                    }
                }
                canvas.clear_press();
            }
        }
    }

    #[test]
    fn skim_ten_page_buttons_preview_in_both_directions_without_recording_jumps() {
        let fixture = Fixture::new();
        let epub = fixture.root.join("Long chapter.epub");
        std::fs::copy(crate::test_fixture("long-chapter.epub"), &epub).unwrap();
        let mut app = fixture.app();
        app.open_path(&epub).unwrap();
        let initial = app.current_history_location().unwrap();
        assert!(app.active.as_ref().unwrap().reading.probe.page_count() > 10);

        app.activate(Action::Skim).unwrap();
        let layout = app.skim_layout();
        assert_eq!(app.input(tap(layout.next_ten)), Change::Partial);
        let settle = |app: &mut Reader| {
            for _ in 0..12 {
                if !app.active.as_ref().unwrap().reading.is_turning() {
                    return;
                }
                let deadline = app.deadline().unwrap();
                app.tick(deadline + std::time::Duration::from_secs(1));
            }
            assert!(!app.active.as_ref().unwrap().reading.is_turning());
        };
        settle(&mut app);
        assert_eq!(app.active.as_ref().unwrap().reading.page, 10);
        assert!(app.back.is_empty());
        assert_eq!(app.input(tap(layout.previous_ten)), Change::Partial);
        settle(&mut app);
        assert_eq!(app.current_history_location().as_ref(), Some(&initial));
        assert_eq!(app.input(tap(layout.cancel)), Change::Partial);
        assert!(app.back.is_empty());

        let pdf = fixture.root.join("Tilted scan.pdf");
        std::fs::copy(crate::test_fixture("tilted-scan.pdf"), &pdf).unwrap();
        app.open_path(&pdf).unwrap();
        app.activate(Action::Skim).unwrap();
        assert_eq!(app.input(tap(layout.next_ten)), Change::Partial);
        assert_eq!(app.current_history_location().unwrap().position.page, 1);
        assert_eq!(app.input(tap(layout.previous_ten)), Change::Partial);
        assert_eq!(app.current_history_location().unwrap().position.page, 0);
        assert!(app.back.is_empty());
    }

    #[test]
    fn skim_placement_persists_and_keeps_progress_and_actions_in_the_drawn_panel() {
        let fixture = Fixture::new();
        let pdf = fixture.root.join("Tilted Scan.pdf");
        std::fs::copy(crate::test_fixture("tilted-scan.pdf"), &pdf).unwrap();
        let fonts = vec![
            crate::test_fixture("fonts/NotoSans-Regular.ttf"),
            crate::test_fixture("fonts/NotoSans-Bold.ttf"),
        ];
        let mut app = Reader::open(&fixture.root, &fixture.state, fonts.clone()).unwrap();
        assert_eq!(app.controls.skim_position, SkimPosition::Center);
        app.open_path(&pdf).unwrap();
        let opening = app.current_history_location().unwrap();

        for (index, position, capture) in [
            (2, SkimPosition::Top, "READER_SKIM_TOP"),
            (3, SkimPosition::Center, "READER_SKIM_CENTER"),
            (4, SkimPosition::Bottom, "READER_SKIM_BOTTOM"),
        ] {
            app.show(Screen::NavigationSettings);
            assert_eq!(
                app.input(tap(app.list_geometry().row(index))),
                Change::Partial
            );
            assert_eq!(app.controls.skim_position, position);
            app.activate(Action::Skim).unwrap();
            let layout = app.skim_layout();
            match position {
                SkimPosition::Top => assert_eq!(layout.panel.y, 32),
                SkimPosition::Center => {
                    assert_eq!(2 * layout.panel.y + layout.panel.h, HEIGHT as i32)
                }
                SkimPosition::Bottom => assert_eq!(layout.panel.bottom(), HEIGHT as i32 - 76),
            }
            assert!(layout.track.bottom() < layout.origin.y);
            capture_test_screen(&app, &fonts, capture, false);
            let track_y = (layout.track.y + layout.track.h / 2) as f32;
            let from_x = (layout.track.x + 40) as f32;
            let swipe = Input::Swipe {
                dx: layout.track.w as f32,
                dy: 0.0,
                start_y: track_y,
            };
            assert_eq!(app.swipe(swipe, from_x), Change::Partial);
            assert_eq!(app.current_history_location().unwrap().position.page, 1);
            assert_eq!(app.input(tap(layout.origin)), Change::Partial);
            // Inside Skim the view is the whole page; the place is the same.
            assert_eq!(
                app.current_history_location()
                    .map(|location| location.position),
                Some(opening.position.clone())
            );
            assert_eq!(app.input(tap(layout.cancel)), Change::Partial);
            assert_eq!(app.screen, Screen::Fixed);
            assert!(app.back.is_empty());
        }

        let app = Reader::open(&fixture.root, &fixture.state, fonts).unwrap();
        assert_eq!(app.controls.skim_position, SkimPosition::Bottom);
    }
}

impl Layout {
    fn new(position: SkimPosition, viewport: ReadingViewport, mirrored: bool) -> Self {
        let (width, screen_height) = viewport.dimensions();
        let width = width as i32;
        let screen_height = screen_height as i32;
        let (height, track, shortcuts, preview, actions) = match position {
            SkimPosition::Center => (478, 196, 84, 258, 378),
            SkimPosition::Top | SkimPosition::Bottom => (446, 73, 125, 233, 347),
        };
        let top = match position {
            SkimPosition::Top => 32,
            SkimPosition::Center => (screen_height - height) / 2,
            SkimPosition::Bottom => screen_height - height - 76,
        };
        let button_stride = (width - 144) / 5;
        let action_base = 48;
        let action_stride = (width - 2 * action_base) / 4;
        let place = |rect: Rect| {
            if mirrored {
                Rect::new(width - rect.right(), rect.y, rect.w, rect.h)
            } else {
                rect
            }
        };
        let button = |row, index| {
            place(Rect::new(
                80 + button_stride * index,
                top + row,
                button_stride - 16,
                100,
            ))
        };
        let action = |index| {
            place(Rect::new(
                action_base + action_stride * index,
                top + actions,
                action_stride - 12,
                96,
            ))
        };
        Self {
            mirrored,
            panel: Rect::new(40, top, width - 80, height),
            track: Rect::new(92, top + track, width - 184, 42),
            previous_ten: button(preview, 0),
            previous: button(preview, 1),
            number: button(preview, 2),
            next: button(preview, 3),
            next_ten: button(preview, 4),
            chapters: [button(shortcuts, 0), button(shortcuts, 4)],
            marks: [
                button(shortcuts, 1),
                button(shortcuts, 2),
                button(shortcuts, 3),
            ],
            cancel: action(0),
            origin: action(1),
            mark_mode: Some(action(2)),
            commit: action(3),
        }
    }

    fn fraction(&self, x: f32) -> f64 {
        let fraction = f64::from(((x - self.track.x as f32) / self.track.w as f32).clamp(0.0, 1.0));
        if self.mirrored {
            1.0 - fraction
        } else {
            fraction
        }
    }
}

/// KOReader's skim view: page fit, page turns, no crop or zoom.
fn whole_page(view: crate::library::FixedPreferences) -> crate::library::FixedPreferences {
    crate::library::FixedPreferences {
        zoom: 0,
        manual_zoom: false,
        precise_scale: None,
        tile_zoom: None,
        content_fit: None,
        width_fit: false,
        height_fit: false,
        continuous: false,
        crop: None,
        offset_x: 0.0,
        offset_y: 0.0,
        ..view
    }
}

pub(super) struct Session {
    origin: HistoryLocation,
    origin_fraction: f64,
    commit_when_idle: bool,
    cancel_when_idle: bool,
    mark_mode_origin: Option<HistoryLocation>,
    pan_origin: Option<HistoryLocation>,
    flip_pan: Option<FlipPan>,
    /// KOReader's skim mode shows a fixed document's whole page and restores
    /// the reader's view when Skim closes (`ReaderPaging:onEnterSkimMode`).
    fixed_view: Option<crate::library::FixedPreferences>,
}

#[derive(Clone, Copy)]
struct FlipPan {
    start_x: f32,
    start_y: f32,
    vertical: bool,
    applied_steps: isize,
}

impl Reader {
    pub(super) fn skim_layout(&self) -> Layout {
        Layout::new(
            self.controls.skim_position,
            self.reading_viewport(),
            self.document_dialogs_mirrored(),
        )
    }

    /// Put back the fixed-page view that Skim replaced with the whole page.
    pub(super) fn restore_skim_view(&mut self, session: &Session) -> crate::Result<()> {
        if let (Some(view), Some(fixed)) = (session.fixed_view, &mut self.fixed) {
            let page = fixed.reading.page();
            fixed.reading.restore_view_at(page, view)?;
        }
        Ok(())
    }

    pub(super) fn start_skim(&mut self) -> crate::Result<()> {
        if self.active.is_none() && self.fixed.is_none() {
            return Err("Open a document before skimming".into());
        }
        let origin = self
            .current_history_location()
            .ok_or("Open a document before skimming")?;
        let fixed_view = match &mut self.fixed {
            Some(fixed) => {
                let view = fixed.reading.preferences();
                let page = fixed.reading.page();
                fixed.reading.restore_view_at(page, whole_page(view))?;
                Some(view)
            }
            None => None,
        };
        self.skim = Some(Session {
            origin,
            origin_fraction: self.skim_progress(),
            commit_when_idle: false,
            cancel_when_idle: false,
            mark_mode_origin: None,
            pan_origin: None,
            flip_pan: None,
            fixed_view,
        });
        self.selection = None;
        self.pdf_selection = None;
        self.search_result = None;
        self.result_selection = None;
        self.pdf_result_regions.clear();
        self.show(Screen::Skim);
        Ok(())
    }

    pub(super) fn toggle_bookmark_flipping(&mut self) -> crate::Result<()> {
        if let Some((book, origin, page_flipping_was_active)) =
            self.bookmark_flipping_origin.clone()
            && self.open_book_id() == Some(book)
        {
            if page_flipping_was_active {
                self.go_to_location(&origin)?;
                self.bookmark_flipping_origin = None;
                self.notice = None;
                self.record_position();
            } else {
                self.set_page_flipping(false)?;
            }
            return Ok(());
        }
        if self.bookmark_flipping_origin.is_some() {
            self.set_page_flipping(false)?;
        }
        let book = self
            .open_book_id()
            .ok_or("Open a document before browsing bookmarks")?;
        let origin = self
            .current_history_location()
            .ok_or("Open a document before browsing bookmarks")?;
        let page_flipping_was_active = self.controls.page_flipping;
        self.enter_page_flipping()?;
        self.bookmark_flipping_origin = Some((book, origin, page_flipping_was_active));
        self.notice = None;
        Ok(())
    }

    pub(super) fn bookmark_flip(&mut self, next: bool) -> Change {
        let direction = if next {
            Direction::Next
        } else {
            Direction::Previous
        };
        // KOReader's bookmark flipping and bookmark dispatcher actions walk the
        // full annotation stream, including highlights.
        match self.start_adjacent_mark_search(direction, true, false) {
            Ok(()) => Change::Partial,
            Err(error) => self.report(error),
        }
    }

    fn skim_origin(&self) -> Option<HistoryLocation> {
        self.skim.as_ref().map(|skim| skim.origin.clone())
    }

    fn skim_restore_origin(&mut self) -> crate::Result<()> {
        let origin = self.skim_origin().ok_or("Skim is not open")?;
        self.skim_apply_location(&origin)?;
        if let Some(skim) = &mut self.skim {
            skim.commit_when_idle = false;
            skim.cancel_when_idle = false;
        }
        Ok(())
    }

    fn skim_apply_location(&mut self, target: &HistoryLocation) -> crate::Result<()> {
        if let Some(fixed) = &mut self.fixed {
            let scan_target = target.scan_point.map(FixedJump::LinkPoint);
            fixed.reading.jump_to(
                target
                    .position
                    .page
                    .min(fixed.reading.count().saturating_sub(1)),
                scan_target.as_ref(),
            )?;
        } else {
            let reading = &mut self.active.as_mut().ok_or("Open a book first")?.reading;
            if let Some(scroll_top) = target.reflow_scroll_top {
                *reading = Reading::restore_with_scroll_top(
                    reading.config.clone(),
                    target.position.chapter,
                    target.position.page,
                    target.position.anchor.as_ref(),
                    Some(scroll_top),
                )?;
            } else if let Some(anchor) = &target.position.anchor {
                reading.jump_to_anchor(target.position.chapter, anchor)?;
            } else {
                reading.go_to_page(target.position.chapter, target.position.page)?;
            }
        }
        self.selection = None;
        self.pdf_selection = None;
        self.result_selection = None;
        self.search_result = None;
        self.pdf_result_regions.clear();
        self.notice = None;
        Ok(())
    }

    fn skim_close(&mut self, commit: bool) -> crate::Result<()> {
        // Cancel returns to the origin, so queued turns toward a discarded place are dropped.
        if !commit && let Some(active) = &mut self.active {
            active.reading.pause_turns();
        }
        if self.skim_turn_pending() {
            if let Some(skim) = &mut self.skim {
                skim.commit_when_idle = commit;
                skim.cancel_when_idle = !commit;
            }
            return Ok(());
        }
        let session = self.skim.take().ok_or("Skim is not open")?;
        if commit {
            if self.current_history_location().as_ref() != Some(&session.origin) {
                self.push_history(session.origin.clone());
            }
        } else {
            self.skim_apply_location(&session.origin)?;
        }
        self.restore_skim_view(&session)?;
        self.show(if self.fixed.is_some() {
            Screen::Fixed
        } else {
            Screen::Book
        });
        self.record_position();
        Ok(())
    }

    fn skim_turn_pending(&self) -> bool {
        self.active
            .as_ref()
            .is_some_and(|book| book.reading.is_turning())
            || self
                .fixed
                .as_ref()
                .is_some_and(|book| book.reading.is_turning())
    }

    fn skim_progress(&self) -> f64 {
        if let Some(fixed) = &self.fixed {
            let denominator = fixed.reading.count().saturating_sub(1).max(1);
            return fixed.reading.page() as f64 / denominator as f64;
        }
        let Some(reading) = self.active.as_ref().map(|book| &book.reading) else {
            return 0.0;
        };
        let weights = reading.progress_weights();
        let total = weights.last().copied().unwrap_or(0);
        if total == 0 || reading.chapter + 1 >= weights.len() {
            let chapters = reading.probe.chapter_count().saturating_sub(1).max(1);
            return reading.chapter as f64 / chapters as f64;
        }
        let chapter_start = weights[reading.chapter];
        let chapter_span = weights[reading.chapter + 1].saturating_sub(chapter_start);
        let (page, count) = reading.visible_progress_pages(reading.page);
        let pages = count.saturating_sub(1).max(1);
        let within = page as f64 / pages as f64;
        ((chapter_start as f64 + chapter_span as f64 * within) / total as f64).clamp(0.0, 1.0)
    }

    fn skim_label(&self) -> String {
        let language = self.controls.interface_language;
        if let Some(fixed) = &self.fixed {
            format!(
                "{} {} {}",
                fixed_page_label(&fixed.reading, fixed.reading.page()),
                language.skim_text("of"),
                fixed.reading.count(),
            )
        } else if let Some(active) = &self.active {
            let title = self
                .active_alternative_chapter_title()
                .unwrap_or(&active.reading.probe.chapter_label);
            let (page, count) = self.alternative_chapter_progress().map_or_else(
                || (active.reading.page + 1, active.reading.probe.page_count()),
                |chapter| (chapter.page, chapter.pages),
            );
            if title.is_empty() {
                format!(
                    "{} {page} {} {count}",
                    language.skim_text("Page"),
                    language.skim_text("of")
                )
            } else {
                format!(
                    "{title} · {} {page} {} {count}",
                    language.skim_text("Page"),
                    language.skim_text("of")
                )
            }
        } else {
            language.skim_text("No open document").into()
        }
    }

    pub(super) fn draw_skim(&self, canvas: &mut Canvas) {
        if self
            .skim
            .as_ref()
            .is_some_and(|skim| skim.flip_pan.is_some())
        {
            self.draw_flip_preview(canvas);
            return;
        }
        let language = self.controls.interface_language;
        let progress = self.skim_progress();
        let layout = self.skim_layout();
        let panel = layout.panel;
        let track = layout.track;
        canvas.popup(panel);
        let mark_mode = self
            .skim
            .as_ref()
            .is_some_and(|skim| skim.mark_mode_origin.is_some());
        let title = format!(
            "{}  ·  {}",
            language.skim_text(if mark_mode { "Mark browsing" } else { "Skim" }),
            self.skim_label()
        );
        canvas.text(
            Rect::new(panel.x + 28, panel.y + 20, panel.w - 56, 46),
            self.notice.as_deref().unwrap_or(&title),
            TextStyle::new(34).bold(),
        );
        canvas.panel(track, 8, 2, 224);
        let track_width = track.w.saturating_sub(18);
        let filled = (progress * track_width as f64).round() as i32;
        let at = |offset| {
            if layout.mirrored {
                track_width - offset
            } else {
                offset
            }
        };
        if filled > 0 {
            let x = if layout.mirrored { at(filled) } else { 0 };
            canvas.fill(Rect::new(track.x + 9 + x, track.y + 17, filled, 8), 0);
        }
        let mut previous = 0;
        let mut draw_marker = |fraction: f64| {
            let x = (fraction * track_width as f64).round() as i32;
            if x > previous + 2 && x < track_width - 2 {
                canvas.fill(
                    Rect::new(
                        track.x + 8 + at(x) + i32::from(!layout.mirrored),
                        track.y + 11,
                        2,
                        20,
                    ),
                    0,
                );
                previous = x;
            }
        };
        if let Some(markers) =
            self.alternative_book_marker_fractions(super::progress_markers::MarkerTrack::Skim)
        {
            markers.into_iter().for_each(draw_marker);
        } else if let Some(markers) =
            self.publisher_book_marker_fractions(super::progress_markers::MarkerTrack::Skim)
        {
            markers.into_iter().for_each(draw_marker);
        } else if let Some(markers) = self.whole_book_marker_pages(false) {
            let last_page = markers.count.saturating_sub(1).max(1);
            for page in markers.starts {
                draw_marker(page as f64 / last_page as f64);
            }
        }
        if let Some(skim) = &self.skim {
            let origin = (skim.origin_fraction * f64::from(track.w - 18)).round() as i32;
            canvas.fill(Rect::new(track.x + at(origin) + 7, track.y + 5, 4, 32), 0);
        }
        let marker = track.x + 9 + at(filled) - 8;
        canvas.panel(Rect::new(marker, track.y + 7, 18, track.h - 14), 8, 1, 0);
        skim_icon_button(
            canvas,
            layout.chapters[0],
            if layout.mirrored {
                LAST_PAGE
            } else {
                FIRST_PAGE
            },
            language.skim_text("Chapter back"),
            false,
        );
        skim_icon_button(
            canvas,
            layout.marks[0],
            if layout.mirrored {
                MARK_FORWARD
            } else {
                MARK_BACK
            },
            language.skim_text("Mark back"),
            false,
        );
        let marked = self.page_is_bookmarked();
        skim_icon_button(
            canvas,
            layout.marks[1],
            BOOKMARK,
            language.skim_text(if marked { "Saved" } else { "Save page" }),
            marked,
        );
        skim_icon_button(
            canvas,
            layout.marks[2],
            if layout.mirrored {
                MARK_BACK
            } else {
                MARK_FORWARD
            },
            language.skim_text("Mark next"),
            false,
        );
        skim_icon_button(
            canvas,
            layout.chapters[1],
            if layout.mirrored {
                FIRST_PAGE
            } else {
                LAST_PAGE
            },
            language.skim_text("Chapter next"),
            false,
        );
        canvas.button(layout.previous_ten, "-10", false, false);
        canvas.button(
            layout.previous,
            if layout.mirrored {
                language.skim_text("Previous  ›")
            } else {
                language.skim_text("‹  Previous")
            },
            false,
            false,
        );
        canvas.button(layout.number, language.skim_text("Go to"), false, false);
        canvas.button(
            layout.next,
            if layout.mirrored {
                language.skim_text("‹  Next")
            } else {
                language.skim_text("Next  ›")
            },
            false,
            false,
        );
        canvas.button(layout.next_ten, "+10", false, false);
        canvas.button(layout.cancel, language.skim_text("Cancel"), false, false);
        canvas.button(layout.origin, language.skim_text("Origin"), false, false);
        if let Some(button) = layout.mark_mode {
            let active = self
                .skim
                .as_ref()
                .is_some_and(|skim| skim.mark_mode_origin.is_some());
            canvas.button(button, language.skim_text("Marks"), active, false);
        }
        let waiting = self.skim.as_ref().is_some_and(|skim| skim.commit_when_idle);
        canvas.button(
            layout.commit,
            language.skim_text(if waiting { "Waiting…" } else { "Read here" }),
            true,
            false,
        );
    }

    fn draw_flip_preview(&self, canvas: &mut Canvas) {
        let viewport = self.reading_viewport();
        let (width, _) = viewport.dimensions();
        let page_height = viewport.page_height() as i32;
        let panel_width = (width as i32 - 128).max(240);
        let panel = Rect::new(
            (width as i32 - panel_width) / 2,
            page_height - 134,
            panel_width,
            112,
        );
        canvas.popup(panel);
        let waiting = self
            .skim
            .as_ref()
            .is_some_and(|skim| skim.commit_when_idle || skim.cancel_when_idle);
        let heading = if waiting {
            format!(
                "{} · {}",
                self.controls.interface_language.skim_text("Page preview"),
                self.skim_label()
            )
        } else {
            self.skim_label()
        };
        canvas.text(
            Rect::new(panel.x + 20, panel.y + 9, panel.w - 40, 40),
            &heading,
            TextStyle::new(28).bold().center(),
        );
        let track = Rect::new(panel.x + 28, panel.y + 66, panel.w - 56, 18);
        canvas.panel(track, 8, 2, 224);
        let progress = self.skim_progress().clamp(0.0, 1.0);
        let inner = (track.w - 16).max(1);
        let filled = (progress * f64::from(inner)).round() as i32;
        if filled > 0 {
            canvas.fill(Rect::new(track.x + 8, track.y + 6, filled, 6), 0);
        }
        let marker_x = track.x + 8 + filled - 5;
        canvas.panel(Rect::new(marker_x, track.y + 2, 10, 14), 4, 1, 0);
    }

    fn skim_chapter(&mut self, direction: Direction, boundary: bool) -> Change {
        if boundary {
            return self.skim_preview_progress(if direction == Direction::Previous {
                0.0
            } else {
                1.0
            });
        }
        let before = self.current_position();
        match self.jump_chapter(direction) {
            Ok(()) => self.skim_finish_shortcut(before),
            Err(error) => self.report(error),
        }
    }

    fn skim_mark(&mut self, direction: Direction, boundary: bool) -> Change {
        if self.skim_turn_pending() {
            return self.report("Wait for the page to finish turning");
        }
        match self.start_skim_mark_search(direction, boundary) {
            Ok(()) => Change::Partial,
            Err(error) => self.report(error),
        }
    }

    pub(super) fn skim_finish_shortcut(&mut self, before: Option<ReadingPosition>) -> Change {
        if self.current_position() == before {
            return Change::Partial;
        }
        if let Some(skim) = &mut self.skim {
            skim.commit_when_idle = false;
        }
        self.finish_skim_movement(before)
    }

    fn skim_open_screen(&mut self, screen: Screen) -> Change {
        if self.skim_turn_pending() {
            return self.report("Wait for the page to finish turning");
        }
        match self
            .skim_close(true)
            .and_then(|()| self.activate(Action::Show(screen)))
        {
            Ok(()) => Change::Partial,
            Err(error) => self.report(error),
        }
    }

    fn skim_preview_progress(&mut self, fraction: f64) -> Change {
        if let Some(skim) = &mut self.skim {
            skim.commit_when_idle = false;
        }
        let before = self.current_position();
        let result = if let Some(active) = &mut self.active {
            active.reading.jump_progress(fraction.clamp(0.0, 1.0))
        } else if let Some(fixed) = &mut self.fixed {
            let page = (fraction.clamp(0.0, 1.0) * fixed.reading.count().saturating_sub(1) as f64)
                .round() as usize;
            fixed.reading.jump(page).map(|()| ())
        } else {
            return Change::None;
        };
        match result {
            Ok(()) => self.finish_skim_movement(before),
            Err(error) => self.report(error),
        }
    }

    fn skim_step(&mut self, input: Input) -> Change {
        if let Some(skim) = &mut self.skim {
            skim.commit_when_idle = false;
        }
        let before = self.current_position();
        if let Some(active) = &mut self.active {
            let change = active.reading.input(input);
            active.reading.take_end_attempt();
            if change == Change::None {
                return if active.reading.is_turning() {
                    Change::Partial
                } else {
                    Change::None
                };
            }
        } else if let Some(fixed) = &mut self.fixed {
            let changed = match fixed.reading.input_with_status(input, false) {
                Ok(changed) => changed,
                Err(error) => return self.report(error),
            };
            fixed.reading.take_end_attempt();
            if !changed {
                return if fixed.reading.is_turning() {
                    Change::Partial
                } else {
                    Change::None
                };
            }
        } else {
            return Change::None;
        }
        self.finish_skim_movement(before)
    }

    fn skim_step_ten(&mut self, direction: isize) -> Change {
        self.skim_step_by(direction, 10)
    }

    fn skim_step_by(&mut self, direction: isize, pages: usize) -> Change {
        if pages == 0 {
            return Change::None;
        }
        if let Some(skim) = &mut self.skim {
            skim.commit_when_idle = false;
        }
        let before = self.current_position();
        if let Some(active) = &mut self.active {
            let distance = pages.saturating_mul(10).min(i16::MAX as usize) as i16;
            let change = active
                .reading
                .automatic_turn(distance.saturating_mul(direction as i16));
            active.reading.take_end_attempt();
            if change == Change::None && !active.reading.is_turning() {
                return Change::None;
            }
        } else if let Some(fixed) = &mut self.fixed {
            let start = fixed.reading.page();
            let mut target = start;
            for _ in 0..pages {
                let Some(page) = fixed.reading.next_reading_page(target, direction) else {
                    break;
                };
                target = page;
            }
            if target == start {
                return Change::None;
            }
            if let Err(error) = fixed.reading.jump(target) {
                return self.report(error);
            }
        } else {
            return Change::None;
        }
        self.finish_skim_movement(before)
    }

    fn finish_skim_movement(&mut self, before: Option<ReadingPosition>) -> Change {
        self.notice = None;
        self.selection = None;
        self.pdf_selection = None;
        self.result_selection = None;
        self.search_result = None;
        self.pdf_result_regions.clear();
        self.reading_update(self.current_position() != before)
    }

    pub(super) fn skim_swipe(&mut self, input: Input, start_x: f32) -> Change {
        let Input::Swipe { dx, dy, start_y } = input else {
            return Change::None;
        };
        let layout = self.skim_layout();
        if layout.track.contains(start_x, start_y) {
            return self.skim_preview_progress(layout.fraction(start_x + dx));
        }
        if dx.abs() > dy.abs() {
            let forward = (dx < 0.0) ^ layout.mirrored;
            if self
                .skim
                .as_ref()
                .is_some_and(|skim| skim.mark_mode_origin.is_some())
            {
                return self.skim_mark(
                    if forward {
                        Direction::Next
                    } else {
                        Direction::Previous
                    },
                    false,
                );
            }
            self.skim_step_by(
                if forward { 1 } else { -1 },
                proportional_flip_step(dx, WIDTH as f32),
            )
        } else if dy.abs() > dx.abs() {
            let distance = (dy.abs() / HEIGHT as f32).clamp(0.0, 1.0);
            let direction = if dy < 0.0 { 1.0 } else { -1.0 };
            self.skim_preview_progress(self.skim_progress() + f64::from(distance * direction))
        } else {
            Change::None
        }
    }

    /// Start the session-only page-flipping gesture with a live page preview.
    pub(super) fn begin_page_flip_touch_pan(&mut self, pan: TouchPan) -> Option<Change> {
        if !self.controls.page_flipping
            || self.touch_locked
            || !matches!(self.screen, Screen::Book | Screen::Fixed)
            || !self.reading_overlays_clear()
            || self.selection.is_some()
            || self.pdf_selection.is_some()
            || pan.phase != PanPhase::Move
        {
            return None;
        }
        if self
            .fixed
            .as_ref()
            .is_some_and(|fixed| fixed.reading.page_flip_uses_pan())
        {
            return None;
        }
        let (width, _) = self.reading_viewport().dimensions();
        let dx = pan.end.0 - pan.start.0;
        let dy = pan.end.1 - pan.start.1;
        let vertical = dy.abs() > dx.abs();
        let distance = if vertical { dy.abs() } else { dx.abs() };
        if !pan.start.0.is_finite()
            || !pan.start.1.is_finite()
            || !pan.end.0.is_finite()
            || !pan.end.1.is_finite()
            || pan.start.1 < 0.0
            || pan.start.1 >= self.reading_viewport().page_height() as f32
            || pan.start.0 < 0.0
            || pan.start.0 >= width as f32
            || distance < 64.0
        {
            return None;
        }
        if let Err(error) = self.start_skim() {
            return Some(self.report(error));
        }
        if let Some(skim) = &mut self.skim {
            skim.flip_pan = Some(FlipPan {
                start_x: pan.start.0,
                start_y: pan.start.1,
                vertical,
                applied_steps: 0,
            });
        }
        Some(self.update_flip_pan(pan.end.0, pan.end.1))
    }

    /// Handle input backends that report a completed swipe without live pan frames.
    pub(super) fn page_flip_swipe(&mut self, input: Input, start_x: f32) -> Option<Change> {
        if !self.controls.page_flipping
            || self.touch_locked
            || !matches!(self.screen, Screen::Book | Screen::Fixed)
            || !self.reading_overlays_clear()
        {
            return None;
        }
        if self
            .fixed
            .as_ref()
            .is_some_and(|fixed| fixed.reading.page_flip_uses_pan())
        {
            return None;
        }
        let Input::Swipe { dx, dy, start_y } = input else {
            return None;
        };
        let (width, _) = self.reading_viewport().dimensions();
        let vertical = dy.abs() > dx.abs();
        let distance = if vertical { dy.abs() } else { dx.abs() };
        if !start_x.is_finite()
            || !start_y.is_finite()
            || !dx.is_finite()
            || !dy.is_finite()
            || start_y < 0.0
            || start_y >= self.reading_viewport().page_height() as f32
            || start_x < 0.0
            || start_x >= width as f32
            || distance < 72.0
        {
            return None;
        }
        if let Err(error) = self.start_skim() {
            return Some(self.report(error));
        }
        if let Some(skim) = &mut self.skim {
            skim.flip_pan = Some(FlipPan {
                start_x,
                start_y,
                vertical,
                applied_steps: 0,
            });
        }
        self.update_flip_pan(start_x + dx, start_y + dy);
        Some(match self.skim_close(true) {
            Ok(()) => Change::Partial,
            Err(error) => self.report(error),
        })
    }

    fn update_flip_pan(&mut self, x: f32, y: f32) -> Change {
        let Some(flip) = self.skim.as_ref().and_then(|skim| skim.flip_pan) else {
            return Change::None;
        };
        let target = if flip.vertical {
            let (_, height) = self.reading_viewport().dimensions();
            let dy = y - flip.start_y;
            if self.fixed.is_some() {
                let count = self.fixed.as_ref().map_or(0, |book| book.reading.count());
                let units =
                    (count as f32 * (dy.abs() / height as f32).clamp(0.0, 1.0)).floor() as isize;
                if dy < 0.0 { units } else { -units }
            } else {
                let origin = self
                    .skim
                    .as_ref()
                    .map_or_else(|| self.skim_progress(), |skim| skim.origin_fraction);
                return self.skim_preview_progress(origin - f64::from(dy / height as f32));
            }
        } else {
            let (width, _) = self.reading_viewport().dimensions();
            let dx = x - flip.start_x;
            let units = proportional_flip_step(dx, width as f32) as isize;
            let forward = (dx < 0.0) ^ self.document_dialogs_mirrored();
            if forward { units } else { -units }
        };
        let delta = target - flip.applied_steps;
        let change = if delta == 0 {
            Change::Partial
        } else {
            self.skim_step_by(delta.signum(), delta.unsigned_abs())
        };
        if let Some(flip) = self.skim.as_mut().and_then(|skim| skim.flip_pan.as_mut()) {
            flip.applied_steps = target;
        }
        change
    }

    fn flip_touch_pan(&mut self, pan: TouchPan) -> Change {
        match pan.phase {
            PanPhase::Move => self.update_flip_pan(pan.end.0, pan.end.1),
            PanPhase::Release => {
                self.update_flip_pan(pan.end.0, pan.end.1);
                match self.skim_close(true) {
                    Ok(()) => Change::Partial,
                    Err(error) => self.report(error),
                }
            }
            PanPhase::Cancel => match self.skim_close(false) {
                Ok(()) => Change::Partial,
                Err(error) => self.report(error),
            },
        }
    }

    pub(super) fn skim_touch_pan(&mut self, pan: TouchPan) -> Change {
        if self.screen != Screen::Skim {
            return Change::None;
        }
        if self
            .skim
            .as_ref()
            .is_some_and(|skim| skim.flip_pan.is_some())
        {
            return self.flip_touch_pan(pan);
        }
        let track = self.skim_layout().track;
        let on_track = track.contains(pan.start.0, pan.start.1);
        if !on_track {
            if pan.phase == PanPhase::Cancel {
                return Change::None;
            }
            if pan.phase == PanPhase::Release {
                return self.skim_swipe(pan.swipe(), pan.start.0);
            }
            return Change::None;
        }

        match pan.phase {
            PanPhase::Move => {
                if self
                    .skim
                    .as_ref()
                    .is_some_and(|skim| skim.pan_origin.is_none())
                {
                    let origin = self.current_history_location();
                    if let Some(skim) = &mut self.skim {
                        skim.pan_origin = origin;
                    }
                }
                self.skim_preview_progress(self.skim_layout().fraction(pan.end.0))
            }
            PanPhase::Release => {
                if let Some(skim) = &mut self.skim {
                    skim.pan_origin = None;
                }
                self.skim_preview_progress(self.skim_layout().fraction(pan.end.0))
            }
            PanPhase::Cancel => {
                let origin = self.skim.as_mut().and_then(|skim| skim.pan_origin.take());
                let Some(origin) = origin else {
                    return Change::None;
                };
                let before = self.current_position();
                match self.skim_apply_location(&origin) {
                    Ok(()) => self.finish_skim_movement(before),
                    Err(error) => self.report(error),
                }
            }
        }
    }

    pub(super) fn skim_input(&mut self, input: Input) -> Change {
        let layout = self.skim_layout();
        let mark_mode = self
            .skim
            .as_ref()
            .is_some_and(|skim| skim.mark_mode_origin.is_some());
        match input {
            Input::Tap(x, y) if self.reading_viewport().done().contains(x, y) => self.exit(),
            Input::PageForward if mark_mode => self.skim_mark(Direction::Next, false),
            Input::PageBack if mark_mode => self.skim_mark(Direction::Previous, false),
            Input::PageForward => self.skim_step(Input::PageForward),
            Input::PageBack => self.skim_step(Input::PageBack),
            Input::Tap(x, y)
                if layout
                    .mark_mode
                    .is_some_and(|button| button.inset(-2).contains(x, y)) =>
            {
                if self.skim_turn_pending() {
                    return self.report("Wait for the page to settle");
                }
                if mark_mode {
                    let Some(origin) = self
                        .skim
                        .as_ref()
                        .and_then(|skim| skim.mark_mode_origin.clone())
                    else {
                        return Change::None;
                    };
                    if let Err(error) = self.skim_apply_location(&origin) {
                        return self.report(error);
                    }
                    if let Some(skim) = &mut self.skim {
                        skim.mark_mode_origin = None;
                    }
                } else {
                    let Some(origin) = self.current_history_location() else {
                        return self.report("Open a document before skimming");
                    };
                    if let Some(skim) = &mut self.skim {
                        skim.mark_mode_origin = Some(origin);
                    }
                    self.notice = Some(
                        self.controls
                            .interface_language
                            .skim_text("Swipe or use page keys to browse marks")
                            .to_owned(),
                    );
                }
                Change::Partial
            }
            Input::Tap(x, y) | Input::LongTap(x, y) if layout.chapters[0].contains(x, y) => {
                self.skim_chapter(Direction::Previous, matches!(input, Input::LongTap(..)))
            }
            Input::Tap(x, y) | Input::LongTap(x, y) if layout.chapters[1].contains(x, y) => {
                self.skim_chapter(Direction::Next, matches!(input, Input::LongTap(..)))
            }
            Input::Tap(x, y) | Input::LongTap(x, y) if layout.marks[0].contains(x, y) => {
                self.skim_mark(Direction::Previous, matches!(input, Input::LongTap(..)))
            }
            Input::Tap(x, y) | Input::LongTap(x, y) if layout.marks[2].contains(x, y) => {
                self.skim_mark(Direction::Next, matches!(input, Input::LongTap(..)))
            }
            Input::Tap(x, y) if layout.marks[1].contains(x, y) => match self.toggle_bookmark() {
                Ok(()) => Change::Partial,
                Err(error) => self.report(error),
            },
            Input::LongTap(x, y) if layout.marks[1].contains(x, y) => {
                self.skim_open_screen(if self.fixed.is_some() {
                    Screen::FixedBookmarks
                } else {
                    Screen::Bookmarks
                })
            }
            Input::Tap(x, y) if layout.number.contains(x, y) => {
                self.skim_open_screen(Screen::GoToPage)
            }
            Input::LongTap(x, y) if layout.number.contains(x, y) => {
                match self.skim_restore_origin() {
                    Ok(()) => Change::Partial,
                    Err(error) => self.report(error),
                }
            }
            Input::Tap(x, y) if layout.track.contains(x, y) => {
                self.skim_preview_progress(layout.fraction(x))
            }
            Input::Tap(x, y) if layout.previous_ten.contains(x, y) => self.skim_step_ten(-1),
            Input::Tap(x, y) if layout.previous.contains(x, y) => self.skim_step(Input::PageBack),
            Input::Tap(x, y) if layout.next.contains(x, y) => self.skim_step(Input::PageForward),
            Input::Tap(x, y) if layout.next_ten.contains(x, y) => self.skim_step_ten(1),
            Input::Tap(x, y) if layout.origin.inset(-2).contains(x, y) => {
                match self.skim_restore_origin() {
                    Ok(()) => Change::Partial,
                    Err(error) => self.report(error),
                }
            }
            Input::Tap(x, y) if layout.cancel.inset(-2).contains(x, y) => {
                match self.skim_close(false) {
                    Ok(()) => Change::Partial,
                    Err(error) => self.report(error),
                }
            }
            Input::Tap(x, y) if layout.commit.inset(-2).contains(x, y) => {
                match self.skim_close(true) {
                    Ok(()) => Change::Partial,
                    Err(error) => self.report(error),
                }
            }
            Input::Tap(x, y) if !layout.panel.contains(x, y) => match self.skim_close(false) {
                Ok(()) => Change::Partial,
                Err(error) => self.report(error),
            },
            _ => Change::None,
        }
    }

    pub(super) fn skim_tick(&mut self, now: std::time::Instant) -> Change {
        let change = if let Some(active) = &mut self.active {
            let change = active.reading.tick(now);
            active.reading.take_end_attempt();
            change
        } else if let Some(fixed) = &mut self.fixed {
            match fixed.reading.tick(now) {
                Ok(changed) => {
                    fixed.reading.take_end_attempt();
                    if changed {
                        Change::Partial
                    } else {
                        Change::None
                    }
                }
                Err(error) => return self.report(error),
            }
        } else {
            return Change::None;
        };
        if change == Change::Partial {
            self.notice = None;
            self.selection = None;
            self.pdf_selection = None;
            self.result_selection = None;
            self.search_result = None;
            self.pdf_result_regions.clear();
        }
        let settle = self.skim.as_ref().and_then(|skim| {
            (!self.skim_turn_pending()).then_some((skim.commit_when_idle, skim.cancel_when_idle))
        });
        if let Some((commit, cancel)) = settle {
            if commit {
                return match self.skim_close(true) {
                    Ok(()) => Change::Partial,
                    Err(error) => self.report(error),
                };
            }
            if cancel {
                return match self.skim_close(false) {
                    Ok(()) => Change::Partial,
                    Err(error) => self.report(error),
                };
            }
        }
        if change == Change::Partial {
            self.reading_update(true)
        } else {
            Change::None
        }
    }
}

pub(super) const MARK_BACK: Icon = Icon {
    stroke: &["M13 5 H19 V19 L16 16 L13 19 Z", "M8 8 L4 12 L8 16"],
    fill: &[],
};

pub(super) const MARK_FORWARD: Icon = Icon {
    stroke: &["M5 5 H11 V19 L8 16 L5 19 Z", "M16 8 L20 12 L16 16"],
    fill: &[],
};

fn skim_icon_button(canvas: &mut Canvas, rect: Rect, icon: Icon, label: &str, active: bool) {
    let inverted = canvas.control_pressed(rect, false) != active;
    let (background, ink) = if inverted { (0, 255) } else { (255, 0) };
    canvas.panel(rect, 16, 2, background);
    canvas.icon(
        Rect::new(rect.x + (rect.w - 38) / 2, rect.y + 10, 38, 38),
        icon,
        ink,
    );
    canvas.text(
        Rect::new(rect.x + 4, rect.y + 56, rect.w - 8, 36),
        label,
        TextStyle::new(25).bold().center().ink(ink),
    );
}
