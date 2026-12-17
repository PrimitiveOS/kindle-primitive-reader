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

#[test]
fn a_nested_table_that_fills_its_cell_stays_inside_the_host_row() {
    let probe = render(
        r#"<html><body><table>
        <tr><th>Time</th><th>Vessel</th><th>Berth</th></tr>
        <tr><td>Eight</td><td>Cargo ship</td><td><table><tr><td>North</td><td>South</td></tr></table></td></tr>
        </table><p>Closing line after the table.</p></body></html>"#,
    );
    let row = word_box(&probe, "Cargo");
    let nested = word_box(&probe, "North");
    let after = word_box(&probe, "Closing");
    assert!(
        (nested.y - row.y).abs() <= row.height,
        "the nested grid must start on its host row: row={row:?}, nested={nested:?}"
    );
    assert!(nested.x > row.x, "row={row:?}, nested={nested:?}");
    assert!(
        after.y > nested.y + nested.height,
        "after={after:?}, nested={nested:?}"
    );
}
