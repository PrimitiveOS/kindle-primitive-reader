use crate::app::tests::Fixture;
use crate::reading_controls::StatusBar;

/// The footer's chapter item numbers contents entries across the whole book,
/// not only those inside the current spine file.
#[test]
fn chapter_item_counts_contents_across_the_book() {
    let fixture = Fixture::new();
    let mut app = fixture.app();
    app.open_path(&fixture.book).unwrap();
    app.controls.status_bar = StatusBar::Chapter;
    // Two spine files, one contents entry each.
    assert_eq!(
        app.active.as_ref().unwrap().reading.probe.chapter_count(),
        2
    );
    let caption = app.status_caption().unwrap();
    assert!(
        caption.starts_with("Chapter 1 of 2 - Page 1 of "),
        "{caption}"
    );
    app.follow_reflow_page(1, 0).unwrap();
    let caption = app.status_caption().unwrap();
    assert!(
        caption.starts_with("Chapter 2 of 2 - Page 1 of "),
        "{caption}"
    );
    app.follow_reflow_page(0, 0).unwrap();
    let caption = app.status_caption().unwrap();
    assert!(caption.starts_with("Chapter 1 of 2 - "), "{caption}");
}
