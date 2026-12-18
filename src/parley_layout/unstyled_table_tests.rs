//! Tables in books with no publisher table styles, as seen side by side with
//! the pinned KOReader runtime (2026-12-18).
use super::*;
use crate::{Engine, Probe};

fn render(html: &str) -> Probe {
    Probe::from_book_content(
        Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap(),
        Engine::Parley,
        &[crate::test_fixture("fonts/NotoSans-Regular.ttf")],
        Settings {
            width: 900,
            height: 1200,
            margin: 35,
            font_size: 34.,
            ..Default::default()
        },
        0,
        Some(html.into()),
    )
    .unwrap()
}

fn word_box(probe: &Probe, word: &str) -> crate::selection::HighlightRect {
    let start = probe.matches(word)[0].clone();
    let end = crate::Anchor {
        raw_caret: None,
        offset: start.offset + word.len(),
        ..start.clone()
    };
    let selection = probe.select_range(&start, &end).unwrap();
    let page = probe.page_for(&start).unwrap();
    probe.selection_rects(page, &selection)[0]
}

const NESTED: &str = r#"<html><body><table>
        <tr><th>Time</th><th>Vessel</th><th>Berth</th></tr>
        <tr><td>Eight</td><td>Cargo ship</td><td><table><tr><td>North</td><td>South</td></tr></table></td></tr>
        </table><p>Closing line after the table.</p></body></html>"#;

#[test]
fn a_nested_table_that_fills_its_cell_stays_inside_the_host_row() {
    let probe = render(NESTED);
    if let Some(dir) = std::env::var_os("READER_TABLE_SCREENS") {
        let mut probe = render(NESTED);
        let frame = probe.capture(0).unwrap();
        image::save_buffer(
            std::path::Path::new(&dir).join("nested-table-in-host-row.png"),
            &frame,
            900,
            1200,
            image::ColorType::L8,
        )
        .unwrap();
    }
    let header = word_box(&probe, "Berth");
    let row = word_box(&probe, "Cargo");
    let nested = word_box(&probe, "North");
    let after = word_box(&probe, "Closing");
    // Cells are vertically centred, so the nested grid shares the host row's
    // band: below the header row and above the text after the table.
    assert!(
        nested.y >= header.y + header.height && nested.y + nested.height <= after.y,
        "the nested grid must stay in its host row: header={header:?}, nested={nested:?}, after={after:?}"
    );
    assert!(nested.x > row.x, "row={row:?}, nested={nested:?}");
    // The nested table's width counts toward its host column, so its words
    // are not broken across lines.
    for word in ["North", "South"] {
        let start = probe.matches(word)[0].clone();
        let end = crate::Anchor {
            raw_caret: None,
            offset: start.offset + word.len(),
            ..start.clone()
        };
        let selection = probe.select_range(&start, &end).unwrap();
        let page = probe.page_for(&start).unwrap();
        assert_eq!(probe.selection_rects(page, &selection).len(), 1, "{word}");
    }
}
