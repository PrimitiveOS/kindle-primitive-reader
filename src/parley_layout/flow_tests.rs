use super::*;
use crate::{Book, Engine, Probe, Renderer, Settings};

#[test]
fn css_hidden_table_cell_content_retains_the_native_cell_geometry() {
    let html = concat!(
        "<html><body><table><tr>",
        "<td id='empty' style='padding:12px 0;background:#ddd;border:2px dashed #000'>",
        "<p style='display:none'>REMOVED</p></td><td>KEPT IN NEXT CELL</td>",
        "</tr></table></body></html>"
    );
    let probe = Probe::from_book_content(
        Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap(),
        Engine::Parley,
        &[crate::test_fixture("fonts/NotoSans-Regular.ttf")],
        Settings {
            width: 600,
            height: 800,
            margin: 36,
            ..Default::default()
        },
        0,
        Some(html.into()),
    )
    .unwrap();
    let Renderer::Parley(chapter) = &probe.renderer else {
        panic!("not parley")
    };
    let hidden_key = probe
        .source
        .blocks
        .iter()
        .find(|block| block.text.contains("REMOVED"))
        .unwrap()
        .key;
    let empty = chapter
        .paragraphs
        .iter()
        .find(|paragraph| paragraph.key == hidden_key)
        .expect("hidden table cell keeps its source paragraph anchor");
    assert!(empty.column.end - empty.column.start < 528.0);
    assert!(!chapter.table_frames.is_empty());
    assert!(probe.matches("REMOVED").is_empty());
    assert_eq!(probe.matches("KEPT IN NEXT CELL").len(), 1);
}

#[test]
fn css_hidden_empty_box_keeps_translucent_dotted_border_paint() {
    let html = concat!(
        "<html><body>",
        "<div style='background:#ddd;border:3px dotted rgba(0,0,0,0.5);padding:4px'>",
        "<p style='display:none'>REMOVED</p></div>",
        "<p>After</p></body></html>"
    );
    let probe = Probe::from_book_content(
        Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap(),
        Engine::Parley,
        &[crate::test_fixture("fonts/NotoSans-Regular.ttf")],
        Settings::default(),
        0,
        Some(html.into()),
    )
    .unwrap();
    let Renderer::Parley(chapter) = &probe.renderer else {
        panic!("not parley")
    };
    assert!(chapter.padded_backgrounds.len() >= 5);
    assert!(probe.matches("REMOVED").is_empty());
}

#[test]
fn horizontal_rule_renders_as_a_centered_half_width_intrinsic_height_block() {
    let probe = Probe::from_book_content(
        Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap(),
        Engine::Parley,
        &[crate::test_fixture("fonts/NotoSans-Regular.ttf")],
        Settings {
            width: 600,
            height: 800,
            margin: 36,
            block_width: crate::BlockWidthMode::PublisherWithConstraints,
            publisher_block_height: false,
            ..Default::default()
        },
        0,
        Some(
            concat!(
                "<html><body><p>Before rule.</p>",
                "<hr style='width:50%;height:2px;background-color:#808080;margin:0.5em auto' />",
                "<p>After rule.</p></body></html>"
            )
            .into(),
        ),
    )
    .unwrap();
    let Renderer::Parley(chapter) = &probe.renderer else {
        panic!("expected the horizontal reading renderer")
    };
    let rule = probe
        .source
        .elements
        .iter()
        .position(|element| element.tag == "hr")
        .expect("the rule remains a source element");
    assert!(
        probe
            .source
            .blocks
            .iter()
            .any(|block| block.element == rule)
    );
    assert!(!chapter.padded_backgrounds.is_empty());

    // The 2 px bar keeps its half width, centred. The base stylesheet's 1 px rule
    // border also paints around it, as CSS draws a background and border together.
    let mut pixels = vec![255; 600 * 800];
    for background in &chapter.padded_backgrounds {
        background.paint(&mut pixels, 600, 36, &(0.0..800.0));
    }
    let painted: Vec<_> = pixels
        .chunks_exact(600)
        .filter_map(|row| {
            let first = row.iter().position(|&pixel| pixel < 255)?;
            let last = row.iter().rposition(|&pixel| pixel < 255)?;
            Some((first, last + 1))
        })
        .collect();
    assert!((2..=5).contains(&painted.len()), "rule rows {painted:?}");
    for (start, end) in painted {
        assert!((264..=268).contains(&(end - start)), "rule spans {start}..{end}");
        assert!((start + end).abs_diff(600) <= 2, "rule centred at {start}..{end}");
    }
}

#[test]
fn marker_rehomes_to_retained_content_and_keeps_empty_item_strut_without_hidden_source_coverage() {
    let html = "<html><body><ol><li><p style='display:none'>FIRST TRAP</p><p>Kept first.</p></li><li><p style='display:none'>EMPTY TRAP</p></li><li style='visibility:hidden'><p style='visibility:visible'>Visible descendant.</p></li><li style='display:none'>REMOVED ITEM</li><li>Last item.</li></ol></body></html>";
    let probe = Probe::from_book_content(
        Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap(),
        Engine::Parley,
        &[crate::test_fixture("fonts/NotoSans-Regular.ttf")],
        Settings::default(),
        0,
        Some(html.into()),
    )
    .unwrap();
    let Renderer::Parley(chapter) = &probe.renderer else {
        panic!("not parley")
    };
    assert_eq!(chapter.markers.len(), 4);
    assert_eq!(
        chapter
            .markers
            .iter()
            .map(|m| m.painted)
            .collect::<Vec<_>>(),
        [true, true, false, true]
    );
    assert!(chapter.markers.windows(2).all(|m| m[0].bottom <= m[1].top));
    assert!(!probe.source.blocks.iter().any(|b| b.text.contains("4. ")));
    assert!(probe.matches("TRAP").is_empty());
    assert!(probe.matches("REMOVED ITEM").is_empty());
    assert_eq!(probe.matches("Visible descendant.").len(), 1);
    let (_, total) = probe.coverage();
    let canonical_total = probe
        .source
        .blocks
        .iter()
        .flat_map(|b| b.text.chars())
        .filter(|c| !c.is_whitespace())
        .count();
    assert_eq!(total, canonical_total);
}

