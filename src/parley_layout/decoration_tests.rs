use std::collections::BTreeMap;
use std::path::PathBuf;

use super::*;
use crate::{Anchor, Engine, Probe, Renderer};

fn painted_decoration(probe: &Probe, anchor: &Anchor) -> TextDecoration {
    let Renderer::Parley(renderer) = &probe.renderer else {
        panic!("Expected horizontal text");
    };
    let p = renderer
        .paragraphs
        .iter()
        .find(|p| p.key == anchor.block)
        .unwrap();
    for line in p.layout.lines() {
        if !line.text_range().contains(&anchor.offset) {
            continue;
        }
        for item in line.items() {
            let PositionedLayoutItem::GlyphRun(glyphs) = item else {
                continue;
            };
            if glyphs.run().clusters().any(|cluster| {
                cluster.style_index() == glyphs.style_index()
                    && cluster.text_range().contains(&anchor.offset)
            }) {
                return glyphs.style().brush.decoration;
            }
        }
    }
    panic!("Source character has no painted run");
}

fn decoration(kind: &str) -> TextDecoration {
    TextDecoration {
        underline: kind.contains("underline"),
        overline: kind.contains("overline"),
        strike: kind.contains("line-through"),
    }
}

#[test]
fn publisher_decoration_preserves_links_selection_and_painted_lines() {
    let settings = Settings {
        width: 840,
        height: 980,
        font_size: 32.,
        margin: 24,
        margin_left: Some(52),
        margin_right: Some(17),
        ..Default::default()
    };
    let fonts = [crate::test_fixture("fonts/NotoSans-Regular.ttf")];
    let book = crate::test_fixture("field-notes-epub3.epub");
    let xml = r##"<html><head><style>
    a[href].quiet {text-decoration:none     } .under {text-decoration-line:underline}
    .above {text-decoration:overline solid} .two {text-decoration:underline line-through}
    a:link {text-decoration:underline} .anchor[href] {text-decoration:line-through}
    </style></head><body><p><a id="plain" href="#end" class="quiet">Quiet link</a> and
    <a id="marked" href="#end">usual link</a>, <span class="under"><em id="in" style="text-decoration:none">emphasis</em></span>,
    <span id="mean" class="above">mean</span>, <del id="old">old</del>, <ins id="new">new</ins>,
    <span id="both" class="two">two lines</span>, <span id="empty" class="anchor">no target</span>.</p>
    <p id="end">Landing</p></body></html>"##;
    let open = |markup: &str| {
        Probe::from_book_content(
            Book::open(&book).unwrap(),
            Engine::Parley,
            &fonts,
            settings,
            0,
            Some(markup.into()),
        )
        .unwrap()
    };
    let mut probe = open(xml);
    for (id, expected) in [
        ("plain", "none"),
        ("marked", "underline"),
        ("in", "underline"),
        ("mean", "overline"),
        ("old", "line-through"),
        ("new", "underline"),
        ("both", "underline line-through"),
        ("empty", "none"),
    ] {
        let a = probe.fragment(id).unwrap();
        assert_eq!(painted_decoration(&probe, &a), decoration(expected), "{id}");
        assert!(probe.page_for(&a).is_some());
    }
    let plain = probe.fragment("plain").unwrap();
    let landing = probe.fragment("end").unwrap();
    let alternate = xml.replace(
        "text-decoration:none     } .under",
        "text-decoration:underline} .under",
    );
    let mut underlined = open(&alternate);
    let underlined_link = underlined.fragment("plain").unwrap();
    let underlined_target = underlined.fragment("end").unwrap();
    assert_eq!(
        (plain.block, plain.offset),
        (underlined_link.block, underlined_link.offset)
    );
    assert_eq!(
        (landing.block, landing.offset),
        (underlined_target.block, underlined_target.offset)
    );
    assert_eq!(open(xml).fragment("plain").unwrap(), plain);
    assert_eq!(probe.source.blocks[0].links.len(), 2);
    assert_eq!(probe.source.blocks[0].links[0].href, "#end");
    assert_eq!(probe.matches("Quiet link").len(), 1);
    let original = probe.capture(0).unwrap();
    let with_line = underlined.capture(0).unwrap();
    let width = settings.width as usize;
    let changed: Vec<_> = original
        .iter()
        .zip(&with_line)
        .enumerate()
        .filter(|(_, (a, b))| a != b)
        .collect();
    assert!(changed.len() >= 20);
    assert!(
        changed
            .iter()
            .all(|(i, _)| settings.text_columns().contains(&(i % width)))
    );
    let ymin = changed[0].0 / width;
    let ymax = changed.last().unwrap().0 / width;
    assert!(ymax - ymin <= 4, "Only the link underline should move ink");
    // The underline takes the link's text color (CSS currentColor) as one solid dark ink.
    let ink = *changed[0].1.1;
    assert!(ink < 64, "the underline is dark ink, not {ink}");
    assert!(changed.iter().all(|(_, (_, b))| **b == ink));
}

