//! The option sheet grows upward. Tabs and shortcuts stay under the same finger.
use super::*;
use crate::app::interface_language::InterfaceLanguage;
use crate::app::selection_viewport_tests::{adopt, capture, press, tap};
use crate::app::tests::Fixture;
use crate::session::ReadingViewport;

fn check_targets(bars: &Bars, panel: BarPanel) {
    let [strip, sheet] = bars.bottom.as_slice() else {
        panic!("Expected a shortcut strip and a settings sheet for {panel:?}");
    };
    assert!(sheet.y >= 0, "{panel:?} clipped at {sheet:?}");
    assert_eq!(sheet.bottom(), strip.y);
    let card = bars.page_card.expect("document options should be grouped");
    assert!(sheet.y < card.y && card.bottom() < strip.y);
    for (rect, label) in &bars.row_labels {
        assert!(
            card.x <= rect.x
                && card.right() >= rect.right()
                && card.y <= rect.y
                && card.bottom() >= rect.bottom(),
            "{panel:?} label {label} outside {card:?}"
        );
    }
    for button in &bars.buttons {
        if let Target::BottomSection(section) = &button.target {
            assert_eq!(button.selected, *section == panel);
            assert!(button.rect.y > card.bottom());
        }
    }
    let mut targets = bars
        .buttons
        .iter()
        .map(|button| (button.rect, &button.label))
        .chain(bars.row_labels.iter().map(|(rect, label)| (*rect, label)))
        .collect::<Vec<_>>();
    let name = String::from("Size meter");
    if let Some(meter) = bars.font_meter.as_ref() {
        targets.push((meter.track, &name));
    }
    for (i, &(rect, label)) in targets.iter().enumerate() {
        assert!(
            rect.x >= 0
                && rect.y >= sheet.y
                && rect.right() <= bars.width
                && rect.bottom() <= strip.bottom()
                && rect.w >= MIN_TARGET
                && rect.h >= MIN_TARGET,
            "{panel:?} target {label}: {rect:?}"
        );
        for &(other, name) in &targets[..i] {
            assert!(
                rect.right() <= other.x
                    || other.right() <= rect.x
                    || rect.bottom() <= other.y
                    || other.bottom() <= rect.y,
                "{panel:?}: {label} {rect:?} overlaps {name} {other:?}"
            );
        }
    }
}

fn tabs(bars: &Bars) -> Vec<(BarPanel, Rect)> {
    bars.buttons
        .iter()
        .filter_map(|button| {
            let Target::BottomSection(panel) = &button.target else {
                return None;
            };
            assert!(matches!(button.visual, Visual::Shortcut(_)));
            assert!(!button.label.is_empty());
            assert_eq!(button.rect.bottom(), bars.bottom[0].y - 2);
            Some((*panel, button.rect))
        })
        .collect()
}

#[test]
fn sections_stay_anchored_when_tapped_in_book_and_fixed_layout_menus() {
    let fixture = Fixture::new();
    let pdf = fixture.root.join("Harbor.pdf");
    std::fs::write(&pdf, crate::fixed::tests::document()).unwrap();
    for (path, root) in [(&fixture.book, BarPanel::Text), (&pdf, BarPanel::View)] {
        let mut app = Reader::open(
            &fixture.root,
            &fixture.state,
            vec![
                crate::test_fixture("fonts/NotoSans-Regular.ttf"),
                crate::test_fixture("fonts/NotoSans-Bold.ttf"),
                crate::test_fixture("fonts/NotoSansArabic-Regular.ttf"),
            ],
        )
        .unwrap();
        app.open_path(path).unwrap();
        for viewport in [ReadingViewport::PORTRAIT, ReadingViewport::LANDSCAPE] {
            if viewport == ReadingViewport::LANDSCAPE {
                adopt(&mut app, viewport, 2);
            }
            for (large, language) in [
                (false, InterfaceLanguage::English),
                (true, InterfaceLanguage::Arabic),
            ] {
                app.controls.large_toolbar = large;
                app.controls.interface_language = language;
                app.open_menu_search_panel(root);
                let initial = app.reading_bars();
                let slots = tabs(&initial);
                assert_eq!(slots.len(), app.bottom_menu_sections(root).len());
                assert!(slots.len() >= 2);
                assert_eq!(slots[0].1.x > slots[1].1.x, language.is_rtl());
                for &(section, rect) in &slots {
                    tap(&mut app, rect);
                    assert_eq!(app.reading_panel, Some(section));
                    let bars = app.reading_bars();
                    assert_eq!(bars.bottom[0], initial.bottom[0]);
                    assert_eq!(tabs(&bars), slots);
                    check_targets(&bars, section);
                }
                if app.supports_scan_panel() {
                    app.open_menu_search_panel(BarPanel::Scan);
                    let scan = app.reading_bars();
                    assert!(tabs(&scan).is_empty());
                    check_targets(&scan, BarPanel::Scan);
                }
                app.show(app.surface_screen());
            }
        }
    }
}

