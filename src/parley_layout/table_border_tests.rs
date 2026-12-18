use super::*;
use crate::{Anchor, Engine, Probe, Renderer};

fn render(html: &str, cfg: Settings) -> Probe {
    Probe::from_book_content(
        Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap(),
        Engine::Parley,
        &[crate::test_fixture("fonts/NotoSans-Regular.ttf")],
        cfg,
        0,
        Some(html.into()),
    )
    .unwrap()
}
fn config() -> Settings {
    Settings {
        width: 900,
        height: 1010,
        margin: 35,
        font_size: 34.,
        ..Default::default()
    }
}
fn word_anchor(p: &Probe, id: &str, word: &str) -> Anchor {
    let fragment = p.fragment(id).unwrap();
    p.matches(word)
        .into_iter()
        .find(|anchor| anchor.block == fragment.block && anchor.offset >= fragment.offset)
        .unwrap_or_else(|| panic!("word {word:?} is not present after fragment #{id}"))
}
fn placed(p: &Probe, id: &str, word: &str) -> (Anchor, crate::selection::HighlightRect) {
    let start = word_anchor(p, id, word);
    let e = Anchor {
        raw_caret: None,
        offset: start.offset + word.len(),
        ..start.clone()
    };
    let selection = p.select_range(&start, &e).unwrap();
    assert_eq!(selection.text, word);
    let page = p.page_for(&start).unwrap();
    let bounds = p.selection_rects(page, &selection)[0];
    let center = (
        (bounds.x + bounds.width / 2) as f32,
        (bounds.y + bounds.height / 2) as f32,
    );
    let Some(near) = p.word_at(page, center.0, center.1) else {
        let caret = p.text_position_at(page, center.0, center.1);
        panic!(
            "no word hit for fragment #{id} ({word}) at the selected rectangle center; caret={caret:?}, page={page}, bounds={bounds:?}, selection={selection:?}"
        )
    };
    assert_eq!(near.start.book, selection.start.book);
    assert_eq!(near.start.chapter, selection.start.chapter);
    assert_eq!(
        near.start.block, selection.start.block,
        "hit test mapped fragment #{id} ({word}) to block {}, expected selected block {}",
        near.start.block, selection.start.block
    );
    assert!(
        near.start.offset < selection.end.offset && near.end.offset > selection.start.offset,
        "the hit-tested word overlaps the selected source range: hit={near:?}, selection={selection:?}"
    );
    (start, bounds)
}
fn selected_rect(p: &Probe, id: &str, word: &str) -> crate::selection::HighlightRect {
    let start = word_anchor(p, id, word);
    let end = Anchor {
        raw_caret: None,
        offset: start.offset + word.len(),
        ..start.clone()
    };
    let selection = p.select_range(&start, &end).unwrap();
    assert_eq!(selection.text, word);
    let page = p.page_for(&start).unwrap();
    p.selection_rects(page, &selection)[0]
}
fn sample(frame: &[u8], cfg: Settings, x: i32, y: i32) -> u8 {
    frame[y as usize * cfg.width as usize + x as usize]
}
#[test]
fn transparent_table_rules_keep_source_geometry_and_remove_only_the_strokes() {
    let source = include_str!("../../tests/fixtures/harbor-survey-table.xhtml");
    let cfg = config();
    let mut published = render(source, cfg);
    let mut clear = render(&source.replace("#404040", "transparent"), cfg);
    let mut separate = render(
        &source.replace(
            "border-collapse:collapse",
            "border-collapse:separate; border-spacing:8px 6px",
        ),
        cfg,
    );
    let mut separate_clear = render(
        &source.replace("#404040", "transparent").replace(
            "border-collapse:collapse",
            "border-collapse:separate; border-spacing:8px 6px",
        ),
        cfg,
    );
    for (id, word) in [
        ("north", "North"),
        ("whitecaps", "Whitecaps"),
        ("low", "Low"),
        ("west", "West"),
    ] {
        let (_, base) = placed(&published, id, word);
        assert_eq!(base, placed(&clear, id, word).1);
        assert_eq!(
            placed(&separate, id, word).1,
            placed(&separate_clear, id, word).1
        );
    }
    let ink = published.capture(0).unwrap();
    let no_ink = clear.capture(0).unwrap();
    let apart = separate.capture(0).unwrap();
    for (paint, plain) in [
        (&ink, &no_ink),
        (&apart, &separate_clear.capture(0).unwrap()),
    ] {
        let mut changed = 0;
        for (a, b) in paint.iter().zip(plain) {
            if a != b {
                assert_eq!(*a, 64);
                changed += 1;
            }
        }
        assert!(changed > 6000);
    }
    let (_, sample_cell) = placed(&published, "north", "North");
    let y = sample_cell.y + sample_cell.height / 2;
    for x in cfg.margin..cfg.margin + 4 {
        assert_eq!(sample(&ink, cfg, x as i32, y), 64);
    }
    if let Some(dir) = std::env::var_os("READER_BORDER_SCREENS") {
        for (name, frame) in [
            ("collapsed", ink),
            ("separate", apart),
            ("transparent", no_ink),
        ] {
            image::save_buffer(
                std::path::PathBuf::from(&dir).join(format!("table-border-{name}.png")),
                &frame,
                cfg.width,
                cfg.height,
                image::ColorType::L8,
            )
            .unwrap();
        }
    }
}

#[test]
fn collapsed_boundary_uses_the_owning_cell_and_wider_outer_table_rule() {
    let cfg = config();
    let h = r#"<html><body><table style="border:4px solid #333;border-collapse:collapse;width:100%"><tr><td id="a" style="width:50%;border-right:16px solid black">East</td><td id="b" style="width:50%;border-left:3px solid #888">West</td></tr><tr><td id="c">North</td><td>South</td></tr></table></body></html>"#;
    let mut p = render(h, cfg);
    let (_, b) = placed(&p, "b", "West");
    let frame = p.capture(0).unwrap();
    let y = b.y + b.height / 2;
    assert_eq!(sample(&frame, cfg, b.x - 6, y), 136);
    assert_eq!(sample(&frame, cfg, b.x - 5, y), 136);
    assert_eq!(sample(&frame, cfg, b.x - 4, y), 136);
    assert_eq!(sample(&frame, cfg, b.x - 3, y), 255);
    for x in 0..4 {
        assert_eq!(sample(&frame, cfg, cfg.margin as i32 + x, y), 51);
    }
    let hidden = render(&h.replace("3px solid #888", "3px hidden #888"), cfg);
    let clear = render(&h.replace("3px solid #888", "3px solid transparent"), cfg);
    assert_eq!(placed(&clear, "b", "West").1.x, b.x);
    assert!(placed(&hidden, "b", "West").1.x < b.x);
}

#[test]
fn separate_double_and_dashed_rules_remain_distinct_and_visible() {
    let cfg = config();
    let h = r#"<html><body><table style="border-collapse:separate;border-spacing:0"><tr><td id="a" style="width:50%;border-right:6px double #777">East</td><td id="b" style="width:50%;border-left:4px dashed #333">West</td></tr></table></body></html>"#;
    let mut p = render(h, cfg);
    let (_, b) = placed(&p, "b", "West");
    let f = p.capture(0).unwrap();
    let double_start = b.x - 12;
    let dashed_x = b.x - 4;
    let y = b.y + b.height / 2;
    assert_eq!(sample(&f, cfg, double_start, y), 119);
    assert_eq!(sample(&f, cfg, double_start + 1, y), 255);
    assert_eq!(sample(&f, cfg, double_start + 3, y), 119);
    assert_eq!(sample(&f, cfg, double_start + 4, y), 119);
    assert!((b.y..b.y + b.height).any(|yy| sample(&f, cfg, dashed_x, yy) == 51));
    assert!((b.y..b.y + b.height).any(|yy| sample(&f, cfg, dashed_x, yy) == 255));
}

#[test]
fn separate_inline_table_paints_cell_borders_and_border_spacing() {
    let cfg = config();
    let html = r#"
        <html><head><style>
        table.inline { display:inline-table; border-collapse:separate; border-spacing:8px 6px }
        td { padding:5px }
        #right { border-left:3px solid #777 }
        </style></head><body><p>Before
        <table class="inline"><tr><td id="left">East</td><td id="right">West</td></tr></table>
        After</p></body></html>"#;
    let mut reader = render(html, cfg);
    let (_, left) = placed(&reader, "left", "East");
    let (_, right) = placed(&reader, "right", "West");
    assert_eq!(left.y, right.y);
    assert!(left.x < right.x);
    let frame = reader.capture(0).unwrap();
    let y = right.y + right.height / 2;
    let border_columns: Vec<_> = (left.x + left.width..right.x)
        .filter(|x| sample(&frame, cfg, *x, y) == 119)
        .collect();
    assert_eq!(
        border_columns.len(),
        3,
        "the cell's 3px left border is visible in the inter-cell spacing"
    );
    assert_eq!(border_columns[2] - border_columns[0], 2);
    assert!(
        (right.y..right.y + right.height)
            .all(|yy| sample(&frame, cfg, border_columns[0], yy) == 119)
    );
}

#[test]
fn inline_css_table_cell_wraps_text_around_a_simple_floated_raster() {
    let cfg = Settings {
        width: 900,
        float_mode: crate::FloatMode::ContentHeight,
        inline_block_mode: crate::InlineBlockMode::BoxSizing,
        ..config()
    };
    let html = r#"
        <html><head><style>
        .grid { display:inline-table }
        .row { display:table-row }
        .cell { display:table-cell }
        #map { float:left; width:84px; height:150px; margin:0; padding:0; border:0 }
        </style></head><body><p>
        <span class="grid"><span class="row"><span class="cell" id="cell">
        <img id="map" src="../images/shore.png"/>
        <span id="beside">Beside</span> the map, readers follow the coastline and mark the harbor entrance. The chart shows a channel, two reefs, a buoy, a narrow inlet, and the sheltered anchorage beyond the headland. Careful notes describe the tide, wind, visibility, and safe route for returning after dusk. <br/><span id="below">Eventually</span> the text continues below the illustration.
        </span></span></span>
        </p></body></html>
    "#;
    let mut probe = render(html, cfg);
    let (_, beside) = placed(&probe, "beside", "Beside");
    let (_, below) = placed(&probe, "below", "Eventually");
    let Renderer::Parley(chapter) = &probe.renderer else {
        panic!("expected Parley renderer");
    };
    let map = chapter
        .illustrations
        .iter()
        .find(|image| {
            image
                .path
                .as_deref()
                .is_some_and(|path| path.ends_with("shore.png"))
        })
        .expect("the table cell's raster illustration remains placed");
    let map_left = cfg.margin as f32
        + map
            .x
            .expect("the floated illustration has a horizontal position") as f32;
    let map_right = map_left + map.display.0 as f32;
    let map_top = cfg.top_margin() as f32 + map.y;
    let map_bottom = map_top + map.display.1 as f32;
    assert!(
        beside.x as f32 >= map_right,
        "same-band text should wrap beside the float"
    );
    assert!((beside.y as f32) < map_bottom && ((beside.y + beside.height) as f32) > map_top);
    assert!(
        below.y as f32 >= map_bottom,
        "later text should return below the float"
    );
    assert!(
        (below.x as f32) < map_right,
        "text below the float should use the full cell width: below={below:?}, map=(x={map_left}, right={map_right})"
    );
    let page = probe.page_for(&probe.fragment("beside").unwrap()).unwrap();
    assert_eq!(
        probe.illustration_at(page, map_left + 1.0, map_top + 1.0),
        map.path.as_deref()
    );
}

#[test]
fn grouped_inline_block_cell_child_wraps_around_a_nested_raster_float() {
    let cfg = Settings {
        width: 500,
        float_mode: crate::FloatMode::ContentHeight,
        ..config()
    };
    let html = r#"
        <html><head><style>
        .grid { display:inline-table }
        .row { display:table-row }
        .cell { display:table-cell }
        .box { display:inline-block; width:300px }
        .sibling { display:inline-block; width:80px }
        #map { float:left; width:84px; height:150px; margin:0; padding:0; border:0 }
        </style></head><body><p>
        <span class="grid"><span class="row"><span class="cell" id="cell">
        <span class="box" id="boxed"><img id="map" src="../images/shore.png"/>
        <span id="beside">Beside</span> the map, readers follow the coast and <span id="after">mark</span> the harbor. The chart records two reefs, a buoy, and the sheltered route home. Careful notes describe tide, wind, and visibility. <span id="below">Eventually</span> the text continues below the illustration.</span>
        <span class="sibling" id="sibling">Sibling</span>
        </span></span></span>
        </p></body></html>
    "#;
    let mut probe = render(html, cfg);
    let (_, beside) = placed(&probe, "beside", "Beside");
    let (_, after) = placed(&probe, "after", "mark");
    let (_, below) = placed(&probe, "below", "Eventually");
    let Renderer::Parley(chapter) = &probe.renderer else {
        panic!("expected Parley renderer");
    };
    assert!(
        !chapter.note_table_fit_failed,
        "the grouped inline-block table should use its compact layout"
    );
    let map = chapter
        .illustrations
        .iter()
        .find(|image| {
            image
                .path
                .as_deref()
                .is_some_and(|path| path.ends_with("shore.png"))
        })
        .expect("the nested illustration remains placed");
    let map_left =
        cfg.margin as f32 + map.x.expect("the nested float has a horizontal position") as f32;
    let map_right = map_left + map.display.0 as f32;
    let map_top = cfg.top_margin() as f32 + map.y;
    let map_bottom = map_top + map.display.1 as f32;
    assert!(
        beside.x as f32 + 1.0 >= map_right,
        "child text should wrap beside the nested float"
    );
    assert!(
        (beside.y as f32) < map_bottom && ((beside.y + beside.height) as f32) > map_top,
        "indented text should still sit beside the nested float: beside={beside:?}, map=(x={map_left}, y={map_top}, bottom={map_bottom}, width={:?})",
        map.display.0
    );
    assert!(
        below.y as f32 >= map_bottom,
        "child text should continue below the nested float"
    );
    assert!(
        after.y as f32 >= map_bottom && (after.x as f32) < map_right,
        "text below the float should reclaim its full width: after={after:?}, map=(x={:?}, y={}, display={:?}), right={map_right}",
        map.x,
        map.y,
        map.display
    );
    let page = probe.page_for(&probe.fragment("beside").unwrap()).unwrap();
    assert_eq!(
        probe.illustration_at(page, map_left + 1.0, map_top + 1.0),
        map.path.as_deref()
    );
}

#[test]
fn grouped_inline_block_child_raster_clear_moves_below_peer_float() {
    let cfg = Settings {
        width: 500,
        float_mode: crate::FloatMode::ContentHeight,
        ..config()
    };
    let html = r#"
        <html><head><style>
        .grid { display:inline-table }
        .row { display:table-row }
        .cell { display:table-cell }
        .box { display:inline-block; width:300px }
        .sibling { display:inline-block; width:80px }
        #prior { float:right; width:40px; height:72px; margin:0; padding:0; border:0 }
        #clear { float:left; clear:right; width:20px; height:40px; margin:0; padding:0; border:0 }
        </style></head><body><p>
        <span class="grid"><span class="row"><span class="cell">
        <span class="box"><img id="prior" alt="Prior float" src="../images/shore.png"/>
        Words wrap beside the right float while the later left float waits for it. <img id="clear" alt="Cleared float" src="../images/shore.png"/>
        <span id="below">Text continues beside or below the cleared float.</span></span>
        <span class="sibling">Sibling</span>
        </span></span></span>
        </p></body></html>
    "#;
    let mut probe = render(html, cfg);
    let (below_anchor, below) = placed(&probe, "below", "Text");
    let Renderer::Parley(chapter) = &probe.renderer else {
        panic!("expected Parley renderer");
    };
    assert!(
        !chapter.note_table_fit_failed,
        "the grouped inline-block table should use its compact layout"
    );
    let prior = chapter
        .illustrations
        .iter()
        .find(|image| image.label == "Prior float")
        .expect("the earlier right float remains placed");
    let cleared = chapter
        .illustrations
        .iter()
        .find(|image| image.label == "Cleared float")
        .expect("the clear:right image remains placed");
    assert!(
        cleared.y >= prior.y + prior.display.1 as f32,
        "clear:right should place the later left float below the earlier right float: prior_y={}, prior_height={}, cleared_y={}",
        prior.y,
        prior.display.1,
        cleared.y,
    );
    let cleared_right = cfg.margin as f32
        + cleared
            .x
            .expect("the cleared float has a horizontal position") as f32
        + cleared.display.0 as f32;
    assert!(
        below.y as f32 >= cleared.y + cleared.display.1 as f32 || below.x as f32 >= cleared_right,
        "text should wrap beside or continue below the cleared float: below={below:?}, cleared_y={}, cleared_height={}, cleared_right={cleared_right}",
        cleared.y,
        cleared.display.1,
    );
    for image in [prior, cleared] {
        let x = cfg.margin as f32 + image.x.expect("the float has a horizontal position") as f32;
        let y = cfg.top_margin() as f32 + image.y;
        let page = probe
            .page_for(&below_anchor)
            .expect("both floats remain on the text page");
        assert_eq!(
            probe.illustration_at(page, x + 1.0, y + 1.0),
            image.path.as_deref(),
            "each nested float should retain its image hit geometry"
        );
    }
}

#[test]
fn grouped_inline_block_child_clear_left_and_both_respect_physical_sides() {
    let cfg = Settings {
        width: 500,
        float_mode: crate::FloatMode::ContentHeight,
        ..config()
    };
    for (clear, left_height, right_height) in [("left", 36, 96), ("both", 72, 96)] {
        let html = format!(
            r#"
            <html><head><style>
            .grid {{ display:inline-table }}
            .row {{ display:table-row }}
            .cell {{ display:table-cell }}
            .box {{ display:inline-block; width:300px }}
            .sibling {{ display:inline-block; width:80px }}
            #prior-left {{ float:left; width:30px; height:{left_height}px; margin:0; padding:0; border:0 }}
            #prior-right {{ float:right; width:30px; height:{right_height}px; margin:0; padding:0; border:0 }}
            #clear {{ float:right; clear:{clear}; width:20px; height:40px; margin:0; padding:0; border:0 }}
            </style></head><body><p>
            <span class="grid"><span class="row"><span class="cell">
            <span class="box"><img id="prior-left" alt="Left float" src="../images/shore.png"/>
            <img id="prior-right" alt="Right float" src="../images/shore.png"/>
            <img id="clear" alt="Cleared float" src="../images/shore.png"/>
            <span id="below">Text remains mapped after the clear point.</span></span>
            <span class="sibling">Sibling</span>
            </span></span></span>
            </p></body></html>
            "#
        );
        let mut probe = render(&html, cfg);
        let (below_anchor, _) = placed(&probe, "below", "Text");
        let Renderer::Parley(chapter) = &probe.renderer else {
            panic!("expected Parley renderer");
        };
        assert!(
            !chapter.note_table_fit_failed,
            "clear:{clear} should use the compact grouped-inline-block layout"
        );
        let image = |label| {
            chapter
                .illustrations
                .iter()
                .find(|image| image.label == label)
                .expect("all three raster floats remain placed")
        };
        let left = image("Left float");
        let right = image("Right float");
        let cleared = image("Cleared float");
        let left_bottom = left.y + left.display.1 as f32;
        let right_bottom = right.y + right.display.1 as f32;
        let required_bottom = match clear {
            "left" => left_bottom,
            "both" => left_bottom.max(right_bottom),
            _ => unreachable!("the fixture only covers physical clear values"),
        };
        assert!(
            cleared.y >= required_bottom,
            "clear:{clear} should move below its matching float footprints: left_bottom={left_bottom}, right_bottom={right_bottom}, cleared_y={}",
            cleared.y,
        );
        if clear == "left" {
            assert!(
                cleared.y < right_bottom,
                "clear:left should remain beside an un-cleared longer right float"
            );
        }
        let page = probe
            .page_for(&below_anchor)
            .expect("following prose remains on a rendered page");
        for image in [left, right, cleared] {
            let x = cfg.margin as f32
                + image.x.expect("the nested float has a horizontal position") as f32;
            let y = cfg.top_margin() as f32 + image.y;
            assert_eq!(
                probe.illustration_at(page, x + 1.0, y + 1.0),
                image.path.as_deref(),
                "clear:{clear} retains image hit geometry"
            );
        }
    }
}