#[test]
#[ignore = "requires an original EPUB and independently identified source coordinates"]
fn original_publisher_decorations_follow_verified_source_passages() {
    let edition = PathBuf::from(std::env::var_os("READER_DECORATION_EDITION").unwrap());
    let locations =
        std::fs::read_to_string(std::env::var_os("READER_DECORATION_LOCATIONS").unwrap()).unwrap();
    let fonts: Vec<_> =
        std::env::split_paths(&std::env::var_os("READER_TEST_FONTS").unwrap()).collect();
    let mut book = Book::open(&edition).unwrap();
    let mut chapters = BTreeMap::new();
    for (i, row) in locations.lines().enumerate() {
        let fields: Vec<_> = row.split('\t').collect();
        assert_eq!(fields.len(), 3);
        let a = crate::cre_pointer::resolve(&mut book, fields[1], Some(20240114)).unwrap();
        let b = crate::cre_pointer::resolve(&mut book, fields[2], Some(20240114)).unwrap();
        assert_eq!(a.chapter, b.chapter);
        assert_eq!(a.anchor.block, b.anchor.block);
        assert!(a.anchor.offset < b.anchor.offset);
        chapters
            .entry(a.chapter)
            .or_insert_with(Vec::new)
            .push((i + 1, fields[0], a.anchor));
    }
    for (chapter, coordinates) in chapters {
        let probe = Probe::open(
            &edition,
            Engine::Parley,
            &fonts,
            Settings {
                width: 1264,
                height: 1606,
                margin: 54,
                font_size: 42.,
                ..Default::default()
            },
            chapter,
        )
        .unwrap();
        for (index, kind, anchor) in coordinates {
            assert!(probe.page_for(&anchor).is_some());
            assert_eq!(
                painted_decoration(&probe, &anchor),
                decoration(kind),
                "position {index}"
            );
            println!("Decoration {index} {kind} matched");
        }
    }
}

#[test]
fn italic_overhang_at_the_line_end_is_drawn_into_the_margin() {
    // Found on the Kindle: the top of an italic "f" ending a justified line was cut
    // at the text column. The margin is empty, so the overhang must be painted.
    let settings = Settings {
        width: 600,
        height: 400,
        font_size: 40.,
        margin: 60,
        ..Default::default()
    };
    let fonts = [crate::test_fixture("fonts/NotoSans-Regular.ttf")];
    let book = crate::test_fixture("field-notes-epub3.epub");
    let markup = r#"<html><body><p style="text-align:right;font-style:italic;margin:0">leaf</p></body></html>"#;
    let mut probe = Probe::from_book_content(
        Book::open(&book).unwrap(),
        Engine::Parley,
        &fonts,
        settings,
        0,
        Some(markup.into()),
    )
    .unwrap();
    let frame = probe.capture(0).unwrap();
    let width = settings.width as usize;
    let column_end = settings.text_columns().end;
    let ink_in_margin = frame
        .chunks(width)
        .any(|row| row[column_end..].iter().any(|&gray| gray < 160));
    assert!(
        ink_in_margin,
        "the italic f's overhang past column {column_end} is painted"
    );
}