#[test]
fn night_and_plain_text_controls_fit_together_in_short_landscape() {
    let fixture = Fixture::new();
    let text = fixture.root.join("Field notes.txt");
    std::fs::write(
        &text,
        "A quiet evening on the shore.\n\nA boat in the distance.",
    )
    .unwrap();
    let mut app = Reader::open(
        &fixture.root,
        &fixture.state,
        vec![
            crate::test_fixture("fonts/NotoSans-Regular.ttf"),
            crate::test_fixture("fonts/NotoSans-Bold.ttf"),
            crate::test_fixture("fonts/NotoSansArabic-Regular.ttf"),
        ],
    )
    .unwrap();
    app.open_path(&text).unwrap();
    adopt(&mut app, ReadingViewport::LANDSCAPE, 2);
    app.system_theme = None;
    app.controls.night_pages = true;
    app.controls.large_toolbar = true;
    app.controls.interface_language = InterfaceLanguage::English;
    app.open_menu_search_panel(BarPanel::TextRendering);
    let bars = app.reading_bars();
    check_targets(&bars, BarPanel::TextRendering);
    for option in ["Auto-detect TXT layout", "Night images"] {
        assert!(bars.row_labels.iter().any(|(_, label)| label == option));
    }
}

#[test]
fn section_icons_and_text_size_steppers_provide_press_feedback() {
    let fixture = Fixture::new();
    std::fs::copy(crate::test_fixture("long-chapter.epub"), &fixture.book).unwrap();
    let mut app = Reader::open(
        &fixture.root,
        &fixture.state,
        vec![
            crate::test_fixture("fonts/NotoSans-Regular.ttf"),
            crate::test_fixture("fonts/NotoSans-Bold.ttf"),
        ],
    )
    .unwrap();
    app.open_path(&fixture.book).unwrap();
    let mut frame = adopt(&mut app, ReadingViewport::PORTRAIT, 1);
    app.open_menu_search_panel(BarPanel::Text);
    let bars = app.reading_bars();
    check_targets(&bars, BarPanel::Text);
    let mut steppers = Vec::new();
    for button in &bars.buttons {
        if let Visual::Stepper(plus) = button.visual {
            steppers.push(plus);
            press(&app, &mut frame, button.rect, plus);
        } else if matches!(
            button.target,
            Target::BottomSection(BarPanel::Text | BarPanel::TextMargins)
        ) {
            press(&app, &mut frame, button.rect, button.selected);
        }
    }
    assert_eq!(steppers, [false, true]);
    press(&app, &mut frame, app.reading_font_track(), false);
    press(&app, &mut frame, app.reading_button("More"), true);
    capture(&app, &mut frame, "page-controls.png", false);
    capture(&app, &mut frame, "page-controls-dark.png", true);
    app.show(app.surface_screen());
    let mut frame = adopt(&mut app, ReadingViewport::LANDSCAPE, 2);
    app.open_menu_search_panel(BarPanel::TextMargins);
    capture(&app, &mut frame, "page-controls-landscape.png", false);
}