#[test]
fn grouped_inline_block_child_logical_clear_resolves_to_directional_float_side() {
    let cfg = Settings {
        width: 500,
        float_mode: crate::FloatMode::ContentHeight,
        ..config()
    };
    for (direction, clear, matching, other) in [
        ("ltr", "inline-start", "left", "right"),
        ("ltr", "inline-end", "right", "left"),
        ("rtl", "inline-start", "right", "left"),
        ("rtl", "inline-end", "left", "right"),
    ] {
        let html = format!(
            r#"
            <html><head><style>
            .grid {{ display:inline-table }}
            .row {{ display:table-row }}
            .cell {{ display:table-cell }}
            .box {{ display:inline-block; width:300px }}
            .sibling {{ display:inline-block; width:80px }}
            #prior-left {{ float:left; width:30px; height:36px; margin:0; padding:0; border:0 }}
            #prior-right {{ float:right; width:30px; height:96px; margin:0; padding:0; border:0 }}
            #clear {{ float:right; clear:{clear}; width:20px; height:40px; margin:0; padding:0; border:0 }}
            </style></head><body style="direction:{direction}"><p>
            <span class="grid"><span class="row"><span class="cell">
            <span class="box"><img id="prior-left" alt="Left float" src="../images/shore.png"/>
            <img id="prior-right" alt="Right float" src="../images/shore.png"/>
            <img id="clear" alt="Cleared float" src="../images/shore.png"/>
            <span id="below">Text remains mapped after the clear point.</span></span>
            <span class="sibling">Sibling</span>
            </span></span></span>
            </p></body></html>
            "#
        );
        let mut probe = render(&html, cfg);
        let (below_anchor, _) = placed(&probe, "below", "Text");
        let Renderer::Parley(chapter) = &probe.renderer else {
            panic!("expected Parley renderer");
        };
        assert!(
            !chapter.note_table_fit_failed,
            "clear:{clear} in {direction} should use the compact grouped-inline-block layout"
        );
        let image = |label| {
            chapter
                .illustrations
                .iter()
                .find(|image| image.label == label)
                .expect("all three raster floats remain placed")
        };
        let left = image("Left float");
        let right = image("Right float");
        let cleared = image("Cleared float");
        let matching_bottom = match matching {
            "left" => left.y + left.display.1 as f32,
            "right" => right.y + right.display.1 as f32,
            _ => unreachable!("logical clear resolves to a physical side"),
        };
        let other_bottom = match other {
            "left" => left.y + left.display.1 as f32,
            "right" => right.y + right.display.1 as f32,
            _ => unreachable!("logical clear resolves to a physical side"),
        };
        assert!(
            cleared.y >= matching_bottom,
            "clear:{clear} in {direction} should clear its resolved {matching} float: matching_bottom={matching_bottom}, cleared_y={}",
            cleared.y,
        );
        if matching_bottom < other_bottom {
            assert!(
                cleared.y < other_bottom,
                "clear:{clear} in {direction} should remain beside the un-cleared {other} float"
            );
        }

        let page = probe
            .page_for(&below_anchor)
            .expect("following prose remains on a rendered page");
        for image in [left, right, cleared] {
            let x = cfg.margin as f32
                + image.x.expect("the nested float has a horizontal position") as f32;
            let y = cfg.top_margin() as f32 + image.y;
            assert_eq!(
                probe.illustration_at(page, x + 1.0, y + 1.0),
                image.path.as_deref(),
                "clear:{clear} in {direction} retains image hit geometry"
            );
        }
    }
}

#[test]
fn grouped_inline_block_cell_nested_raster_float_keeps_ruby_overlay() {
    let cfg = Settings {
        width: 500,
        float_mode: crate::FloatMode::ContentHeight,
        ..config()
    };
    let html = r#"
        <html><head><style>
        .grid { display:inline-table }
        .row { display:table-row }
        .cell { display:table-cell }
        .box { display:inline-block; width:300px }
        .sibling { display:inline-block; width:80px }
        #map { float:left; width:84px; margin:0; padding:0; border:0 }
        </style></head><body><p>
        <span class="grid"><span class="row"><span class="cell">
        <span class="box" id="boxed"><img id="map" width="144" alt="Map" src="../images/shore.png"/>
        Read <ruby id="ruby">harbor<rt>harbor</rt></ruby> beside the map; careful readers record the tide and sheltered route.
        <span id="below">Eventually</span> the text continues below the illustration.</span>
        <span class="sibling">Sibling</span>
        </span></span></span>
        </p></body></html>
    "#;
    let mut probe = render(html, cfg);
    let (ruby_anchor, ruby_bounds) = placed(&probe, "ruby", "harbor");
    let Renderer::Parley(chapter) = &probe.renderer else {
        panic!("expected Parley renderer");
    };
    assert!(
        !chapter.note_table_fit_failed,
        "ruby around a nested raster float should use compact grouped-cell flow"
    );
    let host = probe
        .fragment("boxed")
        .expect("boxed child has a source range");
    let paragraph = chapter
        .paragraphs
        .iter()
        .find(|paragraph| paragraph.key == host.block)
        .expect("the boxed child remains in the grouped table paragraph");
    let inline = paragraph
        .inline_text
        .as_ref()
        .expect("the grouped cell retains its atomic child map");
    let overlays = inline.nested_ruby_overlays();
    assert_eq!(
        overlays.len(),
        1,
        "the nested child retains one ruby overlay"
    );
    let overlay = overlays[0];
    assert!(overlay.painted, "the ruby annotation remains paintable");
    assert!(
        overlay.bottom > overlay.top,
        "the ruby retains nonempty geometry"
    );

    let page = probe
        .page_for(&ruby_anchor)
        .expect("ruby base text remains on a rendered page");
    assert!(
        !probe
            .selection_rects(
                page,
                &probe
                    .select_range(
                        &ruby_anchor,
                        &crate::Anchor {
                            raw_caret: None,
                            offset: ruby_anchor.offset + "harbor".len(),
                            ..ruby_anchor.clone()
                        },
                    )
                    .expect("ruby base remains selectable")
            )
            .is_empty(),
        "the ruby base retains source-mapped selection geometry"
    );
    let map = chapter
        .illustrations
        .iter()
        .find(|image| image.label == "Map")
        .expect("the nested raster image remains placed");
    let map_x = cfg.margin as f32 + map.x.expect("float has a horizontal position") as f32;
    let map_y = cfg.top_margin() as f32 + map.y;
    assert_eq!(
        probe.illustration_at(page, map_x + 1.0, map_y + 1.0),
        map.path.as_deref(),
        "ruby composition preserves nested raster hit geometry"
    );
    assert!(
        ruby_bounds.x as f32 + 1.0 >= map_x + map.display.0 as f32,
        "ruby text should be laid out beside the raster float: ruby={ruby_bounds:?}, map_x={map_x}, map_width={}",
        map.display.0,
    );
}

#[test]
fn grouped_inline_block_cell_nested_raster_float_paints_its_box_edges() {
    let cfg = Settings {
        width: 500,
        float_mode: crate::FloatMode::ContentHeight,
        ..config()
    };
    let html = r#"
        <html><head><style>
        .grid { display:inline-table }
        .row { display:table-row }
        .cell { display:table-cell }
        .box { display:inline-block; width:300px }
        .sibling { display:inline-block; width:80px }
        #map { float:left; width:84px; height:150px; margin:0 }
        </style></head><body><p>
        <span class="grid"><span class="row"><span class="cell">
        <span class="box"><img id="map" alt="Decorated float" src="../images/shore.png" style="padding:3px; border:2px solid #000; background:#bbb"/>
        <span id="beside">Beside the decorated image, text follows the coastal route and records the harbor.</span>
        <span id="below">Eventually the text continues below the image.</span></span>
        <span class="sibling">Sibling</span>
        </span></span></span>
        </p></body></html>
    "#;
    let mut probe = render(html, cfg);
    let (anchor, beside) = placed(&probe, "beside", "Beside");
    let page = probe
        .page_for(&anchor)
        .expect("the text beside the float remains source-mapped");
    let Renderer::Parley(chapter) = &probe.renderer else {
        panic!("expected Parley renderer");
    };
    assert!(
        !chapter.note_table_fit_failed,
        "a decorated nested raster float should use the compact grouped-cell layout"
    );
    let image = chapter
        .illustrations
        .iter()
        .find(|image| image.label == "Decorated float")
        .expect("the decorated nested image remains placed");
    let image_left = cfg.margin as f32
        + image
            .x
            .expect("the nested raster float has a horizontal position") as f32;
    let image_top = cfg.top_margin() as f32 + image.y;
    let image_width = image.display.0 as f32;
    let image_path = image.path.clone();
    let frame = probe
        .capture(page)
        .expect("the composed table page renders");
    let image_x = image_left.round() as i32;
    let image_y = image_top.round() as i32;
    assert_eq!(
        sample(&frame, cfg, image_x, image_y - 4),
        0,
        "the nested float's top border paints"
    );
    assert_eq!(
        sample(
            &frame,
            cfg,
            image_left.round() as i32 - 3,
            image_top.round() as i32
        ),
        187,
        "the nested float's background fills its image padding"
    );
    assert_eq!(
        probe.illustration_at(page, image_left + 1.0, image_top + 1.0),
        image_path.as_deref(),
        "image hit geometry excludes neither the composed float nor its cell"
    );
    assert!(beside.x as f32 >= image_left + image_width);
}

#[test]
fn grouped_inline_block_cell_applies_child_text_indent_around_nested_raster_float() {
    let cfg = Settings {
        width: 500,
        float_mode: crate::FloatMode::ContentHeight,
        ..config()
    };
    let html = r#"
        <html><head><style>
        .grid { display:inline-table }
        .row { display:table-row }
        .cell { display:table-cell }
        .box { display:inline-block; width:300px }
        .sibling { display:inline-block; width:80px }
        #flow { margin:0; padding:0; text-indent:28px }
        #map { float:left; width:16px; height:120px; margin:0; padding:0; border:0 }
        </style></head><body><p>
        <span class="grid"><span class="row"><span class="cell" id="cell">
        <span class="box" id="boxed"><p id="flow"><img id="map" src="../images/shore.png"/><span id="beside">By</span> the map, readers follow the coast; careful notes record the safe harbor, tide, wind, and light. <span id="after">mark</span> this spot. <span id="below">Eventually</span> we return.</p></span>
        <span class="sibling" id="sibling">Sibling</span>
        </span></span></span>
        </p></body></html>
    "#;
    let mut probe = render(html, cfg);
    let (_, beside) = placed(&probe, "beside", "By");
    let (_, after) = placed(&probe, "after", "mark");
    let (_, below) = placed(&probe, "below", "Eventually");
    let Renderer::Parley(chapter) = &probe.renderer else {
        panic!("expected Parley renderer");
    };
    assert!(
        !chapter.note_table_fit_failed,
        "the grouped inline-block table should use its compact layout"
    );
    let map = chapter
        .illustrations
        .iter()
        .find(|image| {
            image
                .path
                .as_deref()
                .is_some_and(|path| path.ends_with("shore.png"))
        })
        .expect("the nested illustration remains placed");
    let map_left = cfg.margin as f32
        + map.x.unwrap_or_else(|| {
            panic!(
                "the nested float has a horizontal position: x={:?}, y={}, display={:?}",
                map.x, map.y, map.display
            )
        }) as f32;
    let map_right = map_left + map.display.0 as f32;
    let map_top = cfg.top_margin() as f32 + map.y;
    let map_bottom = map_top + map.display.1 as f32;

    assert!(
        (beside.x as f32) >= map_right + 20.0,
        "the first paragraph line should retain its indent beside the float: beside={beside:?}, map_left={map_left}, map_right={map_right}"
    );
    assert!(
        (beside.y as f32) < map_bottom && ((beside.y + beside.height) as f32) > map_top,
        "indented text should still sit beside the nested float: beside={beside:?}, map=(x={map_left}, y={map_top}, bottom={map_bottom}, width={:?})",
        map.display.0
    );
    assert!(
        below.y as f32 >= map_bottom,
        "later text should continue below the float"
    );
    assert!(
        after.y as f32 >= map_bottom,
        "the later word should appear after the float: after={after:?}, map_bottom={map_bottom}"
    );
}

#[test]
fn reconstructed_table_cell_applies_child_block_text_indent() {
    let cfg = Settings {
        width: 500,
        ..config()
    };
    let html = r#"
        <html><head><style>
        table { width:100%; border-collapse:collapse }
        td { padding:0 }
        p { margin:0; padding:0 }
        #first { text-indent:40px }
        </style></head><body>
        <table><tr><td id="cell"><p id="first">First paragraph begins with a clear inset, then continues through the rest of this sentence.</p></td></tr></table>
        </body></html>
    "#;
    let baseline = render(&html.replace("text-indent:40px", "text-indent:0"), cfg);
    let mut indented = render(html, cfg);
    let (_, baseline_first) = placed(&baseline, "first", "First");
    let (_, indented_first) = placed(&indented, "first", "First");

    assert!(
        indented_first.x >= baseline_first.x + 36,
        "the first line should carry the child block's mapped indent"
    );
    let (_, continuation) = placed(&indented, "first", "continues");
    assert!(continuation.y > indented_first.y);
}

#[test]
fn reconstructed_table_cell_clips_negative_child_indent_to_leading_padding() {
    let cfg = Settings {
        width: 500,
        ..config()
    };
    let html = r#"
        <html><head><style>
        table { width:100%; border-collapse:collapse }
        td { padding:0; padding-left:32px }
        p { margin:0; padding:0 }
        #first { text-indent:-20px }
        </style></head><body>
        <table><tr><td id="cell"><p id="first">First paragraph begins with a deliberately outdented first line, then<br/>continues through several ordinary lines so its continuation indentation can be compared with the baseline.</p></td></tr></table>
        </body></html>
    "#;
    let baseline = render(&html.replace("text-indent:-20px", "text-indent:0"), cfg);
    let mut outdented = render(html, cfg);
    let (_, baseline_first) = placed(&baseline, "first", "First");
    let (_, outdented_first) = placed(&outdented, "first", "First");
    let (_, baseline_continuation) = placed(&baseline, "first", "continues");
    let (_, outdented_continuation) = placed(&outdented, "first", "continues");

    assert!(
        outdented_first.x + 16 <= baseline_first.x,
        "the first line should outdent into the cell's leading padding: baseline={baseline_first:?}, outdented={outdented_first:?}"
    );
    assert!(
        (outdented_continuation.x - baseline_continuation.x).abs() <= 2,
        "continuation lines should stay at the cell's normal text edge: baseline={baseline_continuation:?}, outdented={outdented_continuation:?}"
    );
}

#[test]
fn reconstructed_table_cell_negative_owner_indent_reduces_child_outdent_budget() {
    let cfg = Settings {
        width: 500,
        ..config()
    };
    let html = r#"
        <html><head><style>
        table { width:100%; border-collapse:collapse }
        td { padding:0; padding-left:32px; text-indent:-12px }
        p { margin:0; padding:0 }
        #first { text-indent:0 }
        </style></head><body>
        <table><tr><td id="cell"><p id="first">First paragraph begins with a deliberately outdented first line, then<br/>continues through several ordinary lines so its continuation indentation can be compared with the baseline.</p></td></tr></table>
        </body></html>
    "#;
    let mut baseline = render(html, cfg);
    let mut outdented = render(&html.replace("text-indent:0", "text-indent:-40px"), cfg);
    let (_, baseline_first) = placed(&baseline, "first", "First");
    let (_, outdented_first) = placed(&outdented, "first", "First");
    let (_, baseline_continuation) = placed(&baseline, "first", "continues");
    let (_, outdented_continuation) = placed(&mut outdented, "first", "continues");

    assert!(
        (baseline_first.x - outdented_first.x - 20).abs() <= 2,
        "the cell indent should consume 12 px of its 32 px padding before the child outdent: baseline={baseline_first:?}, outdented={outdented_first:?}"
    );
    assert!(
        (outdented_continuation.x - baseline_continuation.x).abs() <= 2,
        "the child's continuation lines should retain the cell's normal text edge: baseline={baseline_continuation:?}, outdented={outdented_continuation:?}"
    );
}

#[test]
fn inline_css_table_cell_preserves_block_margin_between_paragraphs() {
    let cfg = Settings {
        block_margins: crate::BlockMarginMode::Collapse,
        ..config()
    };
    let html = r#"
        <html><head><style>
        .grid { display:inline-table }
        .row { display:table-row }
        .cell { display:table-cell; padding:0; border:0 }
        .cell p { margin:0; padding:0 }
        #second { margin-top:60px }
        </style></head><body><p id="host">Before <span class="grid"><span class="row"><span class="cell" id="cell">
        <p id="first">First paragraph stays mapped to its original source text.</p>
        <p id="hidden" style="display:none; margin-top:400px">Hidden source block contributes no visible margin.</p>
        <p id="second">Second paragraph begins after the preserved block margin.</p>
        </span></span></span> after.</p></body></html>
    "#;
    let compact_html = html.replace("#second { margin-top:60px }", "#second { margin-top:0 }");
    let mut compact = render(&compact_html, cfg);
    let mut spaced = render(html, cfg);
    let Renderer::Parley(chapter) = &spaced.renderer else {
        panic!("expected Parley renderer");
    };
    assert!(chapter.uses_joined_notes());
    let (_, compact_first) = placed(&compact, "first", "First");
    let (_, compact_second) = placed(&compact, "second", "Second");
    let (_, spaced_first) = placed(&spaced, "first", "First");
    let (_, spaced_second) = placed(&spaced, "second", "Second");

    let compact_gap = compact_second.y - (compact_first.y + compact_first.height);
    let spaced_gap = spaced_second.y - (spaced_first.y + spaced_first.height);
    assert!(
        spaced_gap >= compact_gap + 48,
        "the authored 60px margin replaces the roughly 11px generic gap: compact={compact_gap}, spaced={spaced_gap}, first={spaced_first:?}, second={spaced_second:?}"
    );
}