#[test]
fn a_collapsed_space_stays_with_the_text_node_that_held_it() {
    let settings = Settings {
        width: 840,
        height: 600,
        font_size: 32.,
        margin: 24,
        ..Default::default()
    };
    let fonts = [crate::test_fixture("fonts/NotoSans-Regular.ttf")];
    let book = crate::test_fixture("field-notes-epub3.epub");
    let open = |xml: &str| {
        Probe::from_book_content(
            Book::open(&book).unwrap(),
            Engine::Parley,
            &fonts,
            settings,
            0,
            Some(xml.into()),
        )
        .unwrap()
    };
    // CREngine keeps the space before the link in the paragraph's own text,
    // so the underline starts at the link's first letter.
    let probe = open(
        r##"<html><body><p>The chart gives the <a href="#end">Beacon note</a> for boats.</p><p id="end">x</p></body></html>"##,
    );
    let block = &probe.source.blocks[0];
    assert_eq!(block.text, "The chart gives the Beacon note for boats.");
    let link = block.links[0].bytes.clone();
    assert_eq!(&block.text[link.clone()], "Beacon note");
    let styled: Vec<_> = block.styled_text.iter().map(|t| t.bytes.clone()).collect();
    assert_eq!(styled, [0..20, 20..31, 31..42]);
    assert_eq!(block.text_node_ranges, [0..20, 20..31, 31..42]);
    let Renderer::Parley(renderer) = &probe.renderer else {
        panic!("Expected horizontal text");
    };
    let underlined: Vec<_> = renderer.paragraphs[0]
        .layout
        .lines()
        .flat_map(|line| line.items())
        .filter_map(|item| match item {
            PositionedLayoutItem::GlyphRun(run) if run.style().brush.decoration.underline => Some(
                run.run()
                    .clusters()
                    .filter(|c| c.style_index() == run.style_index())
                    .map(|c| c.text_range())
                    .collect::<Vec<_>>(),
            ),
            _ => None,
        })
        .flatten()
        .collect();
    assert_eq!(underlined.first().map(|range| range.start), Some(20));
    assert_eq!(underlined.last().map(|range| range.end), Some(31));
    // A space written inside the link stays the link's, as in CREngine.
    let inside = open(
        r##"<html><body><p>The chart gives the<a href="#end"> Beacon note </a>for boats.</p><p id="end">x</p></body></html>"##,
    );
    let block = &inside.source.blocks[0];
    assert_eq!(&block.text[block.links[0].bytes.clone()], " Beacon note ");
}

#[test]
fn decoration_line_styles_colours_and_thickness_still_draw_the_line() {
    // perf/compare/decor.epub (2026-12-21): `text-decoration: underline
    // double` (or wavy, dotted, dashed) and shorthands with a colour or a
    // thickness drew no line in Reader; CREngine draws a plain line.
    let xml = r##"<html><head><style>
    .a {text-decoration: underline double} .b {text-decoration: underline wavy}
    .c {text-decoration: dotted underline} .d {text-decoration: line-through #888}
    .e {text-decoration: underline 2px rgb(0, 0, 0)}
    </style></head><body><p><span id="a" class="a">double</span> <span id="b" class="b">wavy</span>
    <span id="c" class="c">dotted</span> <span id="d" class="d">struck</span> <span id="e" class="e">thick</span>.</p></body></html>"##;
    let mut probe = Probe::from_book_content(
        Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap(),
        Engine::Parley,
        &[crate::test_fixture("fonts/NotoSans-Regular.ttf")],
        Settings::default(),
        0,
        Some(xml.into()),
    )
    .unwrap();
    for (id, expected) in [
        ("a", "underline"),
        ("b", "underline"),
        ("c", "underline"),
        ("d", "line-through"),
        ("e", "underline"),
    ] {
        let anchor = probe.fragment(id).unwrap();
        assert_eq!(painted_decoration(&probe, &anchor), decoration(expected), "{id}");
    }
}
