use super::*;
use crate::app::tests::Fixture;

#[test]
fn chapter_boundary_refresh_matches_stock_heading_and_direction_rules() {
    let fixture = Fixture::new();
    let mut app = fixture.app();
    app.open_path(&fixture.book).unwrap();
    app.controls.no_refresh_on_pictures = true;
    app.controls.refresh_on_chapter_boundaries = false;
    assert!(app.refresh_chapter_starts().unwrap().contains(&0));
    assert_eq!(app.reading_update(true), Change::Partial);

    app.controls.refresh_on_chapter_boundaries = true;
    app.refresh_position = None;
    assert_eq!(
        app.reading_update(true),
        Change::Full,
        "a contents heading page refreshes"
    );
}

fn refresh_position(
    chapter: usize,
    page: usize,
    chapter_page_count: usize,
    chapter_start: bool,
    chapter_second_page: bool,
    chapter_end: bool,
) -> RefreshPosition {
    RefreshPosition {
        chapter,
        first_page: page,
        last_page: page,
        chapter_page_count,
        chapter_start,
        chapter_second_page,
        chapter_end,
    }
}

#[test]
fn chapter_second_page_refresh_can_be_suppressed_and_backward_end_still_refreshes() {
    let start = refresh_position(3, 8, 16, true, false, false);
    let second = refresh_position(3, 9, 16, false, true, false);
    let local_end = refresh_position(3, 11, 16, false, false, true);
    let later = refresh_position(3, 14, 16, false, false, false);
    let before_next = refresh_position(3, 15, 16, false, false, false);
    let next_start = refresh_position(4, 0, 9, true, false, false);

    assert!(second.requires_chapter_refresh(Some(start), true, false));
    assert!(!second.requires_chapter_refresh(Some(start), true, true));
    assert!(!second.requires_chapter_refresh(Some(start), false, false));
    assert!(local_end.requires_chapter_refresh(Some(later), true, true));
    assert!(before_next.requires_chapter_refresh(Some(next_start), true, true));
    assert!(before_next.requires_chapter_refresh(Some(next_start), true, false));
    assert!(!second.requires_chapter_refresh(Some(before_next), true, false));
}

#[test]
fn image_refresh_matches_koreaders_continuous_scrolling_rule() {
    assert!(image_coverage_requires_full_refresh(
        true, false, 0.075, false
    ));
    assert!(image_coverage_requires_full_refresh(true, false, 0.0, true));
    assert!(!image_coverage_requires_full_refresh(
        true, true, 0.10, true
    ));
    assert!(!image_coverage_requires_full_refresh(
        false, false, 0.10, true
    ));

    let fixture = Fixture::new();
    let mut app = fixture.app();
    app.open_path(&fixture.book).unwrap();
    app.controls.page_refresh = crate::reading_controls::PageRefresh::Default;
    app.controls.refresh_on_chapter_boundaries = false;
    let pages = app.active.as_ref().unwrap().reading.probe.page_count();
    let coverage_by_page: Vec<_> = (0..pages)
        .map(|page| {
            let reading = &mut app.active.as_mut().unwrap().reading;
            reading.go_to_page(0, page).unwrap();
            reading.page_image_coverage()
        })
        .collect();
    let picture = coverage_by_page
        .iter()
        .position(|coverage| *coverage >= 0.075)
        .expect("the field notes fixture has a page above KOReader's image threshold");
    let text = coverage_by_page
        .iter()
        .position(|coverage| *coverage < 0.075)
        .expect("the field notes fixture has a page below KOReader's image threshold");

    // The rule looks at the page the turn lands on.
    app.active
        .as_mut()
        .unwrap()
        .reading
        .go_to_page(0, picture)
        .unwrap();
    assert_eq!(
        app.reading_update(true),
        Change::Partial,
        "paged image pages do not trigger extra full refreshes"
    );
    app.controls.no_refresh_on_pictures = true;
    assert_eq!(app.reading_update(true), Change::Partial, "off when chosen");

    app.controls.no_refresh_on_pictures = false;
    app.active
        .as_mut()
        .unwrap()
        .reading
        .go_to_page(0, text)
        .unwrap();
    assert_eq!(
        app.reading_update(true),
        Change::Partial,
        "paged mode does not refresh when leaving an image page either"
    );
}