#[test]
fn repaired_css_table_cell_preserves_negative_collapsed_paragraph_margin() {
    let cfg = Settings {
        block_margins: crate::BlockMarginMode::CollapseNegative,
        ..config()
    };
    let html = r#"
        <html><head><style>
        .grid { display:table; width:100%; border-spacing:0 }
        .row { display:table-row }
        .cell { display:table-cell; padding:0; border:0 }
        .cell p { margin:0; padding:0 }
        #second { margin-top:-24px }
        </style></head><body><div class="grid"><div class="row"><div class="cell" id="cell">
        <p id="first">First source mapped paragraph.</p>
        <p id="second">Second source mapped paragraph.</p>
        </div></div></div></body></html>
    "#;
    let compact_html = html.replace("#second { margin-top:-24px }", "#second { margin-top:0 }");
    let mut compact = render(&compact_html, cfg);
    let mut collapsed = render(html, cfg);
    let Renderer::Parley(_) = &collapsed.renderer else {
        panic!("expected Parley renderer");
    };
    let rect = |probe: &Probe, id: &str, word: &str| {
        let start = word_anchor(probe, id, word);
        let end = Anchor {
            raw_caret: None,
            offset: start.offset + word.len(),
            ..start.clone()
        };
        let selection = probe.select_range(&start, &end).unwrap();
        let page = probe.page_for(&start).unwrap();
        probe.selection_rects(page, &selection)[0]
    };
    let compact_first = rect(&compact, "first", "First");
    let compact_second = rect(&compact, "second", "Second");
    let collapsed_first = rect(&collapsed, "first", "First");
    let collapsed_second = rect(&collapsed, "second", "Second");
    let compact_gap = compact_second.y - (compact_first.y + compact_first.height);
    let collapsed_gap = collapsed_second.y - (collapsed_first.y + collapsed_first.height);

    assert!(
        collapsed_gap <= compact_gap - 20,
        "the negative collapsed margin should move the second paragraph upward by 24px"
    );
}

#[test]
fn repaired_css_table_cell_carries_negative_margin_through_text_float() {
    let cfg = Settings {
        block_margins: crate::BlockMarginMode::CollapseNegative,
        ..config()
    };
    let html = r#"
        <html><head><style>
        .grid { display:table; width:100%; border-spacing:0 }
        .row { display:table-row }
        .cell { display:table-cell; padding:0; border:0 }
        .cell p { margin:0; padding:0 }
        #second { margin-top:-24px }
        .float { float:left; width:112px; margin:0; padding:0 }
        </style></head><body><div class="grid"><div class="row"><div class="cell" id="cell">
        <p id="first">First source mapped paragraph.</p>
        <p id="second"><span class="float" id="float">Float content stays selectable while wrapping nearby text.</span>
        Second source mapped paragraph continues after the float.</p>
        </div></div></div></body></html>
    "#;
    let compact_html = html.replace("#second { margin-top:-24px }", "#second { margin-top:0 }");
    let mut compact = render(&compact_html, cfg);
    let mut collapsed = render(html, cfg);
    let Renderer::Parley(chapter) = &collapsed.renderer else {
        panic!("expected Parley renderer");
    };
    let compact_first = placed(&compact, "first", "First").1;
    let collapsed_first = placed(&collapsed, "first", "First").1;
    let compact_float = selected_rect(&compact, "float", "Float");
    let collapsed_float = selected_rect(&collapsed, "float", "Float");
    let compact_second = selected_rect(&compact, "second", "Second");
    let collapsed_second = selected_rect(&collapsed, "second", "Second");
    assert_eq!(collapsed_first.y, compact_first.y);
    assert!(
        collapsed_float.y <= compact_float.y - 20 && collapsed_second.y <= compact_second.y - 20,
        "the negative gap should shift the later text float and paragraph together: float {compact_float:?} -> {collapsed_float:?}, text {compact_second:?} -> {collapsed_second:?}"
    );
}

#[test]
fn nested_inline_table_cell_carries_negative_margin_after_child_grid() {
    let cfg = Settings {
        block_margins: crate::BlockMarginMode::CollapseNegative,
        ..config()
    };
    let html = r#"
        <html><head><style>
        .grid { display:inline-table; width:100%; border-spacing:0 }
        .row { display:table-row }
        .cell { display:table-cell; padding:0; border:0 }
        .cell p { margin:0; padding:0 }
        .inner { display:inline-table; border-collapse:collapse }
        #second { margin-top:-24px }
        </style></head><body><table class="grid"><tr class="row"><td class="cell">
        <p id="first">First host paragraph.</p>
        <table class="inner"><tr><td id="nested">Nested table paragraph.</td></tr></table>
        <p id="second">Second host paragraph follows the nested grid.</p>
        </td></tr></table></body></html>
    "#;
    let compact_html = html.replace("#second { margin-top:-24px }", "#second { margin-top:0 }");
    let mut compact = render(&compact_html, cfg);
    let mut collapsed = render(html, cfg);
    let Renderer::Parley(chapter) = &collapsed.renderer else {
        panic!("expected Parley renderer");
    };
    assert!(chapter.uses_joined_notes());
    let compact_first = selected_rect(&compact, "first", "First");
    let collapsed_first = selected_rect(&collapsed, "first", "First");
    let compact_nested = selected_rect(&compact, "nested", "Nested");
    let collapsed_nested = selected_rect(&collapsed, "nested", "Nested");
    let compact_second = selected_rect(&compact, "second", "Second");
    let collapsed_second = selected_rect(&collapsed, "second", "Second");

    let table_origin_shift = collapsed_first.y as i32 - compact_first.y as i32;
    assert_eq!(
        collapsed_nested.y as i32 - compact_nested.y as i32,
        table_origin_shift
    );
    assert!(
        collapsed_second.y as i32 - compact_second.y as i32 <= table_origin_shift - 20,
        "the negative gap after the nested grid should move only following host text: {compact_second:?} -> {collapsed_second:?}"
    );
}

#[test]
fn nested_inline_table_cell_carries_negative_margin_before_child_grid() {
    let cfg = Settings {
        block_margins: crate::BlockMarginMode::CollapseNegative,
        ..config()
    };
    let html = r#"
        <html><head><style>
        .grid { display:inline-table; width:100%; border-spacing:0 }
        .row { display:table-row }
        .cell { display:table-cell; padding:0; border:0 }
        .cell p { margin:0; padding:0 }
        .inner { display:inline-table; border-collapse:collapse }
        #first { margin-bottom:-24px }
        </style></head><body><table class="grid"><tr class="row"><td class="cell">
        <p id="first">First host paragraph.</p>
        <table class="inner"><tr><td id="nested">Nested table paragraph.</td></tr></table>
        <p id="second">Second host paragraph follows the nested grid.</p>
        </td></tr></table></body></html>
    "#;
    let compact_html = html.replace("#first { margin-bottom:-24px }", "#first { margin-bottom:0 }");
    let mut compact = render(&compact_html, cfg);
    let mut collapsed = render(html, cfg);
    if let Some(dir) = std::env::var_os("READER_INLINE_BLOCK_SCREENS") {
        for (name, probe) in [
            (
                "nested-table-negative-gap-before-compact.png",
                &mut compact,
            ),
            (
                "nested-table-negative-gap-before-shifted.png",
                &mut collapsed,
            ),
        ] {
            let frame = probe.capture(0).unwrap();
            image::save_buffer(
                std::path::PathBuf::from(&dir).join(name),
                &frame,
                cfg.width,
                cfg.height,
                image::ColorType::L8,
            )
            .unwrap();
        }
    }
    let Renderer::Parley(chapter) = &compact.renderer else {
        panic!("expected compact Parley renderer");
    };
    assert!(chapter.uses_joined_notes());
    let Renderer::Parley(chapter) = &collapsed.renderer else {
        panic!("expected Parley renderer");
    };
    assert!(chapter.uses_joined_notes());
    let rect = |label: &str, probe: &Probe, id: &str, word: &str| {
        let start = word_anchor(probe, id, word);
        let end = Anchor {
            raw_caret: None,
            offset: start.offset + word.len(),
            ..start.clone()
        };
        let selection = probe.select_range(&start, &end).unwrap();
        assert_eq!(selection.text, word);
        let page = probe.page_for(&start).unwrap();
        let rects = probe.selection_rects(page, &selection);
        assert!(
            !rects.is_empty(),
            "no selection bounds for {label} #{id} ({word}) on page {page}: {selection:?}"
        );
        rects[0]
    };
    let compact_first = rect("compact", &compact, "first", "First");
    let collapsed_first = rect("negative gap", &collapsed, "first", "First");
    let compact_nested = rect("compact", &compact, "nested", "Nested");
    let collapsed_nested = rect("negative gap", &collapsed, "nested", "Nested");
    let compact_second = rect("compact", &compact, "second", "Second");
    let collapsed_second = rect("negative gap", &collapsed, "second", "Second");

    assert_eq!(collapsed_first.y, compact_first.y);
    assert!(
        collapsed_nested.y <= compact_nested.y - 20,
        "the negative gap before the nested grid should move the grid upward: {compact_nested:?} -> {collapsed_nested:?}"
    );
    assert!(
        collapsed_second.y <= compact_second.y - 20,
        "host text after the nested grid should follow the upward shift: {compact_second:?} -> {collapsed_second:?}"
    );
}

#[test]
fn nested_native_tables_keep_independent_grids_and_source_mapped_cells() {
    let cfg = Settings {
        width: 900,
        ..config()
    };
    let html = r#"
        <html><head><style>
        table { border-collapse:collapse; table-layout:fixed }
        #outer { width:100% }
        #host, #outside { width:50%; vertical-align:top }
        #inner { width:100% }
        #inner-left { vertical-align:bottom }
        #inner-right { vertical-align:top }
        td { padding:4px; border:1px solid #404040 }
        p { margin:0; padding:0 }
        </style></head><body>
        <table id="outer"><tr><td id="host">
        <p id="before">Parent begins before its nested native grid.</p>
        <div id="wrapper"><table id="inner">
          <tr><td id="inner-left">Harbor beacon</td><td id="inner-right">Eastern channel follows the coast past the outer reef.</td></tr>
          <tr><td id="inner-bottom" colspan="2">Southern anchorage remains within the child grid.</td></tr>
        </table></div>
        <p id="after">Parent text resumes after the nested native grid.</p>
        </td><td id="outside">Outer sibling column stays beside the parent grid.</td></tr></table>
        </body></html>
    "#;
    let mut probe = render(html, cfg);
    let Renderer::Parley(_) = &probe.renderer else {
        panic!("expected Parley renderer");
    };

    let (before_anchor, before) = placed(&probe, "before", "Parent");
    let (left_anchor, left) = placed(&probe, "inner-left", "Harbor");
    // Columns are sized from their content, so the bottom-aligned cell may wrap;
    // its last word carries the row's lower edge.
    let (_, left_last) = placed(&probe, "inner-left", "beacon");
    let (right_anchor, right) = placed(&probe, "inner-right", "Eastern");
    let (_, right_last) = placed(&probe, "inner-right", "reef");
    let (bottom_anchor, bottom) = placed(&probe, "inner-bottom", "Southern");
    let (after_anchor, after) = placed(&probe, "after", "resumes");
    let (outside_anchor, outside) = placed(&probe, "outside", "Outer");

    let source_order = |anchor: &Anchor| (anchor.block, anchor.offset);
    assert!(source_order(&before_anchor) < source_order(&left_anchor));
    assert!(source_order(&left_anchor) < source_order(&right_anchor));
    assert!(source_order(&right_anchor) < source_order(&bottom_anchor));
    assert!(source_order(&bottom_anchor) < source_order(&after_anchor));
    assert!(source_order(&after_anchor) < source_order(&outside_anchor));
    assert!(
        right.x > left.x + 80,
        "the nested native cells must retain independent horizontal tracks: left={left:?}, right={right:?}"
    );
    assert!(
        (left_last.y + left_last.height - right_last.y - right_last.height).abs() <= 2,
        "nested top and bottom cell alignment should share the row's lower edge: left-last={left_last:?}, right-last={right_last:?}"
    );
    assert!(
        bottom.y > left.y + left.height,
        "the nested colspan row must follow the first child row: left={left:?}, bottom={bottom:?}"
    );
    assert!(
        after.y > bottom.y,
        "parent flow must resume below the nested grid: bottom={bottom:?}, after={after:?}"
    );
    assert!(
        outside.x > left.x + 160,
        "the parent's sibling cell must remain outside the nested grid: inner={left:?}, outside={outside:?}"
    );
    assert!(
        (outside.y - before.y).abs() <= 2,
        "the outer sibling cell should align with the parent row's top edge: before={before:?}, outside={outside:?}"
    );

    if let Some(dir) = std::env::var_os("READER_INLINE_BLOCK_SCREENS") {
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        let frame = probe.capture(0).unwrap();
        image::save_buffer(
            dir.join("nested-native-table-independent-grids.png"),
            &frame,
            cfg.width,
            cfg.height,
            image::ColorType::L8,
        )
        .unwrap();
    }
}

#[test]
fn nested_native_table_inside_rowspan_cell_keeps_parent_rows_and_child_grid() {
    let cfg = Settings {
        width: 900,
        ..config()
    };
    let html = r#"
        <html><head><style>
        table { border-collapse:collapse; table-layout:fixed }
        #outer { width:100% }
        #host { width:60%; vertical-align:top }
        #outside, #outside-bottom { width:40%; vertical-align:top }
        #inner { width:100% }
        #inner-left { vertical-align:top }
        td { padding:4px; border:1px solid #404040 }
        p { margin:0; padding:0 }
        </style></head><body>
        <table id="outer"><tr><td id="host" rowspan="2">
        <p id="before">Parent content begins above its nested grid.</p>
        <div id="wrapper"><table id="inner">
          <tr><td id="inner-left" rowspan="2">Harbor beacon remains in the first child track.</td><td id="inner-right">Eastern channel follows the coast past the outer reef.</td></tr>
          <tr><td id="inner-bottom">Southern anchorage remains in the second child track.</td></tr>
          <tr><td id="inner-span" colspan="2">Final anchorage row spans both child tracks.</td></tr>
        </table></div>
        <p id="after">Parent content resumes below its nested grid.</p>
        </td><td id="outside">First outer row stays beside the spanning host cell.</td></tr>
        <tr><td id="outside-bottom">Second outer row keeps its own source-mapped cell.</td></tr></table>
        </body></html>
    "#;
    let mut probe = render(html, cfg);
    let Renderer::Parley(_) = &probe.renderer else {
        panic!("expected Parley renderer");
    };

    let (before_anchor, before) = placed(&probe, "before", "Parent");
    let (left_anchor, left) = placed(&probe, "inner-left", "Harbor");
    let (right_anchor, right) = placed(&probe, "inner-right", "Eastern");
    let (bottom_anchor, bottom) = placed(&probe, "inner-bottom", "Southern");
    let (span_anchor, span) = placed(&probe, "inner-span", "Final");
    let (after_anchor, after) = placed(&probe, "after", "resumes");
    let (outside_anchor, outside) = placed(&probe, "outside", "First");
    let (outside_bottom_anchor, outside_bottom) = placed(&probe, "outside-bottom", "Second");

    let source_order = |anchor: &Anchor| (anchor.block, anchor.offset);
    assert!(source_order(&before_anchor) < source_order(&left_anchor));
    assert!(source_order(&left_anchor) < source_order(&right_anchor));
    assert!(source_order(&right_anchor) < source_order(&bottom_anchor));
    assert!(source_order(&bottom_anchor) < source_order(&span_anchor));
    assert!(source_order(&span_anchor) < source_order(&after_anchor));
    assert!(source_order(&outside_anchor) < source_order(&outside_bottom_anchor));
    assert!(
        right.x > left.x + 80,
        "child tracks overlap: {left:?} {right:?}"
    );
    assert!(
        bottom.y > right.y,
        "child rowspan row must follow its first row"
    );
    assert!(
        (bottom.x - right.x).abs() <= 2,
        "the child rowspan reserves its first track: {right:?} {bottom:?}"
    );
    assert!(
        span.y > bottom.y,
        "child colspan row must follow its predecessors"
    );
    assert!(
        after.y > span.y,
        "parent prose must resume below the child grid"
    );
    assert!(
        (outside.y - before.y).abs() <= 2,
        "the first sibling row aligns with the spanning host cell: {before:?} {outside:?}"
    );
    assert!(
        outside_bottom.y > outside.y,
        "the second parent row must follow the first: {outside:?} {outside_bottom:?}"
    );
    assert!(
        (outside_bottom.x - outside.x).abs() <= 2,
        "both outer rows retain the same physical track: {outside:?} {outside_bottom:?}"
    );

    if let Some(dir) = std::env::var_os("READER_INLINE_BLOCK_SCREENS") {
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        let frame = probe.capture(0).unwrap();
        image::save_buffer(
            dir.join("nested-native-rowspan-child-grid.png"),
            &frame,
            cfg.width,
            cfg.height,
            image::ColorType::L8,
        )
        .unwrap();
    }
}

#[test]
fn nested_inline_table_host_float_wraps_and_moves_with_a_negative_gap() {
    let cfg = Settings {
        width: 500,
        block_margins: crate::BlockMarginMode::CollapseNegative,
        float_mode: crate::FloatMode::ContentHeight,
        alignment: crate::TextAlignment::Start,
        ..config()
    };
    let html = r#"
        <html><head><style>
        .grid { display:inline-table; width:100%; border-spacing:0 }
        .row { display:table-row }
        .cell { display:table-cell; padding:0; border:0 }
        .cell p { margin:0; padding:0 }
        .inner { display:inline-table; border-collapse:collapse }
        #second { margin-top:-24px }
        #map { float:left; width:84px; height:150px; margin:0; padding:0; border:0 }
        .generated::before { content:"A generated label that wraps across several lines beside the nested illustration"; }
        </style></head><body><table class="grid"><tr class="row"><td class="cell" id="host">
        <p id="first">First host paragraph before a nested grid.</p>
        <table class="inner"><tr><td id="nested">Nested table text stays selectable.</td></tr></table>
        <p id="second">At the harbor entrance, <img id="map" src="../images/shore.png"/><span class="generated" id="beside">Beside</span> the map, readers follow the coastline and mark the harbor entrance. The chart shows a channel, two reefs, a buoy, a narrow inlet, and the sheltered anchorage beyond the headland. Careful notes describe the tide, wind, visibility, and safe route for returning after dusk. <span id="below">Eventually</span> the text continues below the illustration.</p>
        </td></tr></table></body></html>
    "#;
    let compact_html = html.replace("#second { margin-top:-24px }", "#second { margin-top:0 }");
    let plain_html = html.replace(
        r#".generated::before { content:"A generated label that wraps across several lines beside the nested illustration"; }"#,
        "",
    );
    let mut compact = render(&compact_html, cfg);
    let mut collapsed = render(html, cfg);
    let mut plain = render(&plain_html, cfg);
    for probe in [&compact, &collapsed, &plain] {
        let Renderer::Parley(chapter) = &probe.renderer else {
            panic!("expected Parley renderer");
        };
        assert!(chapter.uses_joined_notes());
    }
    let compact_nested = placed(&compact, "nested", "Nested").1;
    let collapsed_nested = placed(&collapsed, "nested", "Nested").1;
    let compact_beside = placed(&compact, "beside", "Beside").1;
    let collapsed_beside = placed(&collapsed, "beside", "Beside").1;
    let compact_below = placed(&compact, "below", "Eventually").1;
    let collapsed_below = placed(&collapsed, "below", "Eventually").1;
    let table_origin_shift = collapsed_nested.y - compact_nested.y;
    assert!(
        table_origin_shift.abs() <= 2,
        "the following negative margin should not move the nested table: {compact_nested:?} -> {collapsed_nested:?}"
    );

    let float_position = |probe: &Probe| {
        let Renderer::Parley(chapter) = &probe.renderer else {
            panic!("expected Parley renderer");
        };
        let maps = chapter
            .illustrations
            .iter()
            .filter(|image| {
                image
                    .path
                    .as_deref()
                    .is_some_and(|path| path.ends_with("shore.png"))
            })
            .collect::<Vec<_>>();
        let map = maps
            .iter()
            .copied()
            .find(|image| image.x.is_some())
            .expect("the nested host-cell raster float remains placed");
        (
            map.x.expect("the nested host-cell float has an x position") as f32,
            map.y as f32,
            map.display,
            map.path.as_deref().map(str::to_owned),
        )
    };
    let (compact_x, compact_y, compact_display, compact_path) = float_position(&compact);
    let (collapsed_x, collapsed_y, collapsed_display, collapsed_path) = float_position(&collapsed);
    let (plain_x, plain_y, _, _) = float_position(&plain);
    assert!(compact_display.0.abs_diff(collapsed_display.0) <= 1);
    assert!(compact_display.1.abs_diff(collapsed_display.1) <= 1);
    assert_eq!(compact_path, collapsed_path);
    assert!((collapsed_x - compact_x).abs() <= 1.0);
    assert!(
        (collapsed_x - plain_x).abs() <= 1.0,
        "a later ::before insertion moved an earlier float horizontally: {collapsed_x} -> {plain_x}"
    );
    assert!(
        (collapsed_y - plain_y).abs() <= 1.0,
        "a following ::before insertion must not move an earlier float anchor"
    );
    assert!(
        collapsed_y <= compact_y - 20.0,
        "a later raster float should move with the preceding negative gap: {compact_y} -> {collapsed_y}"
    );
    assert!(
        (collapsed_beside.x as f32) >= collapsed_x + compact_display.0 as f32,
        "host text should wrap beside the floated image"
    );
    let collapsed_beside_content_y = collapsed_beside.y - cfg.top_margin() as i32;
    assert!(
        (collapsed_beside_content_y as f32) < collapsed_y + compact_display.1 as f32
            && ((collapsed_beside_content_y + collapsed_beside.height) as f32) > collapsed_y,
        "the first host text should share the float's vertical band"
    );
    assert!(
        (collapsed_below.y as f32)
            >= cfg.top_margin() as f32 + collapsed_y + compact_display.1 as f32,
        "later host text should return below the floated image"
    );
    assert!(
        collapsed_below.y <= compact_below.y - 20,
        "the negative gap should move later host text: {compact_below:?} -> {collapsed_below:?}"
    );
    assert!((compact_beside.x as f32) >= compact_x + compact_display.0 as f32);
    let page = collapsed
        .page_for(&collapsed.fragment("beside").unwrap())
        .unwrap();
    assert_eq!(
        collapsed.illustration_at(
            page,
            cfg.left_margin() as f32 + collapsed_x + 1.0,
            cfg.top_margin() as f32 + collapsed_y + 1.0
        ),
        collapsed_path.as_deref()
    );
}

#[test]
fn nested_inline_table_host_flow_shifts_with_negative_vertical_margins() {
    let cfg = Settings {
        width: 500,
        block_margins: crate::BlockMarginMode::CollapseNegative,
        float_mode: crate::FloatMode::ContentHeight,
        alignment: crate::TextAlignment::Start,
        ..config()
    };
    let html = r#"
        <html><head><style>
        .grid { display:inline-table; width:100%; border-spacing:0 }
        .row { display:table-row }
        .cell { display:table-cell; padding:0; border:0 }
        .cell p { margin:0; padding:0 }
        .inner { display:inline-table; border-collapse:collapse; margin-top:-24px }
        #map { float:left; width:84px; height:150px; margin:0; padding:0; border:0 }
        </style></head><body><table class="grid"><tr class="row"><td class="cell" id="host">
        <p id="first">First host paragraph remains at its original source position.</p>
        <table class="inner"><tr><td id="nested">Nested table text stays selectable.</td></tr></table>
        <p id="second">At the harbor entrance, <img id="map" src="../images/shore.png"/> <span id="beside">Beside</span> the map, readers follow the coastline and mark the harbor entrance. The chart shows a channel, two reefs, a buoy, a narrow inlet, and the sheltered anchorage beyond the headland. Careful notes describe the tide, wind, visibility, and safe route for returning after dusk. <span id="below">Eventually</span> the text continues below the illustration.</p>
        </td></tr></table></body></html>
    "#;
    let compact_html = html.replace("; margin-top:-24px", "");
    let bottom_html = html.replace("margin-top:-24px", "margin-bottom:-8px");
    let combined_html = html.replace("margin-top:-24px", "margin-top:-24px; margin-bottom:-8px");
    let mut compact = render(&compact_html, cfg);
    let mut collapsed = render(html, cfg);
    let mut bottom = render(&bottom_html, cfg);
    let mut combined = render(&combined_html, cfg);
    for probe in [&compact, &collapsed, &bottom, &combined] {
        let Renderer::Parley(chapter) = &probe.renderer else {
            panic!("expected Parley renderer");
        };
        assert!(chapter.uses_joined_notes());
    }
    if let Some(dir) = std::env::var_os("READER_INLINE_BLOCK_SCREENS") {
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        for (name, probe) in [
            ("nested-table-before-gap-compact.png", &mut compact),
            ("nested-table-before-gap-collapsed.png", &mut collapsed),
            ("nested-table-negative-bottom-margin.png", &mut bottom),
            ("nested-table-negative-combined-margins.png", &mut combined),
        ] {
            let anchor = probe.fragment("beside").unwrap();
            let page = probe.page_for(&anchor).unwrap();
            let frame = probe.capture(page).unwrap();
            image::save_buffer(
                dir.join(name),
                &frame,
                cfg.width,
                cfg.height,
                image::ColorType::L8,
            )
            .unwrap();
        }
    }

    let compact_first = placed(&compact, "first", "First").1;
    let collapsed_first = placed(&collapsed, "first", "First").1;
    let compact_nested = placed(&compact, "nested", "Nested").1;
    let collapsed_nested = placed(&collapsed, "nested", "Nested").1;
    let compact_beside = placed(&compact, "beside", "Beside").1;
    let collapsed_beside = placed(&collapsed, "beside", "Beside").1;
    let compact_below = placed(&compact, "below", "Eventually").1;
    let collapsed_below = placed(&collapsed, "below", "Eventually").1;
    let bottom_first = placed(&bottom, "first", "First").1;
    let bottom_nested = placed(&bottom, "nested", "Nested").1;
    let bottom_beside = placed(&bottom, "beside", "Beside").1;
    let bottom_below = placed(&bottom, "below", "Eventually").1;
    let compact_at = placed(&compact, "second", "At").1;
    let bottom_at = placed(&bottom, "second", "At").1;
    let collapsed_at = placed(&collapsed, "second", "At").1;
    let combined_at = placed(&combined, "second", "At").1;
    let combined_first = placed(&combined, "first", "First").1;
    let combined_nested = placed(&combined, "nested", "Nested").1;
    let combined_beside = placed(&combined, "beside", "Beside").1;
    let combined_below = placed(&combined, "below", "Eventually").1;
    assert!(
        (collapsed_first.y - compact_first.y).abs() <= 1,
        "the margin before the child must not move preceding host prose: {compact_first:?} -> {collapsed_first:?}"
    );
    assert!(
        collapsed_nested.y <= compact_nested.y - 20,
        "the negative gap should move the nested grid upward: {compact_nested:?} -> {collapsed_nested:?}"
    );
    assert!(
        collapsed_beside.y <= compact_beside.y - 20,
        "host prose after the nested grid should follow the negative gap: {compact_beside:?} -> {collapsed_beside:?}"
    );
    assert!(
        collapsed_below.y <= compact_below.y - 20,
        "later host prose should retain the shifted source flow: {compact_below:?} -> {collapsed_below:?}"
    );
    assert!(
        (bottom_first.y - compact_first.y).abs() <= 1,
        "a negative bottom margin must leave preceding host prose in place: {compact_first:?} -> {bottom_first:?}"
    );
    assert!(
        (bottom_nested.y - compact_nested.y).abs() <= 1,
        "a bottom margin must not move the nested grid itself: {compact_nested:?} -> {bottom_nested:?}"
    );
    assert!(
        (combined_first.y - compact_first.y).abs() <= 1,
        "combined margins must not move preceding host prose: {compact_first:?} -> {combined_first:?}"
    );
    assert!(
        (combined_nested.y - collapsed_nested.y).abs() <= 1,
        "the bottom margin must not further move the grid after the top margin: {collapsed_nested:?} -> {combined_nested:?}"
    );
    assert!(
        bottom_beside.y <= compact_beside.y - 6,
        "a negative bottom margin should move later host prose upward: {compact_beside:?} -> {bottom_beside:?}"
    );
    assert!(
        bottom_below.y <= compact_below.y - 6,
        "a negative bottom margin should move later paragraphs upward: {compact_below:?} -> {bottom_below:?}"
    );
    assert!(
        (combined_at.y - (collapsed_at.y + bottom_at.y - compact_at.y)).abs() <= 1,
        "top and bottom margins should compose using the bottom margin's measured device-pixel shift: compact={compact_at:?}, bottom={bottom_at:?}, top={collapsed_at:?}, combined={combined_at:?}"
    );
    assert!(
        (combined_beside.y - (collapsed_beside.y + bottom_beside.y - compact_beside.y)).abs() <= 1,
        "the combined margins should compose for prose wrapping beside the float: compact={compact_beside:?}, bottom={bottom_beside:?}, top={collapsed_beside:?}, combined={combined_beside:?}"
    );
    assert!(
        (combined_below.y - (collapsed_below.y + bottom_below.y - compact_below.y)).abs() <= 1,
        "the combined margins should compose for later paragraphs: compact={compact_below:?}, bottom={bottom_below:?}, top={collapsed_below:?}, combined={combined_below:?}"
    );

    let float_position = |probe: &Probe| {
        let Renderer::Parley(chapter) = &probe.renderer else {
            panic!("expected Parley renderer");
        };
        chapter
            .illustrations
            .iter()
            .find(|image| {
                image
                    .path
                    .as_deref()
                    .is_some_and(|path| path.ends_with("shore.png"))
                    && image.x.is_some()
            })
            .expect("the host raster float should remain placed")
            .y as f32
    };
    assert!(
        float_position(&collapsed) <= float_position(&compact) - 20.0,
        "the following raster float should move with the negative gap"
    );
    assert!(
        float_position(&bottom) <= float_position(&compact) - 6.0,
        "the following raster float should move with the negative bottom margin"
    );
    assert!(
        (float_position(&combined)
            - float_position(&collapsed)
            - (float_position(&bottom) - float_position(&compact)))
        .abs()
            <= 1.0
    );
    assert!(collapsed.fragment("nested").is_some());

    let page = collapsed
        .page_for(&collapsed.fragment("beside").unwrap())
        .unwrap();
    let frame = collapsed.capture(page).unwrap();
    if let Some(dir) = std::env::var_os("READER_INLINE_BLOCK_SCREENS") {
        image::save_buffer(
            std::path::PathBuf::from(dir).join("nested-table-negative-gap-before-child.png"),
            &frame,
            cfg.width,
            cfg.height,
            image::ColorType::L8,
        )
        .unwrap();
    }
}

#[test]
fn inline_table_negative_margin_shifts_grid_and_keeps_host_text_selectable() {
    let cfg = Settings {
        width: 900,
        block_margins: crate::BlockMarginMode::CollapseNegative,
        float_mode: crate::FloatMode::ContentHeight,
        alignment: crate::TextAlignment::Start,
        ..config()
    };
    let html = r#"
        <html><head><style>
        .inner { display:inline-table; border-collapse:collapse; margin-top:-24px }
        .inner td { padding:0; border:0 }
        </style></head><body>
        <div id="mixed">Opening host text <table class="inner"><tr><td id="nested">Nested grid</td></tr></table> <span id="closing">closing</span> host text.</div>
        <p id="later">Following host paragraph remains source mapped.</p>
        </body></html>
    "#;
    let compact_html = html.replace("; margin-top:-24px", "");
    let mut compact = render(&compact_html, cfg);
    let mut shifted = render(html, cfg);
    let Renderer::Parley(chapter) = &shifted.renderer else {
        panic!("expected Parley renderer");
    };
    assert!(chapter.uses_joined_notes());

    if let Some(dir) = std::env::var_os("READER_INLINE_BLOCK_SCREENS") {
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        for (name, probe) in [
            ("nested-native-inline-margin-compact.png", &mut compact),
            ("nested-native-inline-margin-shifted.png", &mut shifted),
        ] {
            let opening = word_anchor(probe, "mixed", "Opening");
            let page = probe.page_for(&opening).unwrap();
            let frame = probe.capture(page).unwrap();
            image::save_buffer(
                dir.join(name),
                &frame,
                cfg.width,
                cfg.height,
                image::ColorType::L8,
            )
            .unwrap();
        }
    }

    let compact_opening = placed(&compact, "mixed", "Opening").1;
    let shifted_opening = placed(&shifted, "mixed", "Opening").1;
    let compact_grid = placed(&compact, "nested", "Nested").1;
    let shifted_grid = placed(&shifted, "nested", "Nested").1;
    let compact_closing = placed(&compact, "closing", "closing").1;
    let shifted_closing = placed(&shifted, "closing", "closing").1;
    let compact_later = placed(&compact, "later", "Following").1;
    let shifted_later = placed(&shifted, "later", "Following").1;

    assert!(
        (compact_opening.y + compact_opening.height)
            .abs_diff(compact_grid.y + compact_grid.height)
            <= 3,
        "the compact grid shares the opening prose line: {compact_opening:?} / {compact_grid:?}"
    );
    assert_eq!(
        (shifted_opening.x, shifted_opening.y),
        (compact_opening.x, compact_opening.y),
        "the host text before the inline grid stays on its source line"
    );
    let opening = word_anchor(&shifted, "mixed", "Opening");
    let opening_page = shifted.page_for(&opening).unwrap();
    let frame = shifted.capture(opening_page).unwrap();
    let x0 = shifted_opening.x.max(0) as usize;
    let x1 = (shifted_opening.x + shifted_opening.width).clamp(0, cfg.width as i32) as usize;
    let y0 = shifted_opening.y.max(0) as usize;
    let y1 = (shifted_opening.y + shifted_opening.height).clamp(0, cfg.height as i32) as usize;
    assert!(
        frame
            .chunks_exact(cfg.width as usize)
            .skip(y0)
            .take(y1.saturating_sub(y0))
            .any(|row| row.get(x0..x1).is_some_and(|pixels| pixels.iter().any(|pixel| *pixel < 128))),
        "the source-mapped opening text is painted inside its selected rectangle: {shifted_opening:?}"
    );
    let nested = word_anchor(&shifted, "nested", "Nested");
    let nested_page = shifted.page_for(&nested).unwrap();
    let nested_frame = shifted.capture(nested_page).unwrap();
    let nx0 = shifted_grid.x.max(0) as usize;
    let nx1 = (shifted_grid.x + shifted_grid.width).clamp(0, cfg.width as i32) as usize;
    let ny0 = shifted_grid.y.max(0) as usize;
    let ny1 = (shifted_grid.y + shifted_grid.height).clamp(0, cfg.height as i32) as usize;
    assert!(
        nested_frame
            .chunks_exact(cfg.width as usize)
            .skip(ny0)
            .take(ny1.saturating_sub(ny0))
            .any(|row| row.get(nx0..nx1).is_some_and(|pixels| pixels.iter().any(|pixel| *pixel < 128))),
        "the nested grid text is painted inside its selected rectangle: {shifted_grid:?}"
    );
    assert!(
        shifted_grid.y + shifted_grid.height <= compact_grid.y + compact_grid.height - 20,
        "the nested grid alone moves upward: {compact_grid:?} -> {shifted_grid:?}"
    );
    assert!(
        shifted_closing.y.abs_diff(compact_closing.y) <= 2,
        "following host text stays in place: {compact_closing:?} -> {shifted_closing:?}"
    );
    assert!(
        shifted_later.y.abs_diff(compact_later.y) <= 2,
        "following host flow stays in place: {compact_later:?} -> {shifted_later:?}"
    );
}

#[test]
fn nested_inline_table_host_text_float_wraps_and_keeps_child_mapping() {
    let cfg = Settings {
        width: 500,
        float_mode: crate::FloatMode::ContentHeight,
        alignment: crate::TextAlignment::Start,
        ..config()
    };
    let html = r#"
        <html><head><style>
        .grid { display:inline-table; width:100%; border-spacing:0 }
        .row { display:table-row }
        .cell { display:table-cell; padding:0; border:0 }
        .inner { display:inline-table; border-collapse:collapse }
        p { margin:0; padding:0 }
        .aside { display:block; float:left; width:104px; margin:0 8px 0 0; padding:0 }
        </style></head><body><table class="grid"><tr class="row"><td class="cell" id="host">
        <p id="prose"><span id="aside" class="aside">Float panel text stays selectable while its narrow column occupies several lines beside nearby host prose.</span>
        <span id="beside">Beside the float, the surrounding paragraph continues with enough words to wrap beside the panel and then reclaim the full cell width below it.</span></p>
        <table class="inner"><tr><td id="nested">Nested child table text remains selectable after the host float.</td></tr></table>
        <p id="below">Below the child grid, later host text keeps its own source position and selection mapping.</p>
        </td></tr></table></body></html>
    "#;
    let plain_html = html.replace(
        ".aside { display:block; float:left; width:104px; margin:0 8px 0 0; padding:0 }",
        ".aside { display:block; float:none; width:104px; margin:0 8px 0 0; padding:0 }",
    );
    let mut floated = render(html, cfg);
    let mut plain = render(&plain_html, cfg);
    for probe in [&floated, &plain] {
        let Renderer::Parley(chapter) = &probe.renderer else {
            panic!("expected Parley renderer");
        };
        assert!(chapter.uses_joined_notes());
        assert!(probe.fragment("nested").is_some());
    }

    let float_start = selected_rect(&floated, "aside", "Float");
    let float_end = selected_rect(&floated, "aside", "nearby");
    let beside = selected_rect(&floated, "beside", "Beside");
    let plain_beside = selected_rect(&plain, "beside", "Beside");
    let nested = selected_rect(&floated, "nested", "Nested");
    let below = selected_rect(&floated, "below", "Below");

    assert!(
        beside.x > plain_beside.x + 60,
        "host prose should wrap to the right of the text float: floated={beside:?}, plain={plain_beside:?}"
    );
    assert!(
        beside.y < float_end.y + float_end.height,
        "the first host text should share the text-float vertical band: beside={beside:?}, float end={float_end:?}"
    );
    assert!(
        nested.y >= float_start.y,
        "the source-mapped nested grid should remain after the host float: float={float_start:?}, nested={nested:?}"
    );
    assert!(
        below.y > nested.y,
        "host text following the nested grid should retain its source order: nested={nested:?}, below={below:?}"
    );
}

#[test]
fn nested_inline_table_host_text_float_shifts_child_start_gap() {
    let cfg = Settings {
        width: 500,
        block_margins: crate::BlockMarginMode::CollapseNegative,
        float_mode: crate::FloatMode::ContentHeight,
        alignment: crate::TextAlignment::Start,
        ..config()
    };
    let html = r#"
        <html><head><style>
        .grid { display:inline-table; width:100%; border-spacing:0 }
        .row { display:table-row }
        .cell { display:table-cell; padding:0; border:0 }
        .inner { display:inline-table; width:152px; border-collapse:collapse }
        p { margin:0; padding:0 }
        #first { margin-bottom:-24px }
        .aside { display:block; float:left; width:188px; margin:0 8px 0 0; padding:0 }
        </style></head><body><table class="grid"><tr class="row"><td class="cell" id="host">
        <div id="prose"><div id="aside" class="aside"><p id="first">Float begins before its nested grid.</p>
        <table class="inner"><tr><td id="nested">Nested cell text stays source mapped inside the floated text box.</td></tr></table>
        <p id="after-float">Float content continues after its own nested grid and keeps wrapping.</p></div>
        <p id="beside">Beside this containing float, host prose fills the remaining width and keeps wrapping until the float ends, then returns to the entire cell.</p></div>
        <p id="below">After the host paragraph, later text retains its own selection and source order.</p>
        </td></tr></table></body></html>
    "#;
    let compact_html = html.replace("#first { margin-bottom:-24px }", "#first { margin-bottom:0 }");
    let plain_html = html.replace(
        ".aside { display:block; float:left; width:188px; margin:0 8px 0 0; padding:0 }",
        ".aside { display:block; float:none; width:188px; margin:0 8px 0 0; padding:0 }",
    );
    let compact = render(&compact_html, cfg);
    let shifted = render(html, cfg);
    let plain = render(&plain_html, cfg);
    for probe in [&compact, &shifted, &plain] {
        let Renderer::Parley(chapter) = &probe.renderer else {
            panic!("expected Parley renderer");
        };
        assert!(chapter.uses_joined_notes());
    }

    let compact_first = selected_rect(&compact, "first", "Float");
    let shifted_first = selected_rect(&shifted, "first", "Float");
    let compact_nested = selected_rect(&compact, "nested", "Nested");
    let shifted_nested = selected_rect(&shifted, "nested", "Nested");
    let compact_after = selected_rect(&compact, "after-float", "Float");
    let shifted_after = selected_rect(&shifted, "after-float", "Float");
    let compact_beside = selected_rect(&compact, "beside", "Beside");
    let float_start = selected_rect(&shifted, "aside", "Float");
    let shifted_beside = selected_rect(&shifted, "beside", "Beside");
    let plain_beside = selected_rect(&plain, "beside", "Beside");
    assert!(
        (shifted_first.y - compact_first.y).abs() <= 2,
        "the leading text should remain at the same position: {compact_first:?} -> {shifted_first:?}"
    );
    assert!(
        shifted_nested.y <= compact_nested.y - 20,
        "a negative gap at a nested child's start should move that child with its following flow: {compact_nested:?} -> {shifted_nested:?}"
    );
    assert!(
        shifted_after.y <= compact_after.y - 20,
        "float text after the child grid should follow its negative leading gap: {compact_after:?} -> {shifted_after:?}"
    );
    assert!(
        compact_beside.x > plain_beside.x + 60 && shifted_beside.x > plain_beside.x + 60,
        "host prose should still wrap beside the floated child grid in both layouts: float={float_start:?}, nested={shifted_nested:?}, compact={compact_beside:?}, shifted={shifted_beside:?}, plain={plain_beside:?}"
    );
    assert!(
        shifted_beside.y < shifted_nested.y + shifted_nested.height,
        "host prose should overlap the nested grid's floated band: beside={shifted_beside:?}, nested={shifted_nested:?}"
    );
    assert!(
        shifted_nested.y >= float_start.y,
        "nested grid text should remain inside the floated owner's vertical flow: float={float_start:?}, nested={shifted_nested:?}"
    );
}



#[test]
fn nested_inline_table_host_text_float_shifts_gap_before_following_float() {
    let cfg = Settings {
        width: 500,
        block_margins: crate::BlockMarginMode::CollapseNegative,
        float_mode: crate::FloatMode::ContentHeight,
        alignment: crate::TextAlignment::Start,
        ..config()
    };
    let html = r#"
        <html><head><style>
        .grid { display:inline-table; width:100%; border-spacing:0 }
        .row { display:table-row }
        .cell { display:table-cell; padding:0; border:0 }
        .inner { display:inline-table; width:152px; border-collapse:collapse }
        p { margin:0; padding:0 }
        #first { margin-bottom:-24px }
        .float { display:block; float:left; width:188px; margin:0 8px 0 0; padding:0 }
        </style></head><body><table class="grid"><tr class="row"><td class="cell" id="host">
        <div id="prose"><p id="first">Opening host prose remains in place above the float.</p>
        <p><span id="float" class="float">Float panel text stays selectable while its narrow column occupies several lines beside nearby host prose.</span>
        <span id="beside">Beside the float, host prose continues with enough words to wrap beside the panel and then reclaim the full cell width below it.</span></p>
        <table class="inner"><tr><td id="nested">Nested child table text remains selectable after the host float.</td></tr></table>
        <p id="below">Below the child grid, later host text keeps its own source position and selection mapping.</p></div>
        </td></tr></table></body></html>
    "#;
    let compact_html = html.replace("#first { margin-bottom:-24px }", "#first { margin-bottom:0 }");
    let plain_html = html.replace(
        ".float { display:block; float:left; width:188px; margin:0 8px 0 0; padding:0 }",
        ".float { display:block; float:none; width:188px; margin:0 8px 0 0; padding:0 }",
    );
    let mut compact = render(&compact_html, cfg);
    let mut shifted = render(html, cfg);
    let mut plain = render(&plain_html, cfg);
    for probe in [&compact, &shifted, &plain] {
        let Renderer::Parley(chapter) = &probe.renderer else {
            panic!("expected Parley renderer");
        };
        assert!(chapter.uses_joined_notes());
        assert!(
            !chapter.note_table_fit_failed,
            "the compact table-cell float path should remain active"
        );
    }
    if let Some(dir) = std::env::var_os("READER_INLINE_BLOCK_SCREENS") {
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        for (name, probe) in [
            ("nested-float-gap-before-compact.png", &mut compact),
            ("nested-float-gap-before-shifted.png", &mut shifted),
            ("nested-float-gap-before-plain.png", &mut plain),
        ] {
            let frame = probe.capture(0).unwrap();
            image::save_buffer(
                dir.join(name),
                &frame,
                cfg.width,
                cfg.height,
                image::ColorType::L8,
            )
            .unwrap();
        }
    }

    let compact_first = selected_rect(&compact, "first", "Opening");
    let shifted_first = selected_rect(&shifted, "first", "Opening");
    let compact_float = selected_rect(&compact, "float", "Float");
    let shifted_float = selected_rect(&shifted, "float", "Float");
    let compact_beside = selected_rect(&compact, "beside", "Beside");
    let shifted_beside = selected_rect(&shifted, "beside", "Beside");
    let plain_beside = selected_rect(&plain, "beside", "Beside");
    let nested = selected_rect(&shifted, "nested", "Nested");
    let below = selected_rect(&shifted, "below", "Below");
    assert!(
        shifted_first.y.abs_diff(compact_first.y) <= 2,
        "the text before the float remains fixed: {compact_first:?} -> {shifted_first:?}"
    );
    assert!(
        shifted_float.y <= compact_float.y - 20,
        "the following float moves with its negative leading gap: {compact_float:?} -> {shifted_float:?}"
    );
    assert!(
        compact_beside.x > plain_beside.x + 60 && shifted_beside.x > plain_beside.x + 60,
        "host prose wraps beside the floated child in both layouts: compact={compact_beside:?}, shifted={shifted_beside:?}, plain={plain_beside:?}"
    );
    assert!(below.y > nested.y, "the nested grid remains before later host text");
}

#[test]
fn nested_inline_table_host_text_float_can_own_a_nested_grid() {
    let cfg = Settings {
        width: 500,
        float_mode: crate::FloatMode::ContentHeight,
        alignment: crate::TextAlignment::Start,
        ..config()
    };
    let html = r#"
        <html><head><style>
        .grid { display:inline-table; width:100%; border-spacing:0 }
        .row { display:table-row }
        .cell { display:table-cell; padding:0; border:0 }
        .inner { display:inline-table; width:152px; border-collapse:collapse }
        p { margin:0; padding:0 }
        .aside { display:block; float:left; width:188px; margin:0 8px 0 0; padding:0 }
        </style></head><body><table class="grid"><tr class="row"><td class="cell" id="host">
        <p id="prose"><span id="aside" class="aside">Float begins beside the host prose. <table class="inner"><tr><td id="nested">Nested cell text stays source mapped inside the floated text box.</td></tr></table> Float content continues after its own nested grid.</span>
        <span id="beside">Beside this containing float, host prose fills the remaining width and keeps wrapping until the float ends, then returns to the entire cell.</span></p>
        <p id="below">After the host paragraph, later text retains its own selection and source order.</p>
        </td></tr></table></body></html>
    "#;
    let plain_html = html.replace(
        ".aside { display:block; float:left; width:188px; margin:0 8px 0 0; padding:0 }",
        ".aside { display:block; float:none; width:188px; margin:0 8px 0 0; padding:0 }",
    );
    let mut floated = render(html, cfg);
    let mut plain = render(&plain_html, cfg);
    for probe in [&floated, &plain] {
        let Renderer::Parley(chapter) = &probe.renderer else {
            panic!("expected Parley renderer");
        };
        assert!(chapter.uses_joined_notes());
    }
    let Renderer::Parley(chapter) = &floated.renderer else {
        panic!("expected Parley renderer");
    };
    let (_, float_start) = placed(&floated, "aside", "Float");
    let (_, beside) = placed(&floated, "beside", "Beside");
    let (_, plain_beside) = placed(&plain, "beside", "Beside");
    let (_, nested) = placed(&floated, "nested", "Nested");
    let (_, below) = placed(&floated, "below", "After");

    assert!(
        beside.x > plain_beside.x + 60,
        "host prose should wrap beside a float containing a nested grid: float={float_start:?}, nested={nested:?}, floated={beside:?}, plain={plain_beside:?}"
    );
    assert!(
        beside.y < nested.y + nested.height,
        "host text should overlap the floated nested-grid band: beside={beside:?}, nested={nested:?}"
    );
    assert!(
        nested.y >= float_start.y,
        "nested grid text should remain below the floated owner's anchor: start={float_start:?}, nested={nested:?}"
    );
    assert!(
        below.y > nested.y,
        "following host text should remain after the nested floated grid: nested={nested:?}, below={below:?}"
    );

    let frame = floated.capture(0).unwrap();
    // The host-column gutter at this point was where Parley previously shaped
    // the synthetic table anchor as the visible U+FFFC "OBJ" glyph.
    let marker_region_has_ink = (410..445).any(|y| {
        frame[y * cfg.width as usize + 185..y * cfg.width as usize + 220]
            .iter()
            .any(|pixel| *pixel < 245)
    });
    assert!(
        !marker_region_has_ink,
        "the synthetic nested-table anchor must not paint an object-replacement glyph in host prose"
    );

    if let Some(dir) = std::env::var_os("READER_INLINE_BLOCK_SCREENS") {
        image::save_buffer(
            std::path::PathBuf::from(dir).join("nested-table-float-host.png"),
            &frame,
            cfg.width,
            cfg.height,
            image::ColorType::L8,
        )
        .unwrap();
    }
}

#[test]
fn nested_inline_table_host_text_float_orders_generated_edge_text() {
    let cfg = Settings {
        width: 500,
        float_mode: crate::FloatMode::ContentHeight,
        alignment: crate::TextAlignment::Start,
        ..config()
    };
    let base = r#"
        <html><head><style>
        .grid { display:inline-table; width:100%; border-spacing:0 }
        .row { display:table-row }
        .cell { display:table-cell; padding:0; border:0 }
        .inner { display:inline-table; width:152px; border-collapse:collapse }
        p { margin:0; padding:0 }
        .aside { display:block; float:left; width:188px; margin:0 8px 0 0; padding:0 }
        </style></head><body><table class="grid"><tr class="row"><td class="cell" id="host">
        <p id="prose"><span id="aside" class="aside">Float begins beside the host prose. <table class="inner"><tr><td id="nested">Nested cell text stays source mapped inside the floated text box.</td></tr></table> Float content continues after its own nested grid.</span>
        <span id="beside">Beside this containing float, host prose fills the remaining width and keeps wrapping until the float ends, then returns to the entire cell.</span></p>
        <p id="below">After the host paragraph, later text retains its own selection and source order.</p>
        </td></tr></table></body></html>
    "#;
    let generated_html = base.replace(
        ".aside { display:block; float:left; width:188px; margin:0 8px 0 0; padding:0 }",
        ".aside { display:block; float:left; width:188px; margin:0 8px 0 0; padding:0 }\
         .aside::before { content:'BEFORE '; }\
         .aside::after { content:' AFTER'; }",
    );
    let mut generated = render(&generated_html, cfg);
    let mut baseline = render(base, cfg);
    for probe in [&generated, &baseline] {
        let Renderer::Parley(chapter) = &probe.renderer else {
            panic!("expected Parley renderer");
        };
        assert!(chapter.uses_joined_notes());
    }
    let generated_frame = generated.capture(0).unwrap();
    if let Some(dir) = std::env::var_os("READER_INLINE_BLOCK_SCREENS") {
        image::save_buffer(
            std::path::PathBuf::from(dir).join("nested-table-float-generated-edges.png"),
            &generated_frame,
            cfg.width,
            cfg.height,
            image::ColorType::L8,
        )
        .unwrap();
    }

    let (_, start) = placed(&generated, "aside", "Float");
    let (_, baseline_start) = placed(&baseline, "aside", "Float");
    let (_, nested) = placed(&generated, "nested", "Nested");
    let (_, beside) = placed(&generated, "beside", "containing");
    let (_, below) = placed(&generated, "below", "After");
    assert!(
        start.x > baseline_start.x + 30,
        "generated ::before text should precede mapped child text: generated={start:?}, baseline={baseline_start:?}"
    );
    assert!(
        beside.y < nested.y + nested.height,
        "host prose should still map to the right of the generated, floated nested grid: beside={beside:?}, nested={nested:?}"
    );
    assert!(
        below.y > nested.y,
        "following host text should remain after the pseudo-decorated nested grid: nested={nested:?}, below={below:?}"
    );

    let baseline_frame = baseline.capture(0).unwrap();
    let changed_pixels = generated_frame
        .iter()
        .zip(baseline_frame)
        .filter(|(generated, baseline)| **generated != *baseline)
        .count();
    assert!(
        changed_pixels > 100,
        "generated ::before/::after text should appear in the floated child: changed pixels={changed_pixels}"
    );
}

#[test]
fn nested_inline_table_captions_keep_visual_order_and_source_mapping() {
    let cfg = Settings {
        width: 500,
        float_mode: crate::FloatMode::ContentHeight,
        alignment: crate::TextAlignment::Start,
        ..config()
    };
    let html = r#"
        <html><head><style>
        .outer { display:inline-table; width:100%; border-spacing:0 }
        td { padding:0; border:0; vertical-align:top }
        .inner { width:190px; border:2px solid #000; border-collapse:collapse; margin:0 0 8px 0 }
        .caption { padding:3px; border:1px solid #404040 }
        .caption img { width:14px; height:14px }
        .top-caption { caption-side:top }
        .bottom-caption { caption-side:bottom }
        p { margin:0; padding:0 }
        </style></head><body>
        <table class="outer"><tr><td id="host">
        <p id="intro">Introductory prose comes before the nested tables.</p>
        <table class="inner" id="top-grid">
            <caption class="caption top-caption" id="top-caption"><img id="caption-image" src="../images/shore.png" alt="Caption beacon"/> North panel</caption>
            <tr><td id="top-cell">Top grid data remains selectable.</td></tr>
        </table>
        <table class="inner" id="bottom-grid">
            <caption class="caption bottom-caption" id="bottom-caption">South panel</caption>
            <tr><td id="bottom-cell">Bottom grid data remains selectable.</td></tr>
        </table>
        <p id="tail">Closing prose follows both nested tables.</p>
        </td></tr></table></body></html>
    "#;

    let mut probe = render(html, cfg);
    let Renderer::Parley(chapter) = &probe.renderer else {
        panic!("expected Parley renderer");
    };
    assert!(
        chapter.uses_joined_notes(),
        "caption fixture must exercise compact joined-table layout"
    );
    assert!(
        !chapter.note_table_fit_failed,
        "caption fixture must not fall back from compact table layout"
    );

    let intro = placed(&probe, "intro", "Introductory").1;
    let top_caption_anchor = word_anchor(&probe, "top-caption", "North");
    let top_caption = placed(&probe, "top-caption", "North").1;
    let top_cell = placed(&probe, "top-cell", "Top").1;
    let bottom_caption_anchor = word_anchor(&probe, "bottom-caption", "South");
    let bottom_caption = placed(&probe, "bottom-caption", "South").1;
    let bottom_cell = placed(&probe, "bottom-cell", "Bottom").1;
    let tail = placed(&probe, "tail", "Closing").1;

    let frame = probe.capture(0).unwrap();
    let Renderer::Parley(chapter) = &probe.renderer else {
        panic!("expected Parley renderer");
    };
    let caption_image = chapter
        .illustrations
        .iter()
        .find(|image| image.label == "Caption beacon")
        .expect("the caption image should remain owned by its caption row");
    assert!(caption_image.painted, "the caption image should be visible");
    assert!(
        caption_image
            .path
            .as_deref()
            .is_some_and(|path| path.ends_with("shore.png")),
        "the caption should resolve its bundled EPUB raster"
    );
    assert!(caption_image.x.is_some());
    assert!(caption_image.render_line.is_some());
    let pixel = |x: usize, y: usize| frame[y * cfg.width as usize + x];
    let image_x = (cfg.margin as i32 + caption_image.x.unwrap()) as usize;
    let image_y = (cfg.top_margin() as f32 + caption_image.y).round() as usize;
    let image_width = caption_image.display.0 as usize;
    let image_height = caption_image.display.1 as usize;
    assert!(
        (image_y..image_y + image_height)
            .any(|y| (image_x..image_x + image_width).any(|x| pixel(x, y) < 255)),
        "the caption image should paint pixels inside its inline box"
    );
    let top_caption_mid = (top_caption.y + top_caption.height / 2) as usize;
    let top_cell_mid = (top_cell.y + top_cell.height / 2) as usize;
    let bottom_cell_mid = (bottom_cell.y + bottom_cell.height / 2) as usize;
    let bottom_caption_mid = (bottom_caption.y + bottom_caption.height / 2) as usize;
    let side_x = (0..top_caption.x as usize)
        .rev()
        .find(|&x| pixel(x, top_caption_mid) == 64)
        .expect("the caption should retain its gray left border");
    assert_eq!(
        pixel(side_x, top_caption_mid),
        64,
        "the caption's own gray border should remain outside the black table frame"
    );
    assert_eq!(
        pixel(side_x, top_cell_mid),
        0,
        "the table's black side frame should begin at the data grid"
    );
    assert_eq!(pixel(side_x, bottom_cell_mid), 0);
    assert_eq!(
        pixel(side_x, bottom_caption_mid),
        64,
        "a bottom caption should follow the table frame as a separate box"
    );

    let mut separate = render(
        &html.replace(
            "border-collapse:collapse",
            "border-collapse:separate; border-spacing:0",
        ),
        cfg,
    );
    let separate_caption = placed(&separate, "top-caption", "North").1;
    let separate_cell = placed(&separate, "top-cell", "Top").1;
    let separate_frame = separate.capture(0).unwrap();
    let separate_pixel = |x: usize, y: usize| separate_frame[y * cfg.width as usize + x];
    let separate_cell_mid = (separate_cell.y + separate_cell.height / 2) as usize;
    let separate_caption_mid = (separate_caption.y + separate_caption.height / 2) as usize;
    let separate_caption_side_x = (0..separate_caption.x as usize)
        .rev()
        .find(|&x| separate_pixel(x, separate_caption_mid) == 64)
        .expect("the separate caption should retain its gray border");
    let separate_side_x = (0..separate_cell.x as usize)
        .rev()
        .find(|&x| separate_pixel(x, separate_cell_mid) == 0)
        .expect("the separate table frame should border the data grid");
    assert_eq!(
        separate_pixel(separate_caption_side_x, separate_caption_mid),
        64
    );
    assert_eq!(separate_pixel(separate_side_x, separate_cell_mid), 0);
    assert_ne!(
        separate_pixel(separate_side_x, separate_caption_mid),
        0,
        "the separate table frame should not enclose its top caption"
    );
    if let Some(dir) = std::env::var_os("READER_INLINE_BLOCK_SCREENS") {
        image::save_buffer(
            std::path::PathBuf::from(dir).join("nested-inline-table-captions.png"),
            &frame,
            cfg.width,
            cfg.height,
            image::ColorType::L8,
        )
        .unwrap();
    }

    assert!(
        intro.y < top_caption.y,
        "intro={intro:?}, caption={top_caption:?}"
    );
    assert!(
        top_caption.y < top_cell.y,
        "top caption must remain above its grid: caption={top_caption:?}, cell={top_cell:?}"
    );
    assert!(
        bottom_cell.y < bottom_caption.y,
        "bottom caption must follow its grid: cell={bottom_cell:?}, caption={bottom_caption:?}"
    );
    assert!(
        tail.y > bottom_caption.y,
        "host prose must follow the bottom caption: caption={bottom_caption:?}, tail={tail:?}"
    );
    assert_eq!(
        probe.restore_anchor(&top_caption_anchor),
        Some(top_caption_anchor)
    );
    assert_eq!(
        probe.restore_anchor(&bottom_caption_anchor),
        Some(bottom_caption_anchor)
    );
}

#[test]
fn nested_inline_table_caption_preserves_block_image_and_paragraph_flow() {
    let cfg = Settings {
        width: 500,
        float_mode: crate::FloatMode::ContentHeight,
        alignment: crate::TextAlignment::Start,
        ..config()
    };
    let html = r#"
        <html><head><style>
        .outer { display:inline-table; width:100%; border-spacing:0 }
        td { padding:0; border:0; vertical-align:top }
        .inner { width:240px; border:2px solid #000; border-collapse:collapse }
        .caption { padding:3px; border:1px solid #404040; caption-side:top }
        p { margin:0; padding:0 }
        #caption-lead { margin-bottom:12px }
        #image-block { margin-top:7px; margin-bottom:9px }
        #caption-copy { margin-top:5px }
        </style></head><body>
        <table class="outer"><tr><td id="host">
        <p id="intro">Text before the nested table.</p>
        <table class="inner">
            <caption class="caption" id="caption">
                <p id="caption-lead">North panel introduces the map.</p>
                <p id="image-block"><img id="caption-image" src="../images/shore.png" alt="Multi-block map" style="display:block;width:40px;height:24px"/></p>
                <p id="caption-copy">The map follows its introductory text.</p>
            </caption>
            <tr><td id="cell">Grid content remains selectable.</td></tr>
        </table>
        <p id="tail">Text after the nested table.</p>
        </td></tr></table></body></html>
    "#;

    let mut probe = render(html, cfg);
    let lead = placed(&probe, "caption-lead", "North").1;
    let caption_anchor = word_anchor(&probe, "caption-copy", "map");
    let copy = placed(&probe, "caption-copy", "map").1;
    let cell = placed(&probe, "cell", "Grid").1;
    let tail = placed(&probe, "tail", "Text").1;
    let frame = probe.capture(0).unwrap();
    let Renderer::Parley(chapter) = &probe.renderer else {
        panic!("expected Parley renderer");
    };
    assert!(chapter.uses_joined_notes());
    assert!(!chapter.note_table_fit_failed);
    let image = chapter
        .illustrations
        .iter()
        .find(|image| image.label == "Multi-block map")
        .expect("the image-only caption paragraph should remain owned by the caption");
    assert!(image.painted);
    assert!(
        image
            .path
            .as_deref()
            .is_some_and(|path| path.ends_with("shore.png"))
    );
    let image_x = cfg.margin as f32 + image.x.expect("caption image x") as f32;
    let image_y = cfg.top_margin() as f32 + image.y;
    let image_bottom = image_y + image.display.1 as f32;
    assert!(
        (lead.y as f32) < image_y,
        "caption lead text should precede the block image: lead={lead:?}, image_y={image_y}"
    );
    assert!(
        copy.y as f32 >= image_bottom + 6.0,
        "the following caption paragraph should start after its block image and preserved margin: copy={copy:?}, image_y={image_y}, image_height={}",
        image.display.1
    );
    assert!(
        cell.y as f32 > copy.y as f32 && tail.y as f32 > cell.y as f32,
        "caption text, the grid, and following host text should retain source order: copy={copy:?}, cell={cell:?}, tail={tail:?}"
    );
    let image_left = image_x.round() as usize;
    let image_top = image_y.round() as usize;
    let image_width = image.display.0 as usize;
    let image_height = image.display.1 as usize;
    let mut image_darkest_pixel = 255;
    for y in image_top..image_top + image_height {
        for x in image_left..image_left + image_width {
            image_darkest_pixel = image_darkest_pixel.min(frame[y * cfg.width as usize + x]);
        }
    }
    let image_center_y = image_top + image_height / 2;
    let caption_background =
        frame[image_center_y * cfg.width as usize + image_left + image_width + 5];
    assert!(
        image_darkest_pixel < caption_background,
        "the raster should contribute darker pixels than the caption fill: image_min={image_darkest_pixel}, caption_fill={caption_background}"
    );
    assert_eq!(
        probe.restore_anchor(&caption_anchor),
        Some(caption_anchor.clone()),
        "caption text after the image should retain its source anchor"
    );
    let page = probe.page_for(&caption_anchor).unwrap();
    assert_eq!(
        probe.illustration_at(page, image_x + 1.0, image_y + 1.0),
        image.path.as_deref(),
        "the image hit target should stay mapped to the bundled raster"
    );
    if let Some(dir) = std::env::var_os("READER_INLINE_BLOCK_SCREENS") {
        image::save_buffer(
            std::path::PathBuf::from(dir).join("nested-inline-table-caption-block-image.png"),
            &frame,
            cfg.width,
            cfg.height,
            image::ColorType::L8,
        )
        .unwrap();
    }
}

#[test]
fn nested_inline_table_caption_floats_raster_beside_source_mapped_text() {
    let cfg = Settings {
        width: 500,
        float_mode: crate::FloatMode::ContentHeight,
        alignment: crate::TextAlignment::Start,
        ..config()
    };
    let html = r#"
        <html><head><style>
        .outer { display:inline-table; width:100%; border-spacing:0 }
        td { padding:0; border:0; vertical-align:top }
        .inner { width:240px; border:2px solid #000; border-collapse:collapse }
        .caption { padding:3px; border:1px solid #404040; caption-side:top }
        p { margin:0; padding:0 }
        #caption-float { float:left; width:48px; height:64px; margin:0 10px 8px 0 }
        </style></head><body>
        <table class="outer"><tr><td id="host">
        <p id="intro">Text before the nested table.</p>
        <table class="inner">
            <caption class="caption" id="caption">
                <p id="caption-copy"><img id="caption-float" src="../images/shore.png" alt="Caption float"/><span id="beside">By</span> the map, readers follow the coastline, mark the harbor entrance, and record the tide, wind, visibility, and safe return route in their field notes. Careful observations describe each reef, buoy, inlet, channel, and sheltered anchorage. <span id="below">Eventually</span> the text continues after the map.
                </p>
            </caption>
            <tr><td id="cell">Grid content remains selectable.</td></tr>
        </table>
        <p id="tail">Text after the nested table.</p>
        </td></tr></table></body></html>
    "#;

    let mut probe = render(html, cfg);
    let beside = placed(&probe, "beside", "By").1;
    let below = placed(&probe, "below", "Eventually").1;
    let cell = placed(&probe, "cell", "Grid").1;
    let tail = placed(&probe, "tail", "Text").1;
    let caption_anchor = word_anchor(&probe, "caption-copy", "By");
    let frame = probe.capture(0).unwrap();
    let Renderer::Parley(chapter) = &probe.renderer else {
        panic!("expected Parley renderer");
    };
    assert!(chapter.uses_joined_notes());
    assert!(!chapter.note_table_fit_failed);
    let image = chapter
        .illustrations
        .iter()
        .find(|image| image.label == "Caption float")
        .expect("the floated caption raster should remain attached to its caption");
    assert!(image.painted);
    assert!(
        image
            .path
            .as_deref()
            .is_some_and(|path| path.ends_with("shore.png"))
    );
    let image_x = cfg.margin as f32 + image.x.expect("caption float x") as f32;
    let image_y = cfg.top_margin() as f32 + image.y;
    let image_right = image_x + image.display.0 as f32 + 10.0;
    let image_bottom = image_y + image.display.1 as f32;
    assert!(
        beside.x as f32 >= image_right,
        "the first caption line should wrap beside the floated image: beside={beside:?}, image_right={image_right}"
    );
    assert!(
        (beside.y as f32) < image_bottom && (beside.y + beside.height) as f32 > image_y,
        "the source-mapped caption word should overlap the float vertically: beside={beside:?}, image_y={image_y}, image_bottom={image_bottom}"
    );
    assert!(
        below.y as f32 >= image_bottom && cell.y > below.y && tail.y > cell.y,
        "later caption text, the data grid and host prose should remain ordered: below={below:?}, cell={cell:?}, tail={tail:?}, image_bottom={image_bottom}"
    );
    assert_eq!(
        probe.restore_anchor(&caption_anchor),
        Some(caption_anchor.clone()),
        "caption text beside the float should retain its source anchor"
    );
    let page = probe.page_for(&caption_anchor).unwrap();
    assert_eq!(
        probe.illustration_at(page, image_x + 1.0, image_y + 1.0),
        image.path.as_deref(),
        "the caption float keeps its image hit target"
    );
    if let Some(dir) = std::env::var_os("READER_INLINE_BLOCK_SCREENS") {
        image::save_buffer(
            std::path::PathBuf::from(dir).join("nested-inline-table-caption-float.png"),
            &frame,
            cfg.width,
            cfg.height,
            image::ColorType::L8,
        )
        .unwrap();
    }
}

#[test]
fn generated_cell_text_contributes_to_inline_table_intrinsic_width() {
    let cfg = config();
    let html = r#"
        <html><head><style>
        .grid { display:inline-table; border-collapse:collapse }
        .row { display:table-row }
        .cell { display:table-cell }
        .cell::before { content:"A deliberately wide generated label reserves cell width" }
        </style></head><body><p>
        Before <span class="grid"><span class="row"><span class="cell">Cell</span></span></span>
        <span id="after">After</span>
        </p></body></html>
    "#;
    let generated = render(html, cfg);
    let plain = render(
        &html.replace(
            ".cell::before { content:\"A deliberately wide generated label reserves cell width\" }",
            ".cell::before { content:normal }",
        ),
        cfg,
    );

    let generated_after = placed(&generated, "after", "After").1;
    let plain_after = placed(&plain, "after", "After").1;
    assert!(
        generated_after.y > plain_after.y
            || generated_after.y == plain_after.y && generated_after.x > plain_after.x,
        "cell-owned generated text must advance following text in reading order"
    );
}

#[test]
fn generated_box_inside_nested_inline_table_keeps_compact_source_mapped_flow() {
    let cfg = config();
    let html = r#"
        <html><head><style>
        .outer, .inner { display:inline-table; border-collapse:collapse }
        #badge::before {
            content:"A deliberately wide generated label reserves nested cell width";
            display:inline-block; padding:5px; border:3px solid #404040; background:#a0a0a0
        }
        </style></head><body><table class="outer"><tr><td>
        <p>Host start</p>
        <table class="inner"><tr><td><span id="badge">Cell</span></td></tr></table>
        <p id="after">Host end</p>
        </td></tr></table></body></html>
    "#;
    let mut decorated = render(html, cfg);
    let mut plain = render(
        &html.replace(
            "padding:5px; border:3px solid #404040; background:#a0a0a0",
            "padding:0; border:0; background:transparent",
        ),
        cfg,
    );
    let Renderer::Parley(chapter) = &decorated.renderer else {
        panic!("expected Parley renderer");
    };
    assert!(chapter.uses_joined_notes());
    // Baseline alignment can keep the source text at the same screen y while
    // the pseudo inline-block occupies a taller line. Verify the hit-tested
    // source mapping and the painted box instead of assuming the glyph itself
    // must move down.
    let _ = placed(&decorated, "badge", "Cell");
    let _ = placed(&plain, "badge", "Cell");
    let decorated_frame = decorated.capture(0).unwrap();
    let plain_frame = plain.capture(0).unwrap();
    assert!(
        decorated_frame
            .iter()
            .zip(plain_frame)
            .filter(|(a, b)| **a != *b)
            .count()
            > 200,
        "the nested pseudo box's background and border should be painted"
    );
}

#[test]
fn generated_box_in_host_prose_paints_around_nested_inline_table() {
    let cfg = config();
    let html = r#"
        <html><head><style>
        .outer, .inner { display:inline-table; border-collapse:collapse }
        .row { display:table-row }
        .cell { display:table-cell }
        ul { margin:0; padding:0; list-style-position:outside }
        #host-badge::before {
            content:"A deliberately wide host generated label";
            display:block; padding:5px; border:3px solid #404040; background:#a0a0a0
        }
        </style></head><body><p>
        Before <span class="outer"><span class="row"><span class="cell">
        <ul><li id="host-badge">Host start
        <span class="inner"><span class="row"><span class="cell">Child cell</span></span></span>
        Host end</li></ul>
        </span></span></span> <span id="after">After</span>
        </p></body></html>
    "#;
    let mut decorated = render(html, cfg);
    let mut plain = render(
        &html.replace(
            "padding:5px; border:3px solid #404040; background:#a0a0a0",
            "padding:0; border:0; background:transparent",
        ),
        cfg,
    );
    let Renderer::Parley(chapter) = &decorated.renderer else {
        panic!("expected Parley renderer");
    };
    assert!(
        chapter.uses_joined_notes(),
        "a host-prose pseudo box should stay in the compact nested-grid path"
    );
    assert_eq!(chapter.markers.len(), 1);
    assert!(chapter.markers[0].painted);
    let (_, host_start) = placed(&decorated, "host-badge", "Host");
    assert!(
        chapter.markers[0].top < host_start.y as f32,
        "the list marker should stay aligned with the generated block before host prose"
    );
    let decorated_after = placed(&decorated, "after", "After").1;
    let plain_after = placed(&plain, "after", "After").1;
    assert!(
        decorated_after.height > plain_after.height,
        "the generated block should increase the inline table's occupied line height: decorated={decorated_after:?}, plain={plain_after:?}"
    );
    let decorated_frame = decorated.capture(0).unwrap();
    let plain_frame = plain.capture(0).unwrap();
    assert!(
        decorated_frame
            .iter()
            .zip(plain_frame)
            .filter(|(a, b)| **a != *b)
            .count()
            > 200,
        "the projected host pseudo box should paint its background and border"
    );
}

#[test]
fn inline_table_paints_outside_marker_for_empty_list_item() {
    let html = r#"
        <html><head><style>
        table { display:inline-table; border-collapse:collapse }
        td { padding:4px }
        </style></head><body><p>
        <table><tr><td><ul><li></li></ul></td><td>Beside it</td></tr></table>
        </p></body></html>
    "#;
    let probe = render(html, config());
    let Renderer::Parley(chapter) = &probe.renderer else {
        panic!("expected Parley renderer");
    };
    assert_eq!(chapter.markers.len(), 1);
    assert!(chapter.markers[0].painted);
}

#[test]
fn nested_inline_table_markers_keep_separate_indentation_gutters() {
    let html = r#"
        <html><head><style>
        table { display:inline-table; border-collapse:collapse }
        td { padding:4px }
        </style></head><body><p>
        <table><tr><td><ol><li>Parent<ul><li>Nested child</li></ul></li></ol></td></tr></table>
        </p></body></html>
    "#;
    let probe = render(html, config());
    let Renderer::Parley(chapter) = &probe.renderer else {
        panic!("expected Parley renderer");
    };
    assert_eq!(chapter.markers.len(), 2);
    assert!(
        chapter.markers[0].x < chapter.markers[1].x,
        "the nested marker should sit between the outer marker and the text"
    );

    let rtl_html = html.replace("<body>", "<body dir=\"rtl\">");
    let rtl_probe = render(&rtl_html, config());
    let Renderer::Parley(rtl_chapter) = &rtl_probe.renderer else {
        panic!("expected Parley renderer");
    };
    assert_eq!(rtl_chapter.markers.len(), 2);
    assert!(
        rtl_chapter.markers[0].x > rtl_chapter.markers[1].x,
        "the nested marker should mirror toward the text in RTL layout"
    );
}

#[test]
fn wide_inline_table_marker_gutters_keep_natural_width_and_source_mapping() {
    let mut html = String::from(
        "<html><head><style>table{display:inline-table;width:780px;table-layout:fixed;border-collapse:collapse}td{display:table-cell;padding:0}ol{margin:0;padding:0;list-style-position:outside}li{font-size:20px;margin:0;padding:0}</style></head><body><p>Before <table><tr><td>",
    );
    html.push_str("<ol>");
    for depth in 0..12 {
        html.push_str(&format!("<li>Level {depth}<ol>"));
    }
    html.push_str("<li><span id='deep'>MAPPED source text</span></li>");
    for _ in 0..12 {
        html.push_str("</ol></li>");
    }
    html.push_str("</ol></td></tr></table> after.</p></body></html>");

    let probe = render(&html, config());
    let Renderer::Parley(chapter) = &probe.renderer else {
        panic!("expected Parley renderer");
    };
    assert!(chapter.uses_joined_notes());
    assert_eq!(
        chapter.markers.len(),
        13,
        "outside marker placement failed; fit_failed={}, paragraphs={:?}",
        chapter.note_table_fit_failed,
        chapter
            .paragraphs
            .iter()
            .map(|paragraph| (
                paragraph.key,
                paragraph.y,
                paragraph.bottom,
                paragraph.layout.height(),
                paragraph.joined_note.as_ref().map(|note| note.text.clone())
            ))
            .collect::<Vec<_>>()
    );
    assert!(chapter.markers.iter().all(|marker| marker.painted));
    let marker_left = chapter
        .markers
        .iter()
        .map(|marker| marker.x)
        .fold(f32::INFINITY, f32::min);
    let marker_right = chapter
        .markers
        .iter()
        .map(|marker| marker.x)
        .fold(f32::NEG_INFINITY, f32::max);
    let marker_span = marker_right - marker_left;
    assert!(
        marker_span > 780.0 * 0.49,
        "nested outside markers should retain their natural combined gutter"
    );
    placed(&probe, "deep", "MAPPED");
}

#[test]
fn grouped_inline_table_child_keeps_its_detached_initial_and_selection_geometry() {
    let html = r#"
        <html><head><style>
        .grid { display:inline-table; border-collapse:collapse }
        .row { display:table-row }
        .first { display:inline-block; width:210px; border:1px solid #333 }
        p::first-letter { font-size:250%; font-weight:bold }
        .second { display:inline-block; width:100px }
        </style></head><body><p>
        <span class="grid"><span class="row"><span class="first" id="first">Children continue beside the enlarged initial with enough words to wrap over multiple lines.</span><span class="second" id="second">Sibling</span></span></span>
        </p></body></html>
    "#;
    let settings = Settings {
        inline_block_mode: crate::InlineBlockMode::BoxSizing,
        float_mode: crate::FloatMode::ContentHeight,
        ..config()
    };
    let probe = render(html, settings);
    let plain = render(
        &html.replace("p::first-letter { font-size:250%; font-weight:bold }", ""),
        settings,
    );
    let start = probe.fragment("first").unwrap();
    let initial_end = Anchor {
        offset: start.offset + 1,
        ..start.clone()
    };
    let initial_selection = probe.select_range(&start, &initial_end).unwrap();
    assert_eq!(initial_selection.text, "C");
    let page = probe.page_for(&start).unwrap();
    let initial = probe.selection_rects(page, &initial_selection)[0];
    let word_end = Anchor {
        offset: start.offset + "Children".len(),
        ..start.clone()
    };
    let body_start = Anchor {
        offset: start.offset + 1,
        ..start.clone()
    };
    let body_selection = probe.select_range(&body_start, &word_end).unwrap();
    assert_eq!(body_selection.text, "hildren");
    let body = probe.selection_rects(page, &body_selection)[0];
    let plain_start = plain.fragment("first").unwrap();
    let plain_end = Anchor {
        offset: plain_start.offset + 1,
        ..plain_start.clone()
    };
    let plain_selection = plain.select_range(&plain_start, &plain_end).unwrap();
    let plain_page = plain.page_for(&plain_start).unwrap();
    let plain_initial = plain.selection_rects(plain_page, &plain_selection)[0];
    assert!(
        initial.height > plain_initial.height * 2,
        "the detached initial should retain its enlarged selectable geometry; styled={initial:?}, plain={plain_initial:?}"
    );
    assert!(body.x >= initial.x + initial.width - 2);
}

#[test]
fn inline_table_after_earlier_paragraphs_keeps_separate_occupancy_ranges() {
    let html = r#"
        <html><body>
        <p>Opening paragraph before the compact table.</p>
        <p>Another paragraph before the compact table.</p>
        <p>Before <table style="display:inline-table;border-collapse:collapse">
        <tr><td id="compact-cell">Cell text</td></tr></table> after.</p>
        </body></html>
    "#;
    let mut probe = render(html, config());
    let (_, cell) = placed(&probe, "compact-cell", "Cell");
    assert!(cell.width > 0);
    assert_eq!(probe.matches("Opening paragraph").len(), 1);
    assert_eq!(probe.matches("Another paragraph").len(), 1);
}

#[test]
fn inline_table_keeps_seventeen_columns_in_the_surrounding_paragraph() {
    let cfg = config();
    let cells = (0..17)
        .map(|index| format!("<td id=\"cell-{index}\">C{index}</td>"))
        .collect::<String>();
    let html = format!(
        "<html><body><p><span id=\"before\">Before</span> <table style=\"display:inline-table;border-collapse:collapse\"><tr>{cells}</tr></table> <span id=\"after\">After</span></p></body></html>"
    );
    let mut reader = render(&html, cfg);
    let before = placed(&reader, "before", "Before").1;
    let after = placed(&reader, "after", "After").1;
    let mut table_y = None;
    let mut previous_x = None;
    for index in 0..17 {
        let (_, cell) = placed(&reader, &format!("cell-{index}"), &format!("C{index}"));
        assert!(cell.y >= before.y, "column {index} precedes its host text");
        if let Some(y) = table_y {
            assert_eq!(cell.y, y, "column {index} escaped inline co-flow");
        } else {
            table_y = Some(cell.y);
            if cell.y == before.y {
                assert!(
                    cell.x > before.x,
                    "inline table follows host text on its line"
                );
            }
        }
        if let Some(x) = previous_x {
            assert!(cell.x > x, "column {index} is out of visual order");
        }
        previous_x = Some(cell.x);
    }
    let table_y = table_y.unwrap();
    let last_x = previous_x.unwrap();
    if after.y == table_y {
        assert!(
            last_x < after.x,
            "following text stays after the inline table"
        );
    } else {
        assert!(
            after.y > table_y,
            "following text wraps below the inline table"
        );
    }
}

#[test]
fn inline_table_keeps_seventeen_rows_in_the_surrounding_paragraph() {
    let cfg = Settings {
        height: 1606,
        ..config()
    };
    let rows = (0..17)
        .map(|index| format!("<tr><td id=\"row-{index}\">R{index}</td></tr>"))
        .collect::<String>();
    let html = format!(
        "<html><body><p><span id=\"before\">Before</span> <table style=\"display:inline-table;border-collapse:collapse\">{rows}</table> <span id=\"after\">After</span></p></body></html>"
    );
    let mut reader = render(&html, cfg);
    let (before_anchor, before) = placed(&reader, "before", "Before");
    let (after_anchor, after) = placed(&reader, "after", "After");
    let Renderer::Parley(chapter) = &reader.renderer else {
        panic!("expected Parley renderer");
    };
    assert!(chapter.uses_joined_notes());
    assert!(
        !chapter.note_table_fit_failed,
        "the 17-row inline table must use the compact table plan"
    );
    let paragraph = chapter
        .paragraphs
        .iter()
        .find(|paragraph| paragraph.joined_note.is_some())
        .unwrap();
    let mut previous = None;
    let mut last_row = None;
    for index in 0..17 {
        let word = format!("R{index}");
        let (anchor, row) = placed(&reader, &format!("row-{index}"), &word);
        let position = (reader.page_for(&anchor).unwrap(), row.y);
        if let Some(previous_position) = previous {
            assert!(
                position > previous_position,
                "row {index} did not advance in reading order"
            );
        }
        previous = Some(position);
        if index == 16 {
            let mut end = anchor.clone();
            end.offset += word.len();
            let selection = reader.select_range(&anchor, &end).unwrap();
            last_row = Some((position.0, reader.selection_rects(position.0, &selection)));
        }
    }
    let (last_page, last_row) = last_row.unwrap();
    assert_eq!(last_page, reader.page_for(&before_anchor).unwrap());
    assert_eq!(last_page, reader.page_for(&after_anchor).unwrap());
    let pixels = reader.capture(0).unwrap();
    let ink_bottom = |rect: &crate::selection::HighlightRect| {
        let x = usize::try_from(rect.x).unwrap();
        let x_end = x
            .saturating_add(usize::try_from(rect.width).unwrap())
            .min(900);
        let y = usize::try_from(rect.y).unwrap();
        let y_end = y
            .saturating_add(usize::try_from(rect.height).unwrap())
            .min(1606);
        (y..y_end)
            .rev()
            .find(|&row| (x..x_end).any(|column| pixels[row * 900 + column] < 160))
            .expect("selected inline-table text has visible ink")
    };
    let baseline = last_row
        .iter()
        .map(ink_bottom)
        .max()
        .expect("the final table cell has selected text");
    assert_eq!(
        ink_bottom(&before),
        baseline,
        "preceding prose shares the table's last-row baseline"
    );
    assert_eq!(
        ink_bottom(&after),
        baseline,
        "following prose shares the table's last-row baseline"
    );
}

#[test]
fn repaired_css_table_cell_borders_paint_without_moving_text() {
    let cfg = config();
    let html = r#"
        <html><head><style>
        .grid { display:table; width:100%; border-collapse:collapse }
        .row { display:table-row }
        .cell { display:table-cell }
        #right { border-left:4px solid #404040 }
        </style></head><body><div class="grid"><div class="row">
        <div class="cell" id="left">East berth</div><div class="cell" id="right">West berth</div>
        </div></div></body></html>"#;
    let mut ink = render(html, cfg);
    let mut clear = render(&html.replace("#404040", "transparent"), cfg);
    let (_, text) = placed(&ink, "right", "West");
    assert_eq!(text, placed(&clear, "right", "West").1);

    let frame = ink.capture(0).unwrap();
    let plain = clear.capture(0).unwrap();
    let y = text.y + text.height / 2;
    assert_eq!(sample(&frame, cfg, text.x - 1, y), 64);
    assert!(frame.iter().zip(&plain).any(|(a, b)| a != b));
}

#[test]
fn mixed_table_cell_block_children_reserve_and_paint_horizontal_borders() {
    let cfg = config();
    let html = r#"
        <html><head><style>
        .grid { display:inline-table; width:760px; border-collapse:collapse }
        .row { display:table-row }
        .cell { display:table-cell }
        #note { display:block; margin:0; padding:0 8px;
            border-left:4px solid #404040; border-right:4px solid #404040 }
        </style></head><body><p>
        <span class="grid"><span class="row"><span class="cell">
        <div id="note">A block child inside a compact table cell keeps its horizontal borders while its text wraps across several lines, and selection still follows the canonical source text.</div>
        </span></span></span>
        </p></body></html>"#;
    let mut bordered = render(html, cfg);
    let mut plain = render(
        &html.replace(
            "border-left:4px solid #404040; border-right:4px solid #404040",
            "border:0",
        ),
        cfg,
    );
    let (_, text) = placed(&bordered, "note", "A");
    let (_, plain_text) = placed(&plain, "note", "A");
    assert_eq!(text.y, plain_text.y);
    assert_eq!(text.x, plain_text.x + 4);

    let left_border_x = match &bordered.renderer {
        Renderer::Parley(chapter) => {
            let paragraph = chapter
                .paragraphs
                .iter()
                .find(|paragraph| paragraph.inline_text.is_some())
                .unwrap();
            let child = &paragraph.inline_text.as_ref().unwrap().boxes[0];
            let border = child
                .inner_decoration_fragments()
                .into_iter()
                .find(|fragment| fragment.border[3].width > 0)
                .expect("the block child's left border is mapped to its cell layout");
            (cfg.margin as f32 + paragraph.x + child.x + border.x0).floor() as i32 + 1
        }
        _ => unreachable!("the simulator uses the Parley renderer"),
    };
    let frame = bordered.capture(0).unwrap();
    let plain_frame = plain.capture(0).unwrap();
    let y = text.y + text.height / 2;
    assert_eq!(sample(&frame, cfg, left_border_x, y), 64);
    assert_ne!(
        sample(&frame, cfg, left_border_x, y),
        sample(&plain_frame, cfg, left_border_x, y)
    );
}

#[test]
fn mixed_table_cell_block_children_keep_bounded_signed_horizontal_margins() {
    let cfg = config();
    let html = r#"
        <html><head><style>
        .grid { display:inline-table; width:760px; border-collapse:collapse }
        .row { display:table-row }
        .cell { display:table-cell }
        #note { display:block; margin-left:-8px; margin-right:-8px; padding:0 12px;
            border-left:4px solid #404040; border-right:4px solid #404040 }
        </style></head><body><p>
        <span class="grid"><span class="row"><span class="cell">
        <div id="note">A source-mapped block child keeps its signed horizontal margins through wrapped table-cell layout, selection geometry, and full-width border painting.</div>
        </span></span></span>
        </p></body></html>"#;
    let mut signed = render(html, cfg);
    let mut unshifted = render(
        &html.replace(
            "margin-left:-8px; margin-right:-8px;",
            "margin-left:0; margin-right:0;",
        ),
        cfg,
    );
    let (_, signed_text) = placed(&signed, "note", "A");
    let (_, unshifted_text) = placed(&unshifted, "note", "A");
    assert_eq!(signed_text.y, unshifted_text.y);
    assert_eq!(signed_text.x, unshifted_text.x - 8);

    let signed_frame = signed.capture(0).unwrap();
    let unshifted_frame = unshifted.capture(0).unwrap();
    assert!(
        signed_frame
            .iter()
            .zip(&unshifted_frame)
            .any(|(signed, unshifted)| signed != unshifted)
    );
}

#[test]
fn mixed_table_cell_block_children_reserve_and_paint_vertical_box_edges() {
    let cfg = config();
    let html = r#"
        <html><head><style>
        .grid { display:inline-table; width:760px; border-collapse:collapse }
        .row { display:table-row }
        .cell { display:table-cell }
        #first, #middle, #last { display:block; margin:0 }
        #first { padding-top:3px; border-top:1px solid #404040; background:#a0a0a0 }
        #middle { padding-top:10px; padding-bottom:10px;
            border-top:2px solid #404040; border-bottom:2px solid #404040;
            background:#a0a0a0 }
        #last { padding-bottom:5px; border-bottom:2px solid #404040; background:#a0a0a0 }
        </style></head><body><p>
        <span class="grid"><span class="row"><span class="cell">
        <div id="first">Opening block stays at its original position.</div>
        <div id="middle">Middle block receives vertical padding and border space.</div>
        <div id="last">Closing block follows the complete middle box.</div>
        </span></span></span>
        </p><p id="after">Following text begins after the final cell edge.</p></body></html>"#;
    let plain_html = html
        .replace(
            "padding-top:3px; border-top:1px solid #404040; background:#a0a0a0",
            "padding:0; border:0; background:transparent",
        )
        .replace(
            "padding-top:10px; padding-bottom:10px;\n            border-top:2px solid #404040; border-bottom:2px solid #404040;\n            background:#a0a0a0",
            "padding:0; border:0; background:transparent",
        )
        .replace(
            "padding-bottom:5px; border-bottom:2px solid #404040; background:#a0a0a0",
            "padding:0; border:0; background:transparent",
        );
    let mut decorated = render(html, cfg);
    let mut plain = render(&plain_html, cfg);
    let (_, first) = placed(&decorated, "first", "Opening");
    let (_, plain_first) = placed(&plain, "first", "Opening");
    let (_, middle) = placed(&decorated, "middle", "Middle");
    let (_, plain_middle) = placed(&plain, "middle", "Middle");
    let (_, last) = placed(&decorated, "last", "Closing");
    let (_, plain_last) = placed(&plain, "last", "Closing");
    let (_, after) = placed(&decorated, "after", "Following");
    let (_, plain_after) = placed(&plain, "after", "Following");
    let decorated_frame = decorated.capture(0).unwrap();
    let plain_frame = plain.capture(0).unwrap();
    let inline_table_origin = |probe: &Probe| {
        let Renderer::Parley(chapter) = &probe.renderer else {
            panic!("the simulator uses the Parley renderer");
        };
        let paragraph = chapter
            .paragraphs
            .iter()
            .find(|paragraph| {
                paragraph
                    .inline_text
                    .as_ref()
                    .is_some_and(|inline| !inline.boxes.is_empty())
            })
            .expect("the inline table has a positioned cell box");
        (
            paragraph.y,
            paragraph.inline_text.as_ref().unwrap().boxes[0].y,
        )
    };
    let (decorated_line_y, decorated_cell_y) = inline_table_origin(&decorated);
    let (plain_line_y, plain_cell_y) = inline_table_origin(&plain);
    let line_shift = decorated_line_y - plain_line_y;
    let cell_top_shift = decorated_cell_y - plain_cell_y;
    assert_eq!(
        cell_top_shift, 4.0,
        "the first block reserves its 3px padding and 1px border"
    );
    let within_selection_rounding =
        |observed: i32, expected: f32| (observed as f32 - expected).abs() <= 1.0;
    assert!(within_selection_rounding(
        first.y - plain_first.y,
        line_shift + cell_top_shift,
    ));
    assert!(within_selection_rounding(
        middle.y - plain_middle.y,
        line_shift + cell_top_shift + 12.0,
    ));
    assert!(within_selection_rounding(
        last.y - plain_last.y,
        line_shift + cell_top_shift + 24.0,
    ));
    assert!(within_selection_rounding(
        after.y - plain_after.y,
        line_shift + 35.0,
    ));

    assert!(
        decorated_frame
            .iter()
            .zip(&plain_frame)
            .any(|(decorated, plain)| decorated != plain)
    );
}

#[test]
fn inline_block_parent_height_counts_outer_child_edges_once() {
    let cfg = Settings {
        inline_block_mode: crate::InlineBlockMode::BoxSizing,
        ..config()
    };
    let template = r#"
        <html><head><style>
        .owner { display:inline-block; vertical-align:top; width:700px; height:180px;
            box-sizing:__BOX__; padding:4px; border:2px solid #404040 }
        #first, #last { display:block; margin:0 }
        #first { padding-top:8px; border-top:2px solid #404040 }
        #last { padding-bottom:10px; border-bottom:2px solid #404040 }
        </style></head><body><p>
        Before <span class="owner" id="owner">
        <span id="first">Opening child keeps its source position.</span>
        <span id="last">Closing child remains within the constrained owner.</span>
        </span> <span id="after">Following prose keeps the owner's declared height.</span>
        </p></body></html>"#;

    for box_sizing in ["border-box", "content-box"] {
        let html = template.replace("__BOX__", box_sizing);
        let plain_html = html
            .replace(
                "padding-top:8px; border-top:2px solid #404040",
                "padding-top:0; border-top:0",
            )
            .replace(
                "padding-bottom:10px; border-bottom:2px solid #404040",
                "padding-bottom:0; border-bottom:0",
            );
        let mut decorated = render(&html, cfg);
        let mut plain = render(&plain_html, cfg);
        let (_, decorated_after) = placed(&decorated, "after", "Following");
        let (_, plain_after) = placed(&plain, "after", "Following");

        assert_eq!(
            decorated_after.y, plain_after.y,
            "{box_sizing} parent height must include its first and last child edges exactly once"
        );
        let decorated_frame = decorated.capture(0).unwrap();
        let plain_frame = plain.capture(0).unwrap();
        assert!(
            decorated_frame
                .iter()
                .zip(&plain_frame)
                .any(|(decorated, plain)| decorated != plain)
        );
    }
}

#[test]
fn repaired_css_table_collapsed_borders_support_anonymous_rows() {
    let cfg = config();
    let html = r#"
        <html><head><style>
        .grid { display:table; width:100%; border-collapse:collapse; border:3px solid #404040 }
        .cell { display:table-cell }
        </style></head><body><div class="grid">
        <div class="cell" id="left">East berth</div><div class="cell" id="right">West berth</div>
        </div></body></html>"#;
    let mut ink = render(html, cfg);
    let mut clear = render(&html.replace("#404040", "transparent"), cfg);
    let (_, text) = placed(&ink, "left", "East");
    assert_eq!(text, placed(&clear, "left", "East").1);
    let frame = ink.capture(0).unwrap();
    let plain = clear.capture(0).unwrap();
    assert!(frame.iter().zip(&plain).any(|(a, b)| a != b));
}

#[test]
fn repaired_css_table_cell_backgrounds_paint_behind_text() {
    let cfg = config();
    let html = r#"
        <html><head><style>
        .grid { display:table; width:100% }
        .row { display:table-row }
        .cell { display:table-cell }
        #right { background:#c0c0c0 }
        </style></head><body><div class="grid"><div class="row">
        <div class="cell" id="left">East berth</div><div class="cell" id="right">West berth</div>
        </div></div></body></html>"#;
    let mut shaded = render(html, cfg);
    let mut plain = render(&html.replace("#c0c0c0", "transparent"), cfg);
    assert_eq!(
        placed(&shaded, "right", "West").1,
        placed(&plain, "right", "West").1
    );
    let frame = shaded.capture(0).unwrap();
    let clear = plain.capture(0).unwrap();
    assert!(frame.iter().zip(&clear).any(|(a, b)| a != b));
}

#[test]
fn nested_native_table_backgrounds_stay_inside_the_host_cell() {
    let cfg = config();
    let html = r#"
        <html><head><style>
        table { border-collapse:collapse; table-layout:fixed }
        #outer { width:100% }
        #host, #outside { width:50%; vertical-align:top }
        #host { background:#aaaaaa }
        #outside { background:#bbbbbb }
        #inner { width:100%; border-collapse:separate; border-spacing:12px 0; background:#cccccc }
        #inner-left { background:#eeeeee }
        #right-column { background:#dddddd }
        td { padding:8px; border:1px solid #404040 }
        #inner td { padding:12px; white-space:nowrap }
        </style></head><body>
        <table id="outer"><tr>
          <td id="host">
            <p id="before">Parent begins before its nested native grid.</p>
            <div id="wrapper"><table id="inner">
              <colgroup><col></col><col id="right-column"></col></colgroup>
              <tr><td id="inner-left">Harbor beacon</td><td id="inner-right">Eastern channel follows the coast past the outer reef.</td></tr>
            </table></div>
          </td>
          <td id="outside">Outer sibling column stays beside the parent grid.</td>
        </tr></table>
        </body></html>
    "#;
    let clear_html = html
        .replace("#aaaaaa", "transparent")
        .replace("#bbbbbb", "transparent")
        .replace("#cccccc", "transparent")
        .replace("#dddddd", "transparent")
        .replace("#eeeeee", "transparent");
    let root_html = html.replace("#dddddd", "transparent");
    let mut shaded = render(html, cfg);
    let mut root_only = render(&root_html, cfg);
    let mut clear = render(&clear_html, cfg);
    let parent = selected_rect(&shaded, "before", "Parent");
    let left = selected_rect(&shaded, "inner-left", "Harbor");
    let right = selected_rect(&shaded, "inner-right", "Eastern");
    let outside = selected_rect(&shaded, "outside", "Outer");
    assert_eq!(parent, selected_rect(&root_only, "before", "Parent"));
    assert_eq!(parent, selected_rect(&clear, "before", "Parent"));
    assert_eq!(left, selected_rect(&root_only, "inner-left", "Harbor"));
    assert_eq!(left, selected_rect(&clear, "inner-left", "Harbor"));
    assert_eq!(right, selected_rect(&root_only, "inner-right", "Eastern"));
    assert_eq!(right, selected_rect(&clear, "inner-right", "Eastern"));
    assert_eq!(outside, selected_rect(&root_only, "outside", "Outer"));
    assert_eq!(outside, selected_rect(&clear, "outside", "Outer"));
    let frame = shaded.capture(0).unwrap();
    let root_frame = root_only.capture(0).unwrap();
    let plain = clear.capture(0).unwrap();
    if let Some(dir) = std::env::var_os("READER_BORDER_SCREENS") {
        let dir = std::path::PathBuf::from(dir);
        for (name, capture) in [
            ("nested-native-table-backgrounds.png", &frame),
            ("nested-native-table-root-background.png", &root_frame),
        ] {
            image::save_buffer(
                dir.join(name),
                capture,
                cfg.width,
                cfg.height,
                image::ColorType::L8,
            )
            .unwrap();
        }
    }
    assert!(
        right.x > left.x + left.width,
        "nested text should occupy separate columns: left={left:?}, right={right:?}, outside={outside:?}"
    );
    assert!(
        right.x + right.width < outside.x,
        "the child grid should stay within the outer host column: right={right:?}, outside={outside:?}"
    );
    let parent_padding = (parent.x - 5, parent.y + parent.height / 2);
    let left_padding = (left.x - 6, left.y + left.height / 2);
    let right_padding = (right.x - 6, right.y + right.height / 2);
    let table_gap = (right.x - 12 - 6, right.y + right.height / 2);
    let outside_padding = (outside.x - 6, outside.y + outside.height / 2);
    assert_eq!(sample(&frame, cfg, parent_padding.0, parent_padding.1), 170);
    assert_eq!(sample(&frame, cfg, left_padding.0, left_padding.1), 238);
    assert_eq!(sample(&frame, cfg, right_padding.0, right_padding.1), 221);
    assert_eq!(sample(&frame, cfg, table_gap.0, table_gap.1), 221);
    assert_eq!(sample(&root_frame, cfg, table_gap.0, table_gap.1), 204);
    assert_eq!(
        sample(&frame, cfg, outside_padding.0, outside_padding.1),
        187
    );
    assert_ne!(
        sample(&frame, cfg, outside_padding.0, outside_padding.1),
        sample(&plain, cfg, outside_padding.0, outside_padding.1),
        "the adjacent outer cell keeps its own fill after the nested grid paints"
    );
}

fn compare_page_masks(
    a: &std::collections::BTreeMap<usize, Vec<u8>>,
    b: &std::collections::BTreeMap<usize, Vec<u8>>,
    width: usize,
) -> [usize; 5] {
    let mut values = [0; 5];
    for (page, pixels) in a {
        let other = &b[page];
        let mut runs = vec![0; width];
        let mut h = 0;
        for (k, (first, second)) in pixels.iter().zip(other).enumerate() {
            let x = k % width;
            if x == 0 {
                h = 0;
            }
            if first != second {
                values[0] += 1;
                h += 1;
                runs[x] += 1;
                values[1] += usize::from(h == 64);
                values[2] += usize::from(runs[x] == 64);
                values[3] = values[3].max(h);
                values[4] = values[4].max(runs[x]);
            } else {
                h = 0;
                runs[x] = 0;
            }
        }
    }
    values
}

#[test]
#[ignore = "An original EPUB and private passage list are supplied by the document owner"]
fn compares_original_table_borders_and_source_geometry() {
    use crate::{
        Pagination,
        book_style::{BookStyle, borders::Pattern},
    };
    use std::{collections::BTreeMap, path::PathBuf};
    let path = PathBuf::from(std::env::var_os("READER_TABLE_BOOK").unwrap());
    let inputs =
        std::fs::read_to_string(std::env::var_os("READER_TABLE_PASSAGES").unwrap()).unwrap();
    let chapter = inputs
        .lines()
        .next()
        .unwrap()
        .split('\t')
        .next()
        .unwrap()
        .parse::<usize>()
        .unwrap()
        - 1;
    let fonts = [crate::test_fixture("fonts/NotoSans-Regular.ttf")];
    let cfg = Settings {
        width: 1264,
        height: 1606,
        margin: 54,
        font_size: 42.,
        ..Default::default()
    };
    let mut baseline = Vec::new();
    let mut geometry = BTreeMap::new();
    let mut images = BTreeMap::new();
    for mode in [
        "published",
        "transparent",
        "hidden",
        "separate",
        "separate_clear",
        "reset",
    ] {
        let mut book = Book::open(&path).unwrap();
        let mut p = Probe::open(&path, Engine::Parley, &fonts, cfg, chapter).unwrap();
        let mut fc = crate::font_context(&fonts).unwrap();
        let mut styles =
            BookStyle::load(&mut book, &p.chapter, &p.source, &mut fc).compute(&p.source.elements);
        for (elem, style) in p.source.elements.iter().zip(&mut styles) {
            if mode.starts_with("separate") && elem.tag == "table" {
                style.border_collapse = false;
                style.border_spacing = Default::default();
            }
            if let Some(b) = &mut style.borders {
                for e in std::sync::Arc::make_mut(b) {
                    if mode == "hidden" {
                        e.pattern = Pattern::Hidden;
                    }
                    if mode == "transparent" || mode == "separate_clear" {
                        e.gray = None;
                    }
                }
            }
        }
        let (layout, mut lines, height) = ParleyChapter::new(
            &mut book,
            &p.chapter,
            &p.source,
            fc,
            cfg,
            &styles,
            &Default::default(),
        )
        .unwrap();
        let edges = crate::publisher_breaks::geometry(&p.source, &styles, &lines);
        lines.sort_by(|a, b| a.top.total_cmp(&b.top));
        p.pages =
            Pagination::with_breaks(&lines, cfg.text_height() as f32, height, &edges).unwrap();
        p.pages
            .trim_unpainted_tail(layout.last_paint_bottom(&p.source));
        p.lines = lines;
        p.renderer = Renderer::Parley(layout);
        let mut rects = Vec::new();
        let mut frames = BTreeMap::new();
        for (i, line) in inputs.lines().enumerate() {
            let phrase = line.splitn(3, '\t').nth(2).unwrap();
            let found = p.matches(phrase);
            assert_eq!(found.len(), 1);
            let start = found[0].clone();
            let end = Anchor {
                raw_caret: None,
                offset: start.offset + phrase.split_whitespace().next().unwrap().len(),
                ..start.clone()
            };
            let word = p.select_range(&start, &end).unwrap();
            let page = p.page_for(&start).unwrap();
            let rect = p.selection_rects(page, &word)[0];
            let hit = p
                .word_at(
                    page,
                    (rect.x + rect.width / 2) as f32,
                    (rect.y + rect.height / 2) as f32,
                )
                .unwrap();
            assert_eq!(hit.start.block, start.block);
            assert!(hit.start.offset < end.offset && hit.end.offset > start.offset);
            if mode == "published" {
                baseline.push(word.clone());
            } else {
                assert_eq!(baseline[i], word);
            }
            rects.push((page, rect.x, rect.y));
            frames
                .entry(page)
                .or_insert_with(|| p.capture(page).unwrap());
        }
        geometry.insert(mode, rects);
        images.insert(mode, frames);
    }
    assert_eq!(geometry["published"], geometry["transparent"]);
    assert_eq!(geometry["separate"], geometry["separate_clear"]);
    assert_eq!(geometry["published"], geometry["reset"]);
    assert_eq!(images["published"], images["reset"]);
    let collapsed = compare_page_masks(
        &images["published"],
        &images["transparent"],
        cfg.width as usize,
    );
    let separate = compare_page_masks(
        &images["separate"],
        &images["separate_clear"],
        cfg.width as usize,
    );
    for m in [collapsed, separate] {
        assert!(m[0] > 1000 && m[1] > 0 && m[2] > 0 && m[3] > 150 && m[4] > 80);
    }
    assert!(separate[0] > collapsed[0]);
    std::fs::write(std::env::var_os("READER_BORDER_REPORT").unwrap(),serde_json::to_vec(&serde_json::json!({
        "cases":geometry,"collapsed":collapsed,"separate":separate,"pages":images["published"].len(),"exact_reset":true
    })).unwrap()).unwrap();
}

#[test]
fn spanning_edge_survives_page_turns_and_does_not_draw_through_merged_cells() {
    let cfg = Settings {
        width: 520,
        height: 420,
        margin: 25,
        font_size: 27.,
        ..Default::default()
    };
    let words = "The local tide carries fresh water toward the shore. ".repeat(12);
    let h = format!(
        r#"<html><body><table style="border-collapse:collapse;border:3px solid #555"><tr>
    <td rowspan="2" id="label" style="width:30%;border:3px solid #555">Harbor</td><td id="reading" style="width:70%;border:3px solid #555">Morning {words}</td></tr>
    <tr><td id="afternoon" style="border:3px solid #555">Afternoon {words}</td></tr><tr><td colspan="2" style="border:3px solid #555" id="end">End of the survey</td></tr></table></body></html>"#
    );
    let mut painted = render(&h, cfg);
    let mut clear = render(&h.replace("#555", "transparent"), cfg);
    assert!(painted.page_count() > 2);
    assert_eq!(painted.page_count(), clear.page_count());
    for (id, w) in [
        ("label", "Harbor"),
        ("reading", "Morning"),
        ("afternoon", "Afternoon"),
        ("end", "End"),
    ] {
        let (a, r) = placed(&painted, id, w);
        let (other, plain) = placed(&clear, id, w);
        assert_eq!(a.offset, other.offset);
        assert_eq!(r, plain);
    }
    let a = painted.fragment("afternoon").unwrap();
    let e = painted.fragment("end").unwrap();
    let before = painted.page_for(&a).unwrap();
    let end = painted.page_for(&e).unwrap();
    assert!(end > before);
    let frame = painted.capture(before).unwrap();
    assert_ne!(frame, clear.capture(before).unwrap());
    let other = painted.capture(end).unwrap();
    assert_ne!(other, frame);
    assert_eq!(frame, painted.capture(before).unwrap());
    // The horizontal divider of the second row ends at the side of the spanning first cell.
    let loc = placed(&painted, "afternoon", "Afternoon").1;
    let mut found = false;
    let mut dark_samples = Vec::new();
    for page in 0..painted.page_count() {
        let frame = painted.capture(page).unwrap();
        for y in cfg.top_margin() as i32..(cfg.height - cfg.bottom_margin()) as i32 {
            if sample(&frame, cfg, loc.x + 15, y) == 85 || sample(&frame, cfg, loc.x + 60, y) == 85
            {
                dark_samples.push((
                    page,
                    y,
                    sample(&frame, cfg, loc.x + 15, y),
                    sample(&frame, cfg, loc.x + 60, y),
                    sample(&frame, cfg, cfg.margin as i32 + 24, y),
                ));
            }
            if sample(&frame, cfg, loc.x + 15, y) == 85
                && sample(&frame, cfg, loc.x + 60, y) == 85
                // Inside the merged first column, whatever its content width.
                && sample(&frame, cfg, cfg.margin as i32 + 12, y) == 255
            {
                found = true;
                break;
            }
        }
    }
    assert!(
        found,
        "The page sequence contains a divider limited to the second column; loc={loc:?}, dark={dark_samples:?}"
    );
}

#[test]
fn separate_side_widths_colors_and_hidden_resets_obey_the_publisher_cascade() {
    let source=Source::parse(r#"<html><head><style>td {border:5px dotted red !important; border-right-style:solid !important; border-color:rgb(0 0 0 / 50%) !important}
    #chosen {border-left:0 none;color:black} td {border-bottom-color:transparent !important}</style></head>
    <body><table><tr><td id="chosen" style="border-top:1px hidden #123 !important; border-right-width:7px !important">East</td><td>West</td></tr></table></body></html>"#).unwrap();
    let mut font =
        crate::font_context(&[crate::test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap();
    let mut book = Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
    let id = source
        .elements
        .iter()
        .position(|e| e.id.as_deref() == Some("chosen"))
        .unwrap();
    let chapter = book.chapters[0].href.clone();
    let styles = crate::book_style::BookStyle::load(&mut book, &chapter, &source, &mut font)
        .compute(&source.elements);
    let s = styles[id].borders.as_ref().unwrap();
    use crate::book_style::borders::Pattern;
    assert_eq!(s[0].pattern, Pattern::Hidden);
    assert_eq!(s[1].pattern, Pattern::Solid);
    assert_eq!(s[3].pattern, Pattern::Dotted);
    assert_eq!(s[1].width.box_pixels(0, 42.), 7.);
    assert_eq!(s[3].width.box_pixels(0, 42.), 5.);
    assert_eq!(s[1].gray, Some((0, 128)));
    assert_eq!(s[2].gray, None);
}
