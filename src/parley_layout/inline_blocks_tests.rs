use super::*;
use crate::epub::Destination;
use crate::{Anchor, Engine, InlineBlockMode, Probe, PublisherRenderMode, Renderer};
use base64::Engine as _;

const SPECIMEN: &str = include_str!("../../tests/fixtures/render-inline-blocks.xhtml");

fn render(html: &str, settings: Settings) -> Probe {
    Probe::from_book_content(
        Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap(),
        Engine::Parley,
        &[crate::test_fixture("fonts/NotoSans-Regular.ttf")],
        settings,
        0,
        Some(html.into()),
    )
    .unwrap()
}

fn config() -> Settings {
    Settings {
        width: 600,
        height: 720,
        margin: 36,
        font_size: 32.,
        line_height: 1.2,
        ..Settings::default()
    }
}

fn paragraph_screen_x(probe: &Probe, paragraph: &super::Paragraph) -> f32 {
    paragraph.x + probe.settings.text_columns().start as f32
}

fn float_config() -> Settings {
    Settings {
        float_mode: crate::FloatMode::ContentHeight,
        ..config()
    }
}

fn span(probe: &Probe, id: &str, word: &str) -> (usize, crate::selection::TextSelection) {
    let start = probe.fragment(id).unwrap();
    let end = Anchor {
        raw_caret: None,
        offset: start.offset + word.len(),
        ..start.clone()
    };
    let selection = probe.select_range(&start, &end).unwrap();
    assert_eq!(selection.text, word);
    (probe.page_for(&start).unwrap(), selection)
}

#[test]
fn nested_image_at_a_paragraph_gap_keeps_its_source_block_side() {
    let source = crate::source::Source::parse(
        "<html><body><div><p id='before'>First <img id='before-image' src='before.png'/></p><p id='after'><img id='after-image' src='after.png'/>Second</p></div></body></html>",
    )
    .unwrap();
    let element = |id: &str| {
        source
            .elements
            .iter()
            .position(|element| element.id.as_deref() == Some(id))
            .unwrap()
    };
    let source_block = |id: &str| {
        let element = element(id);
        source
            .blocks
            .iter()
            .position(|block| block.element == element)
            .unwrap()
    };
    let previous = source_block("before");
    let next = source_block("after");

    assert_eq!(
        super::inline_blocks::nested_flow_block_at_gap(&source, element("before"), previous, next,),
        Some(previous)
    );
    assert_eq!(
        super::inline_blocks::nested_flow_block_at_gap(&source, element("after"), previous, next,),
        Some(next)
    );
    assert!(
        super::inline_blocks::nested_flow_order_key(
            previous,
            Some(element("before-image")),
            false,
            source.elements.len(),
        )
        .unwrap()
            < super::inline_blocks::nested_flow_order_key(
                previous,
                None,
                true,
                source.elements.len(),
            )
            .unwrap()
    );
    assert!(
        super::inline_blocks::nested_flow_order_key(previous, None, true, source.elements.len(),)
            .unwrap()
            < super::inline_blocks::nested_flow_order_key(
                next,
                Some(element("after-image")),
                false,
                source.elements.len(),
            )
            .unwrap()
    );
}

#[test]
fn inline_blocks_keep_atoms_and_source_interactions() {
    let settings = config();
    let mut legacy = render(
        SPECIMEN,
        Settings {
            inline_block_mode: InlineBlockMode::Ignore,
            ..settings
        },
    );
    let mut boxed = render(
        SPECIMEN,
        Settings {
            inline_block_mode: InlineBlockMode::BoxSizing,
            ..settings
        },
    );
    let Renderer::Parley(layout) = &boxed.renderer else {
        panic!("Expected Parley");
    };
    let boxes: Vec<_> = layout
        .paragraphs
        .iter()
        .filter_map(|p| p.inline_text.as_ref())
        .collect();
    let host_text = &layout.paragraphs[0]
        .inline_text
        .as_ref()
        .expect("the source-mapped host text should remain available")
        .text;
    let underlined_host_runs = layout.paragraphs[0]
        .layout
        .lines()
        .flat_map(|line| line.items())
        .filter_map(|item| match item {
            PositionedLayoutItem::GlyphRun(run) if run.style().brush.decoration.underline => {
                let range = run.run().text_range();
                host_text.get(range).map(str::to_owned)
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    assert!(
        underlined_host_runs.is_empty(),
        "underlined text leaked into the host: {underlined_host_runs:?}"
    );
    assert_eq!(boxes.len(), 6);
    assert!(boxes.iter().all(|p| p.boxes.len() == 1));
    assert_eq!(boxes[2].boxes[0].layout.len(), 2);
    assert!(boxes[0].boxes[0].layout.width() <= 192.);

    for (id, word) in [
        ("trail", "Trail"),
        ("cafe", "Café"),
        ("opens", "opens"),
        ("glass", "glass"),
        ("shines", "shines"),
        ("rests", "rests"),
        ("shelter", "Shelter"),
        ("distant", "Distant"),
        ("water", "water"),
        ("arrival", "Arrival"),
    ] {
        let (page, selection) = span(&boxed, id, word);
        let (_, original) = span(&legacy, id, word);
        assert_eq!(selection, original);
        let rects = boxed.selection_rects(page, &selection);
        assert_eq!(rects.len(), 1, "{id}: {rects:?}");
        let bounds = rects[0];
        let x = (bounds.x + bounds.width / 2) as f32;
        let y = (bounds.y + bounds.height / 2) as f32;
        assert_eq!(
            boxed.word_at(page, x, y),
            Some(selection.clone()),
            "{id}: {bounds:?}"
        );
        let caret = boxed.text_position_at(page, x, y).unwrap();
        assert!((selection.start.offset..=selection.end.offset).contains(&caret.offset));
        if id == "cafe" {
            assert!(
                matches!(boxed.link_at(page, x, y), Some(Destination { fragment: Some(id), .. }) if id == "arrival")
            );
        }
    }

    let rect = |p: &Probe, id: &str, word: &str| {
        let (page, selection) = span(p, id, word);
        p.selection_rects(page, &selection)[0]
    };
    assert!(rect(&boxed, "opens", "opens").x > rect(&legacy, "opens", "opens").x + 120);
    assert!(rect(&boxed, "distant", "Distant").y > rect(&boxed, "bank", "Across").y);
    assert!((rect(&boxed, "distant", "Distant").y - rect(&boxed, "water", "water").y).abs() <= 3);
    let (page, multiline) = span(&boxed, "inside", "River bend");
    assert_eq!(boxed.selection_rects(page, &multiline).len(), 2);

    let mut flat = render(
        SPECIMEN,
        Settings {
            inline_block_mode: InlineBlockMode::Flat,
            ..settings
        },
    );
    let band = |frame: &[u8], gray| {
        frame
            .chunks_exact(settings.width as usize)
            .flat_map(|row| row.split(move |pixel| *pixel != gray))
            .map(<[_]>::len)
            .max()
            .unwrap()
    };
    let legacy_frame = legacy.capture(0).unwrap();
    let flat_frame = flat.capture(0).unwrap();
    let frame = boxed.capture(0).unwrap();
    assert_eq!(band(&flat_frame, 210), 192);
    assert_eq!(band(&frame, 210), 216);
    assert_eq!(band(&flat_frame, 222), 211);
    assert_eq!(band(&frame, 222), 211);
    if let Some(dir) = std::env::var_os("READER_INLINE_BLOCK_SCREENS") {
        for (name, frame) in [
            ("legacy", legacy_frame),
            ("flat", flat_frame),
            ("book-web", frame),
        ] {
            image::save_buffer(
                std::path::PathBuf::from(&dir)
                    .join(format!("render-inline-blocks-reader-{name}.png")),
                &frame,
                settings.width,
                settings.height,
                image::ColorType::L8,
            )
            .unwrap();
        }
    }
}

#[test]
fn inline_blocks_keep_fallback_text_and_selection_for_unsupported_boxes() {
    let settings = config();
    for (id, word, paragraph) in [
        (
            "height",
            "Fixed height",
            r#"<p><span class="box" style="height:80px" id="height">Fixed height</span> still flows</p>"#,
        ),
        (
            "nested",
            "Outer inner",
            r#"<p><span class="box" id="nested">Outer <span class="box">inner</span></span> still flows</p>"#,
        ),
        (
            "wide",
            "Too wide",
            r#"<p><span class="box" style="width:50000px" id="wide">Too wide</span> still flows</p>"#,
        ),
    ] {
        let html = format!(
            "<html><head><style>.box {{ display:inline-block; width:120px }}</style></head><body>{paragraph}</body></html>"
        );
        let mut legacy = render(&html, settings);
        let mut boxed = render(
            &html,
            Settings {
                inline_block_mode: InlineBlockMode::BoxSizing,
                ..settings
            },
        );
        let (legacy_page, legacy_selection) = span(&legacy, id, word);
        let (boxed_page, boxed_selection) = span(&boxed, id, word);
        assert_eq!(
            legacy_selection, boxed_selection,
            "source range changed for {id}"
        );
        assert!(
            !legacy
                .selection_rects(legacy_page, &legacy_selection)
                .is_empty()
        );
        assert!(
            !boxed
                .selection_rects(boxed_page, &boxed_selection)
                .is_empty()
        );
    }
}

#[test]
fn inline_block_keeps_atomic_layout_for_long_but_bounded_text() {
    let text = "word ".repeat(300);
    let html = format!(
        r#"<html><head><style>
        p {{ margin:0; padding:0; text-indent:0 }}
        .box {{ display:inline-block; width:480px; padding:2px; background:#ddd }}
        </style></head><body><p><span class="box" id="long">{text}</span> after.</p>
        </body></html>"#
    );
    let probe = render(
        &html,
        Settings {
            width: 600,
            height: 1000,
            margin: 36,
            font_size: 16.,
            line_height: 1.2,
            inline_block_mode: InlineBlockMode::BoxSizing,
            ..Settings::default()
        },
    );
    let Renderer::Parley(layout) = &probe.renderer else {
        panic!("Expected Parley");
    };
    let inline = layout
        .paragraphs
        .iter()
        .find_map(|paragraph| paragraph.inline_text.as_ref())
        .expect("long inline-block should use projected inline layout");
    assert_eq!(inline.boxes.len(), 1);
    assert!(inline.boxes[0].source.len() > 1024);
    let (page, selection) = span(&probe, "long", "word");
    assert!(!probe.selection_rects(page, &selection).is_empty());
}

#[test]
fn inline_block_min_and_max_width_constrain_the_content_box() {
    let html = r#"<html><head><style>
    p { margin:0; padding:0; text-indent:0 }
    .minimum { display:inline-block; width:40px; min-width:120px; padding:4px; background:#ddd }
    .maximum { display:inline-block; width:200px; max-width:100px; padding:4px; background:#ddd }
    </style></head><body><p><span class="minimum" id="minimum">Min</span>
    <span class="maximum" id="maximum">Max</span></p></body></html>"#;
    let probe = render(
        html,
        Settings {
            inline_block_mode: InlineBlockMode::BoxSizing,
            ..config()
        },
    );
    let Renderer::Parley(layout) = &probe.renderer else {
        panic!("Expected Parley");
    };
    let boxes: Vec<_> = layout
        .paragraphs
        .iter()
        .filter_map(|paragraph| paragraph.inline_text.as_ref())
        .flat_map(|inline| inline.boxes.iter())
        .collect();
    assert_eq!(boxes.len(), 2);
    let width = |index: usize| {
        let (horizontal, _) = boxes[index].painted_bounds();
        horizontal.end - horizontal.start
    };
    assert!((width(0) - 128.0).abs() < 1.0);
    assert!((width(1) - 108.0).abs() < 1.0);
    for (id, word) in [("minimum", "Min"), ("maximum", "Max")] {
        let (page, selection) = span(&probe, id, word);
        assert!(!probe.selection_rects(page, &selection).is_empty());
    }
}

#[test]
fn inline_block_min_height_extends_content_and_border_boxes() {
    let html = r#"<html><head><style>
    p { margin:0; padding:0; text-indent:0 }
    .content { display:inline-block; min-height:120px; padding:4px; border:2px solid #000 }
    .border { display:inline-block; min-height:100px; box-sizing:border-box; padding:4px; border:2px solid #000 }
    </style></head><body><p><span class="content" id="content">Tall</span>
    <span class="border" id="border">Sized</span></p></body></html>"#;
    let probe = render(
        html,
        Settings {
            inline_block_mode: InlineBlockMode::BoxSizing,
            ..config()
        },
    );
    let Renderer::Parley(layout) = &probe.renderer else {
        panic!("Expected Parley");
    };
    let boxes: Vec<_> = layout
        .paragraphs
        .iter()
        .filter_map(|paragraph| paragraph.inline_text.as_ref())
        .flat_map(|inline| inline.boxes.iter())
        .collect();
    assert_eq!(boxes.len(), 2);
    let height = |index: usize| {
        let (_, vertical) = boxes[index].painted_bounds();
        vertical.end - vertical.start
    };
    assert!((height(0) - 132.0).abs() < 1.0);
    assert!((height(1) - 100.0).abs() < 1.0);
    for (id, word) in [("content", "Tall"), ("border", "Sized")] {
        let (page, selection) = span(&probe, id, word);
        assert!(!probe.selection_rects(page, &selection).is_empty());
    }
}

#[test]
fn inline_block_fixed_and_max_height_constrain_without_text_overflow() {
    let html = r#"<html><head><style>
    p { margin:0; padding:0; text-indent:0 }
    .fixed { display:inline-block; height:120px; padding:4px; border:2px solid #000 }
    .maximum { display:inline-block; height:100px; max-height:80px; box-sizing:border-box; padding:4px; border:2px solid #000 }
    </style></head><body><p><span class="fixed" id="fixed">Fixed</span>
    <span class="maximum" id="maximum">Bounded</span></p></body></html>"#;
    let probe = render(
        html,
        Settings {
            inline_block_mode: InlineBlockMode::BoxSizing,
            ..config()
        },
    );
    let Renderer::Parley(layout) = &probe.renderer else {
        panic!("Expected Parley");
    };
    let boxes: Vec<_> = layout
        .paragraphs
        .iter()
        .filter_map(|paragraph| paragraph.inline_text.as_ref())
        .flat_map(|inline| inline.boxes.iter())
        .collect();
    assert_eq!(boxes.len(), 2);
    let height = |index: usize| {
        let (_, vertical) = boxes[index].painted_bounds();
        vertical.end - vertical.start
    };
    assert!((height(0) - 132.0).abs() < 1.0);
    assert!((height(1) - 80.0).abs() < 1.0);
    for (id, word) in [("fixed", "Fixed"), ("maximum", "Bounded")] {
        let (page, selection) = span(&probe, id, word);
        assert!(!probe.selection_rects(page, &selection).is_empty());
    }
}

#[test]
fn inline_blocks_move_a_multiline_box_to_a_new_page_as_one_atom() {
    let html = r#"<html><head><style>p { margin:0; padding:0; text-indent:0 }
    .box { display:inline-block; width:120px; background-color:#ccc; padding:8px; }</style></head>
    <body><p>Quay.</p><p>Beacon.</p><p>Marsh.</p><p>Harbor.</p>
    <p><span class="box" id="bend">River bend</span></p></body></html>"#;
    let settings = Settings {
        height: 326,
        inline_block_mode: InlineBlockMode::BoxSizing,
        ..config()
    };
    let probe = render(html, settings);
    let (page, selection) = span(&probe, "bend", "River bend");
    assert!(page > 0);
    assert_eq!(probe.selection_rects(page, &selection).len(), 2);
    assert!(probe.selection_rects(page - 1, &selection).is_empty());
    assert_eq!(probe.page_for(&selection.end), Some(page));
}

#[test]
fn text_inline_block_can_share_host_flow_with_an_inline_image() {
    let encoded =
        base64::engine::general_purpose::STANDARD.encode(include_bytes!("../../icon.png"));
    let href = format!("data:image/png;base64,{encoded}");
    let markup = format!(
        r#"<html><head><style>
        p {{ margin:0; padding:0; text-indent:0 }}
        img {{ width:24px; height:24px }}
        .box {{ display:inline-block; width:96px; padding:4px; background:#ddd }}
        </style></head><body><p>Before <img id="picture" src="{href}"/> after
        <span class="box" id="box">Read<img id="detail" src="{href}"/>ing box</span>
        finished.</p></body></html>"#
    );
    let probe = render(
        &markup,
        Settings {
            inline_block_mode: InlineBlockMode::BoxSizing,
            ..config()
        },
    );
    let Renderer::Parley(chapter) = &probe.renderer else {
        panic!("Expected Parley");
    };
    let paragraph = chapter
        .paragraphs
        .iter()
        .find(|paragraph| paragraph.key == probe.fragment("box").unwrap().block)
        .expect("the inline content should share one host paragraph");
    let boxed = paragraph
        .inline_text
        .as_ref()
        .expect("the text inline-block should use projected host flow");
    assert_eq!(boxed.boxes.len(), 1);
    assert!(
        paragraph
            .layout
            .lines()
            .flat_map(|line| line.items())
            .any(|item| matches!(item, PositionedLayoutItem::InlineBox(item)
            if boxed.illustration_for_image_box(item.id).is_some()))
    );
    assert_eq!(chapter.illustrations.len(), 2);
    assert!(
        chapter
            .illustrations
            .iter()
            .all(|illustration| illustration.x.is_some())
    );
    let (_, selection) = span(&probe, "box", "Reading box");
    assert!(!probe.selection_rects(0, &selection).is_empty());
}

#[test]
fn text_inline_block_can_contain_a_full_line_image() {
    let encoded =
        base64::engine::general_purpose::STANDARD.encode(include_bytes!("../../icon.png"));
    let href = format!("data:image/png;base64,{encoded}");
    let markup = format!(
        r#"<html><head><style>
        p {{ margin:0; padding:0; text-indent:0 }}
        p::before {{ content:"Opening note. "; }}
        p::after {{ content:" Closing note."; }}
        .box {{ display:inline-block; width:96px; padding:4px; background:#ddd }}
        .full-line {{ display:block; width:48px; height:32px }}
        </style></head><body><p><span class="box" id="box"><img
        class="full-line" id="detail" src="{href}"/>Reading box</span> after.</p>
        </body></html>"#
    );
    let probe = render(
        &markup,
        Settings {
            inline_block_mode: InlineBlockMode::BoxSizing,
            ..config()
        },
    );
    let Renderer::Parley(chapter) = &probe.renderer else {
        panic!("Expected Parley");
    };
    let paragraph = chapter
        .paragraphs
        .iter()
        .find(|paragraph| paragraph.key == probe.fragment("box").unwrap().block)
        .expect("the inline content should share one host paragraph");
    let inline = paragraph
        .inline_text
        .as_ref()
        .expect("the text inline-block should use projected host flow");
    assert!(inline.text.contains("Opening note."));
    assert!(inline.text.contains("Closing note."));
    assert_eq!(inline.boxes.len(), 1);
    let child = &inline.boxes[0];
    assert!(
        child
            .layout
            .lines()
            .flat_map(|line| line.items())
            .any(|item| {
                matches!(item, PositionedLayoutItem::InlineBox(item)
            if item.kind == parley::InlineBoxKind::Block)
            })
    );
    assert_eq!(chapter.illustrations.len(), 1);
    assert!(chapter.illustrations[0].x.is_some());
    assert!(chapter.illustrations[0].render_line.is_some());
    let (_, selection) = span(&probe, "box", "Reading box");
    assert!(!probe.selection_rects(0, &selection).is_empty());
}

#[test]
fn child_generated_edges_keep_images_at_shared_dom_boundaries() {
    let encoded =
        base64::engine::general_purpose::STANDARD.encode(include_bytes!("../../icon.png"));
    let href = format!("data:image/png;base64,{encoded}");
    let markup = format!(
        r#"<html><head><style>
        p {{ margin:0; padding:0; text-indent:0 }}
        .box {{ display:inline-block; width:220px; padding:4px; background:#ddd }}
        .box::before {{ content:"Child start " }}
        .box::after {{ content:" Child end" }}
        .full-line {{ display:block; width:48px; height:32px }}
        </style></head><body><p><span class="box" id="box"><img
        class="full-line" id="leading" src="{href}"/>Reading box<img
        class="full-line" id="trailing" src="{href}"/></span> follows.</p>
        </body></html>"#
    );
    let probe = render(
        &markup,
        Settings {
            inline_block_mode: InlineBlockMode::BoxSizing,
            ..config()
        },
    );
    let Renderer::Parley(chapter) = &probe.renderer else {
        panic!("Expected Parley");
    };
    let paragraph = chapter
        .paragraphs
        .iter()
        .find(|paragraph| paragraph.key == probe.fragment("box").unwrap().block)
        .expect("the image, pseudo text and inline child should share a paragraph");
    let inline = paragraph
        .inline_text
        .as_ref()
        .expect("the inline child should use projected host flow");
    assert_eq!(inline.boxes.len(), 1);
    let child = &inline.boxes[0];
    assert_eq!(
        child
            .layout
            .lines()
            .flat_map(|line| line.items())
            .filter(|item| {
                matches!(item, PositionedLayoutItem::InlineBox(item)
                    if item.kind == parley::InlineBoxKind::Block)
            })
            .count(),
        2,
        "both boundary images should stay in the child layout"
    );
    assert_eq!(chapter.illustrations.len(), 2);
    assert!(
        chapter
            .illustrations
            .iter()
            .all(|image| image.x.is_some() && image.render_line.is_some())
    );
    assert!(
        !paragraph
            .layout
            .lines()
            .flat_map(|line| line.items())
            .any(|item| {
                matches!(item, PositionedLayoutItem::InlineBox(item)
                if inline.illustration_for_image_box(item.id).is_some())
            })
    );
    let child_text = child
        .inner_layout_text()
        .expect("child generated text remains local to its layout");
    assert!(child_text.contains("Child start"));
    assert!(child_text.contains("Child end"));
    let (_, selection) = span(&probe, "box", "Reading box");
    assert!(!probe.selection_rects(0, &selection).is_empty());
}

#[test]
fn text_inline_block_can_share_host_flow_with_an_external_full_line_image() {
    let encoded =
        base64::engine::general_purpose::STANDARD.encode(include_bytes!("../../icon.png"));
    let href = format!("data:image/png;base64,{encoded}");
    let markup = format!(
        r#"<html><head><style>
        p {{ margin:0; padding:0; text-indent:0 }}
        p::before {{ content:"Opening note. "; }}
        p::after {{ content:" Closing note."; }}
        .box {{ display:inline-block; width:96px; padding:4px; background:#ddd }}
        .full-line {{ display:block; width:48px; height:32px }}
        </style></head><body><p><span class="box" id="box">Reading</span> between <img
        class="full-line" id="picture" src="{href}"/> <span id="after">follows.</span></p>
        </body></html>"#
    );
    let probe = render(
        &markup,
        Settings {
            inline_block_mode: InlineBlockMode::BoxSizing,
            ..config()
        },
    );
    let Renderer::Parley(chapter) = &probe.renderer else {
        panic!("Expected Parley");
    };
    let paragraph = chapter
        .paragraphs
        .iter()
        .find(|paragraph| paragraph.key == probe.fragment("box").unwrap().block)
        .expect("the inline box and image should share one host paragraph");
    let inline = paragraph
        .inline_text
        .as_ref()
        .expect("the host should retain its projected inline layout");
    assert!(inline.text.contains("Opening note."));
    assert!(inline.text.contains("Closing note."));
    assert_eq!(inline.boxes.len(), 1);
    assert!(
        paragraph
            .layout
            .lines()
            .flat_map(|line| line.items())
            .any(|item| {
                matches!(item, PositionedLayoutItem::InlineBox(item)
            if item.kind == parley::InlineBoxKind::Block
                && inline.illustration_for_image_box(item.id).is_some())
            })
    );
    assert_eq!(chapter.illustrations.len(), 1);
    assert!(chapter.illustrations[0].x.is_some());
    assert!(chapter.illustrations[0].render_line.is_some());
    let (_, selection) = span(&probe, "box", "Reading");
    assert!(!probe.selection_rects(0, &selection).is_empty());
    let (_, following) = span(&probe, "after", "follows.");
    assert!(
        !probe
            .selection_rects(probe.page_for(&following.start).unwrap(), &following)
            .is_empty()
    );
}

#[test]
fn styled_inline_wrapper_keeps_an_in_flow_image_inside_its_decoration() {
    let encoded =
        base64::engine::general_purpose::STANDARD.encode(include_bytes!("../../icon.png"));
    let href = format!("data:image/png;base64,{encoded}");
    let markup = format!(
        r#"<html><head><style>
        p {{ margin:0; padding:0; text-indent:0 }}
        img {{ width:24px; height:24px }}
        .card {{ padding:5px 7px; border:2px solid #000; background:#ddd }}
        .inner {{ padding:3px 4px; border:1px solid #000; background:#aaa }}
        </style></head><body><p>Before <span class="card" id="card"><span class="inner" id="inner">Read
        <img id="picture" src="{href}"/>ing inside</span> the card</span> after.</p></body></html>"#
    );
    let probe = render(&markup, config());
    let Renderer::Parley(chapter) = &probe.renderer else {
        panic!("Expected Parley");
    };
    let paragraph = chapter
        .paragraphs
        .iter()
        .find(|paragraph| paragraph.key == probe.fragment("card").unwrap().block)
        .expect("the wrapper should remain in one host paragraph");
    let inline = paragraph
        .inline_text
        .as_ref()
        .expect("the styled wrapper should use joined inline flow");
    assert_eq!(inline.decorations.len(), 2);
    let (image_x, image_y, image_right, image_bottom) = paragraph
        .layout
        .lines()
        .flat_map(|line| line.items())
        .find_map(|item| {
            let PositionedLayoutItem::InlineBox(item) = item else {
                return None;
            };
            inline
                .illustration_for_image_box(item.id)
                .map(|_| (item.x, item.y, item.x + item.width, item.y + item.height))
        })
        .expect("the wrapper image should retain its inline box");
    let fragments = inline.decoration_fragments(&paragraph.layout);
    for gray in [170, 221] {
        assert!(fragments.iter().any(|fragment| {
            fragment.x0 <= image_x
                && fragment.x1 >= image_right
                && fragment.y0 <= image_y
                && fragment.y1 >= image_bottom
                && fragment.gray == Some(gray)
        }));
    }
    assert_eq!(chapter.illustrations.len(), 1);
    assert!(chapter.illustrations[0].x.is_some());
    let start = probe
        .matches("inside")
        .into_iter()
        .next()
        .expect("the child text remains searchable after the inline image");
    let end = Anchor {
        offset: start.offset + "inside".len(),
        ..start.clone()
    };
    let selection = probe.select_range(&start, &end).unwrap();
    assert_eq!(selection.text, "inside");
    let page = probe.page_for(&start).unwrap();
    assert!(!probe.selection_rects(page, &selection).is_empty());
}

#[test]
fn text_inline_block_keeps_non_overlapping_host_ruby() {
    let html = r#"<html><head><style>
    p { margin:0; padding:0; text-indent:0 }
    p::before { content:"Opening note. "; }
    p::after { content:" Closing note."; }
    .box { display:inline-block; width:96px; padding:4px; background:#ddd }
    </style></head><body><p>Read <ruby id="ruby">harbor<rt>harbor</rt></ruby> this
    <span class="box" id="box">small box</span> after it.</p></body></html>"#;
    let probe = render(
        html,
        Settings {
            inline_block_mode: InlineBlockMode::BoxSizing,
            ..config()
        },
    );
    let Renderer::Parley(chapter) = &probe.renderer else {
        panic!("Expected Parley");
    };
    let paragraph = chapter
        .paragraphs
        .iter()
        .find(|paragraph| paragraph.key == probe.fragment("box").unwrap().block)
        .expect("ruby and inline-block should share one host paragraph");
    assert_eq!(paragraph.ruby.len(), 1);
    let inline = paragraph.inline_text.as_ref().unwrap();
    assert!(inline.text.contains("Opening note."));
    assert!(inline.text.contains("Closing note."));
    assert_eq!(inline.boxes.len(), 1);
    let (_, selection) = span(&probe, "box", "small box");
    assert!(!probe.selection_rects(0, &selection).is_empty());
}

#[test]
fn generated_inline_block_pseudo_keeps_disjoint_host_ruby() {
    let html = r#"<html><head><style>
    p { margin:0; padding:0; text-indent:0 }
    #badge::before { content:"NEW"; display:inline-block; padding:0 2px; background:#ddd }
    </style></head><body><p>Read <ruby id="ruby">harbor<rt>harbor</rt></ruby>
    <span id="badge">today</span> after it.</p></body></html>"#;
    let probe = render(
        html,
        Settings {
            inline_block_mode: InlineBlockMode::BoxSizing,
            ..config()
        },
    );
    let Renderer::Parley(chapter) = &probe.renderer else {
        panic!("Expected Parley");
    };
    let paragraph = chapter
        .paragraphs
        .iter()
        .find(|paragraph| paragraph.key == probe.fragment("badge").unwrap().block)
        .expect("generated inline-block and ruby should share one host paragraph");
    assert_eq!(paragraph.ruby.len(), 1);
    let inline = paragraph.inline_text.as_ref().unwrap();
    assert_eq!(inline.boxes.len(), 1);
    let (_, selection) = span(&probe, "ruby", "harbor");
    assert!(!probe.selection_rects(0, &selection).is_empty());
}

#[test]
fn generated_inline_block_before_ruby_uses_mapped_offsets_for_overlap() {
    let html = r#"<html><head><style>
    p { margin:0; padding:0; text-indent:0 }
    p::before { content:"NEW"; display:inline-block; padding:0 2px; background:#ddd }
    </style></head><body><p id="host"><ruby id="ruby">harbor<rt>harbor</rt></ruby>
    follows the generated badge.</p></body></html>"#;
    let probe = render(
        html,
        Settings {
            inline_block_mode: InlineBlockMode::BoxSizing,
            ..config()
        },
    );
    let Renderer::Parley(chapter) = &probe.renderer else {
        panic!("Expected Parley");
    };
    let paragraph = chapter
        .paragraphs
        .iter()
        .find(|paragraph| paragraph.key == probe.fragment("host").unwrap().block)
        .expect("generated badge and ruby should share the host paragraph");
    assert_eq!(paragraph.ruby.len(), 1);
    let inline = paragraph
        .inline_text
        .as_ref()
        .expect("the generated inline-block should retain a source-mapped host layout");
    assert_eq!(inline.boxes.len(), 1);
    let (page, selection) = span(&probe, "ruby", "harbor");
    assert!(!probe.selection_rects(page, &selection).is_empty());
}

#[test]
fn text_inline_block_shapes_and_paints_ruby_inside_its_child_layout() {
    let html = r#"<html><head><style>
    p { margin:0; padding:0; text-indent:0 }
    .box { display:inline-block; width:132px; padding:4px; background:#ddd }
    </style></head><body><p>Before <span class="box" id="box"><ruby id="base">harbor
    <rt>harbor</rt></ruby> inside</span> after.</p></body></html>"#;
    let probe = render(
        html,
        Settings {
            inline_block_mode: InlineBlockMode::BoxSizing,
            ..config()
        },
    );
    let Renderer::Parley(chapter) = &probe.renderer else {
        panic!("Expected Parley");
    };
    let paragraph = chapter
        .paragraphs
        .iter()
        .find(|paragraph| paragraph.key == probe.fragment("box").unwrap().block)
        .expect("the ruby and inline-block should share one host paragraph");
    let inline = paragraph.inline_text.as_ref().unwrap();
    let child = inline
        .boxes
        .first()
        .expect("the text inline-block should remain atomic");
    assert!(
        paragraph.ruby.is_empty(),
        "child ruby is not projected into host flow"
    );
    assert_eq!(child.ruby.len(), 1);
    let overlay = &child.ruby[0];
    assert!(overlay.top >= 0.0);
    assert!(overlay.bottom <= child.layout.height());
    assert!(overlay.x >= 0.0);
    assert!(overlay.x + overlay.layout.width() <= child.layout.width() + 1.0);
    let (_, selection) = span(&probe, "base", "harbor");
    assert!(!probe.selection_rects(0, &selection).is_empty());
}

#[test]
fn text_inline_block_preserves_a_first_letter_inside_the_child() {
    let html = r#"<html><head><style>
    p { margin:0; padding:0; text-indent:0 }
    p::first-letter { font-size:250%; font-weight:bold }
    .box { display:inline-block; padding:4px; background:#ddd }
    </style></head><body><p><span class="box" id="box">Reading</span> follows.</p>
    </body></html>"#;
    let plain = render(
        &html.replace("p::first-letter { font-size:250%; font-weight:bold }", ""),
        Settings {
            inline_block_mode: InlineBlockMode::BoxSizing,
            ..config()
        },
    );
    let styled = render(
        html,
        Settings {
            inline_block_mode: InlineBlockMode::BoxSizing,
            ..config()
        },
    );
    let Renderer::Parley(chapter) = &styled.renderer else {
        panic!("Expected Parley");
    };
    let paragraph = chapter
        .paragraphs
        .iter()
        .find(|paragraph| paragraph.key == styled.fragment("box").unwrap().block)
        .expect("the inline-block should remain in the paragraph");
    assert_eq!(paragraph.inline_text.as_ref().unwrap().boxes.len(), 1);
    let (_, styled_first) = span(&styled, "box", "R");
    let (_, plain_first) = span(&plain, "box", "R");
    let styled_rect =
        styled.selection_rects(styled.page_for(&styled_first.start).unwrap(), &styled_first)[0];
    let plain_rect =
        plain.selection_rects(plain.page_for(&plain_first.start).unwrap(), &plain_first)[0];
    assert!(styled_rect.height > plain_rect.height * 2);
}

#[test]
fn text_inline_block_preserves_preformatted_edge_spaces_and_line_breaks() {
    let html = r#"<html><head><style>
    p { margin:0; padding:0; text-indent:0 }
    .code { display:inline-block; white-space:pre-wrap; padding:4px; background:#ddd }
    </style></head><body><p>Before <span class="code" id="code">  alpha
  beta  </span> after.</p></body></html>"#;
    let probe = render(
        html,
        Settings {
            inline_block_mode: InlineBlockMode::BoxSizing,
            ..config()
        },
    );
    let Renderer::Parley(chapter) = &probe.renderer else {
        panic!("Expected Parley");
    };
    let fragment = probe.fragment("code").unwrap();
    let paragraph = chapter
        .paragraphs
        .iter()
        .find(|paragraph| paragraph.key == fragment.block)
        .expect("the preformatted inline-block should stay in the host paragraph");
    let inline = paragraph.inline_text.as_ref().unwrap();
    let child = inline
        .boxes
        .first()
        .expect("the preformatted content should remain atomic");
    assert_eq!(child.source.len(), " alpha beta".len());
    assert_eq!(
        child.layout.text_len(),
        "  alpha\n  beta  ".len(),
        "the child layout should retain authored spaces and its line break"
    );
    assert!(
        child.layout.len() >= 2,
        "the authored line break should remain"
    );
    let code = probe.fragment("code").unwrap();
    let beta = crate::Anchor {
        offset: code.offset + "alpha ".len(),
        ..code
    };
    let beta_end = crate::Anchor {
        offset: beta.offset + "beta".len(),
        ..beta.clone()
    };
    let selection = probe.select_range(&beta, &beta_end).unwrap();
    assert_eq!(selection.text, "beta");
    let page = probe.page_for(&beta).unwrap();
    assert!(!probe.selection_rects(page, &selection).is_empty());
}

#[test]
fn text_inline_block_splits_first_letter_across_the_atomic_boundary() {
    let html = concat!(
        r#"<html><head><style>
    p { margin:0; padding:0; text-indent:0 }
    p::first-letter { font-size:250%; font-weight:bold }
    .box { display:inline-block; padding:4px; background:#ddd }
    </style></head><body><p><span class="box" id="box">&quot;"#,
        r#"</span><span id="after">Reading follows.</span></p></body></html>"#,
    );
    let settings = Settings {
        inline_block_mode: InlineBlockMode::BoxSizing,
        ..config()
    };
    let plain = render(
        &html.replace("p::first-letter { font-size:250%; font-weight:bold }", ""),
        settings,
    );
    let styled = render(html, settings);
    let Renderer::Parley(chapter) = &styled.renderer else {
        panic!("Expected Parley");
    };
    let paragraph = chapter
        .paragraphs
        .iter()
        .find(|paragraph| paragraph.key == styled.fragment("box").unwrap().block)
        .expect("the inline-block should remain in the paragraph");
    assert_eq!(paragraph.inline_text.as_ref().unwrap().boxes.len(), 1);

    for (id, character) in [("box", "\""), ("after", "R")] {
        let (_, styled_letter) = span(&styled, id, character);
        let (_, plain_letter) = span(&plain, id, character);
        let styled_rect = styled.selection_rects(
            styled.page_for(&styled_letter.start).unwrap(),
            &styled_letter,
        )[0];
        let plain_rect =
            plain.selection_rects(plain.page_for(&plain_letter.start).unwrap(), &plain_letter)[0];
        assert!(styled_rect.height > plain_rect.height * 2, "{character}");
    }
}

#[test]
fn text_inline_block_keeps_first_letter_flow_across_host_child_and_host_text() {
    let html = r#"<html><head><style>
    p { margin:0; padding:0; text-indent:0 }
    p::first-letter { font-size:250%; font-weight:bold }
    .box { display:inline-block; padding:4px; background:#ddd }
    </style></head><body><p><span id="before">“</span><span class="box" id="box">”</span><span id="after">R</span>iver follows.</p>
    </body></html>"#;
    let settings = Settings {
        inline_block_mode: InlineBlockMode::BoxSizing,
        ..config()
    };
    let plain = render(
        &html.replace("p::first-letter { font-size:250%; font-weight:bold }", ""),
        settings,
    );
    let styled = render(html, settings);
    let Renderer::Parley(chapter) = &styled.renderer else {
        panic!("Expected Parley");
    };
    let paragraph = chapter
        .paragraphs
        .iter()
        .find(|paragraph| paragraph.key == styled.fragment("box").unwrap().block)
        .expect("the atomic child should remain in the host paragraph");
    assert_eq!(paragraph.inline_text.as_ref().unwrap().boxes.len(), 1);

    // As in CREngine (`ldomNode::ensureFirstLetter`) and Firefox, the first
    // letter cannot wrap across text nodes: the first text node holds no
    // letter, so its punctuation alone is the first letter.
    for (id, character, enlarged) in [("before", "“", true), ("box", "”", false), ("after", "R", false)] {
        let (_, styled_letter) = span(&styled, id, character);
        let (_, plain_letter) = span(&plain, id, character);
        let styled_rect = styled.selection_rects(
            styled.page_for(&styled_letter.start).unwrap(),
            &styled_letter,
        )[0];
        let plain_rect =
            plain.selection_rects(plain.page_for(&plain_letter.start).unwrap(), &plain_letter)[0];
        assert_eq!(styled_rect.width > plain_rect.width * 2, enlarged, "{character}");
    }
}

#[test]
fn text_inline_block_splits_first_letter_across_multiple_atomic_children() {
    let html = r#"<html><head><style>
    p { margin:0; padding:0; text-indent:0 }
    p::first-letter { font-size:250%; font-weight:bold }
    .box { display:inline-block; padding:4px; background:#ddd }
    </style></head><body><p><span class="box" id="quote">“</span><span class="box" id="initial">R</span>iver follows.</p>
    </body></html>"#;
    let settings = Settings {
        inline_block_mode: InlineBlockMode::BoxSizing,
        ..config()
    };
    let plain = render(
        &html.replace("p::first-letter { font-size:250%; font-weight:bold }", ""),
        settings,
    );
    let styled = render(html, settings);
    let Renderer::Parley(chapter) = &styled.renderer else {
        panic!("Expected Parley");
    };
    let paragraph = chapter
        .paragraphs
        .iter()
        .find(|paragraph| paragraph.key == styled.fragment("quote").unwrap().block)
        .expect("both atomic children should remain in the host paragraph");
    assert_eq!(paragraph.inline_text.as_ref().unwrap().boxes.len(), 2);

    // The first text node (inside the first box) holds only the quote, which
    // is therefore the whole first letter, as in CREngine.
    for (id, character, enlarged) in [("quote", "“", true), ("initial", "R", false)] {
        let (_, styled_letter) = span(&styled, id, character);
        let (_, plain_letter) = span(&plain, id, character);
        let styled_rect = styled.selection_rects(
            styled.page_for(&styled_letter.start).unwrap(),
            &styled_letter,
        )[0];
        let plain_rect =
            plain.selection_rects(plain.page_for(&plain_letter.start).unwrap(), &plain_letter)[0];
        assert_eq!(styled_rect.width > plain_rect.width * 2, enlarged, "{character}");
    }
}

#[test]
fn generated_pseudo_text_and_inline_block_share_host_flow() {
    let html = r#"<html><head><style>
    p { margin:0; padding:0; text-indent:0 }
    p::before { content:"Opening note. "; }
    p::after { content:" Closing note."; }
    .box { display:inline-block; width:96px; padding:4px; background:#ddd }
    </style></head><body><p><span class="box" id="box">Reading box</span> follows.</p>
    </body></html>"#;
    let probe = render(
        html,
        Settings {
            inline_block_mode: InlineBlockMode::BoxSizing,
            ..config()
        },
    );
    let Renderer::Parley(chapter) = &probe.renderer else {
        panic!("Expected Parley");
    };
    let paragraph = chapter
        .paragraphs
        .iter()
        .find(|paragraph| paragraph.key == probe.fragment("box").unwrap().block)
        .expect("the generated text and box should share one paragraph");
    let inline = paragraph.inline_text.as_ref().unwrap();
    assert!(inline.text.contains("Opening note."));
    assert!(inline.text.contains("Closing note."));
    assert_eq!(inline.boxes.len(), 1);
    let (_, selection) = span(&probe, "box", "Reading box");
    assert!(!probe.selection_rects(0, &selection).is_empty());
}

#[test]
fn bounded_negative_margins_on_generated_inline_text_keep_paint_and_host_mapping() {
    let html = r#"<html><head><style>
    p { margin:0; padding:0; text-indent:0 }
    p::before { content:"Opening"; margin-left:-24px; margin-right:-12px;
      border-left:2px solid #000; background:#ddd; }
    </style></head><body><p id="host">Host text remains selectable.</p></body></html>"#;
    let probe = render(html, config());
    let Renderer::Parley(chapter) = &probe.renderer else {
        panic!("Expected Parley");
    };
    let paragraph = chapter
        .paragraphs
        .iter()
        .find(|paragraph| paragraph.key == probe.fragment("host").unwrap().block)
        .expect("generated inline text should retain its host paragraph");
    let inline = paragraph
        .inline_text
        .as_ref()
        .expect("generated inline layout");
    let decoration = inline
        .decorations
        .iter()
        .find(|decoration| decoration.layout.is_some())
        .expect("the generated run should have a source-neutral inline decoration");
    assert!(decoration.margin[3] < 0.0);
    assert!(decoration.margin[1] < 0.0);
    let fragments = inline.decoration_fragments(&paragraph.layout);
    assert!(
        fragments.iter().any(|fragment| fragment.x0 < 0.0),
        "the negative start margin should move the painted border edge left: {fragments:?}"
    );
    let (page, selection) = span(&probe, "host", "Host text");
    assert!(!probe.selection_rects(page, &selection).is_empty());
}

#[test]
fn bounded_negative_margins_on_empty_inline_pseudo_keep_paint_and_host_mapping() {
    let html = r#"<html><head><style>
    p { margin:0; padding:0; text-indent:0 }
    p::before { content:""; margin-left:-24px; margin-right:-12px; padding-left:48px;
      border-left:2px solid #000; background:#ddd; }
    </style></head><body><p id="host">Host text remains selectable.</p></body></html>"#;
    let probe = render(html, config());
    let Renderer::Parley(chapter) = &probe.renderer else {
        panic!("Expected Parley");
    };
    let paragraph = chapter
        .paragraphs
        .iter()
        .find(|paragraph| paragraph.key == probe.fragment("host").unwrap().block)
        .expect("the empty generated box should retain its host paragraph");
    let inline = paragraph
        .inline_text
        .as_ref()
        .expect("the empty inline pseudo should use inline layout");
    let decoration = inline
        .decorations
        .iter()
        .find(|decoration| decoration.layout.is_some())
        .expect("the empty pseudo should retain its painted box");
    assert!(decoration.margin[3] < 0.0);
    assert!(decoration.margin[1] < 0.0);
    assert!(
        inline
            .decoration_fragments(&paragraph.layout)
            .iter()
            .any(|fragment| fragment.x0 < 0.0),
        "the negative start margin should move the border edge left"
    );
    let (page, selection) = span(&probe, "host", "Host text");
    assert!(!probe.selection_rects(page, &selection).is_empty());
}

#[test]
fn bounded_negative_margins_on_generated_inline_block_reduce_advance_and_shift_box() {
    let html = r#"<html><head><style>
    p { margin:0; padding:0; text-indent:0 }
    p::before { content:"Generated box"; display:inline-block; width:90px;
      margin-left:-24px; margin-right:-12px; background:#ddd; }
    </style></head><body><p id="host">Host text remains selectable.</p></body></html>"#;
    let probe = render(html, config());
    let Renderer::Parley(chapter) = &probe.renderer else {
        panic!("Expected Parley");
    };
    let paragraph = chapter
        .paragraphs
        .iter()
        .find(|paragraph| paragraph.key == probe.fragment("host").unwrap().block)
        .expect("the inline-block pseudo should retain its host paragraph");
    let child = paragraph
        .inline_text
        .as_ref()
        .and_then(|inline| {
            inline
                .boxes
                .iter()
                .find(|child| child.background().is_some())
        })
        .expect("the generated inline-block should be a decorated child");
    assert!(child.margin[3] < 0.0);
    assert!(child.margin[1] < 0.0);
    assert!(
        child.outer_width() < child.size[0],
        "negative margins should reduce the inline advance"
    );
    assert!(
        child.painted_bounds().0.start < 0.0,
        "the border box should move left by its negative margin"
    );
    let (page, selection) = span(&probe, "host", "Host text");
    assert!(!probe.selection_rects(page, &selection).is_empty());
}

#[test]
fn web_render_mode_keeps_bounded_negative_margin_on_generated_block_pseudo() {
    let html = r#"<html><head><style>
    p { margin:0; padding:0; text-indent:0 }
    #host::before { content:"Generated block"; display:block;
      margin-left:-24px; background:#ddd; }
    </style></head><body><p id="host">Host text remains selectable.</p></body></html>"#;
    let probe = render(html, PublisherRenderMode::Web.apply(config()));
    let Renderer::Parley(chapter) = &probe.renderer else {
        panic!("Expected Parley");
    };
    let paragraph = chapter
        .paragraphs
        .iter()
        .find(|paragraph| paragraph.key == probe.fragment("host").unwrap().block)
        .expect("the pseudo box should retain its host paragraph");
    let child = paragraph
        .inline_text
        .as_ref()
        .and_then(|inline| {
            inline
                .boxes
                .iter()
                .find(|child| child.background().is_some())
        })
        .expect("Web mode should retain the generated block as a decorated child");
    assert!(
        child
            .layout
            .lines()
            .flat_map(|line| line.items())
            .any(|item| matches!(item, PositionedLayoutItem::GlyphRun(_)))
    );
    let (horizontal, _) = child.painted_bounds();
    assert!(
        horizontal.start < 0.0,
        "the block margin should extend the generated box left of its host column: {horizontal:?}"
    );
    let (page, selection) = span(&probe, "host", "Host text");
    assert!(!probe.selection_rects(page, &selection).is_empty());
}

#[test]
fn internal_generated_pseudo_text_and_inline_block_share_host_flow() {
    let html = r#"<html><head><style>
    p { margin:0; padding:0; text-indent:0 }
    p::before { content:"Opening note. "; }
    p::after { content:" Closing note."; }
    .marker::before { content:"Inserted marker: "; font-weight:bold; }
    .box { display:inline-block; width:96px; padding:4px; background:#ddd }
    </style></head><body><p>Before <em class="marker" id="marker">marked</em> text
    <span class="box" id="box">Reading box</span> follows.</p>
    </body></html>"#;
    let probe = render(
        html,
        Settings {
            inline_block_mode: InlineBlockMode::BoxSizing,
            ..config()
        },
    );
    let Renderer::Parley(chapter) = &probe.renderer else {
        panic!("Expected Parley");
    };
    let paragraph = chapter
        .paragraphs
        .iter()
        .find(|paragraph| paragraph.key == probe.fragment("box").unwrap().block)
        .expect("the generated text and box should share one paragraph");
    let inline = paragraph.inline_text.as_ref().unwrap();
    for text in ["Opening note.", "Inserted marker:", "Closing note."] {
        assert!(inline.text.contains(text), "missing visible text {text:?}");
    }
    assert_eq!(inline.boxes.len(), 1);
    let (_, selection) = span(&probe, "box", "Reading box");
    assert!(!probe.selection_rects(0, &selection).is_empty());
}

#[test]
fn inline_block_keeps_child_owned_generated_edges_in_its_local_layout() {
    let base = r#"<html><head><style>
    p { margin:0; padding:0; text-indent:0 }
    .box { display:inline-block; width:150px; padding:4px; background:#ddd }
    </style></head><body><p><span class="box" id="box">Reading box</span> follows.</p>
    </body></html>"#;
    let with_pseudo = base.replace(
        ".box { display:inline-block; width:150px; padding:4px; background:#ddd }",
        r#".box { display:inline-block; width:150px; padding:4px; background:#ddd }
         .box::before { content:"Child start " }
         .box::after { content:" Child end" }"#,
    );
    let settings = Settings {
        inline_block_mode: InlineBlockMode::BoxSizing,
        ..config()
    };
    let base_probe = render(base, settings);
    let pseudo_probe = render(&with_pseudo, settings);
    let lengths = |probe: &Probe| {
        let Renderer::Parley(chapter) = &probe.renderer else {
            panic!("Expected Parley");
        };
        let paragraph = chapter
            .paragraphs
            .iter()
            .find(|paragraph| paragraph.key == probe.fragment("box").unwrap().block)
            .expect("the inline child should remain in its source paragraph");
        let inline = paragraph.inline_text.as_ref().expect("inline child plan");
        assert_eq!(inline.boxes.len(), 1);
        let child = &inline.boxes[0];
        (
            paragraph.layout.text_len(),
            child.layout.text_len(),
            child.inner_layout_text().map(str::to_owned),
        )
    };
    let (base_host, base_child, _) = lengths(&base_probe);
    let (pseudo_host, pseudo_child, pseudo_text) = lengths(&pseudo_probe);
    assert_eq!(
        pseudo_host, base_host,
        "child pseudo text must not leak to its host"
    );
    assert_eq!(
        pseudo_child,
        base_child + "Child start ".len() + " Child end".len()
    );
    let pseudo_text = pseudo_text.expect("child pseudo text remains local to the child layout");
    assert!(pseudo_text.contains("Child start"));
    assert!(pseudo_text.contains("Child end"));
    let child = &match &pseudo_probe.renderer {
        Renderer::Parley(chapter) => chapter,
        _ => panic!("Expected Parley"),
    }
    .paragraphs
    .iter()
    .find(|paragraph| paragraph.key == pseudo_probe.fragment("box").unwrap().block)
    .and_then(|paragraph| paragraph.inline_text.as_ref())
    .expect("host inline child")
    .boxes[0];
    let local_text = child
        .inner_layout_text()
        .expect("generated child source map");
    let source_spans = child.inner_layout_spans(0.."Reading box".len());
    assert_eq!(source_spans.len(), 1);
    assert_eq!(&local_text[source_spans[0].clone()], "Reading box");
    assert_eq!(source_spans[0].start, "Child start ".len());
    let (page, selection) = span(&pseudo_probe, "box", "Reading box");
    assert!(!pseudo_probe.selection_rects(page, &selection).is_empty());
}

#[test]
fn inline_block_border_edges_are_sized_and_painted_around_the_content_box() {
    let html = r#"<html><head><style>p { margin:0; padding:0; text-indent:0 }
    .box { display:inline-block; width:120px; padding:6px 8px; background:#ddd;
      border:3px solid #000; }</style></head>
    <body><p>Before <span class="box" id="bordered">Reading box</span> after.</p></body></html>"#;
    let settings = config();
    let mut probe = render(
        html,
        Settings {
            inline_block_mode: InlineBlockMode::BoxSizing,
            ..settings
        },
    );
    let Renderer::Parley(layout) = &probe.renderer else {
        panic!("Expected Parley");
    };
    let child = layout
        .paragraphs
        .iter()
        .filter_map(|paragraph| paragraph.inline_text.as_ref())
        .flat_map(|inline| inline.boxes.iter())
        .find(|child| child.borders().iter().any(|edge| edge.width != 0))
        .expect("bordered inline box should use the inline-box layout path");
    assert!(child.borders().iter().all(|edge| edge.width == 3));
    let (horizontal, vertical) = child.painted_bounds();
    assert!(horizontal.end - horizontal.start >= 120. + 16. + 6.);
    assert!(vertical.end - vertical.start > 12. + 6.);

    let frame = probe.capture(0).unwrap();
    assert!(frame.iter().any(|&pixel| pixel == 0));
    let (page, selection) = span(&probe, "bordered", "Reading box");
    assert_eq!(page, probe.page_for(&selection.start).unwrap());
}

#[test]
fn inline_block_child_keeps_vertical_decorated_inline_wrapper() {
    let html = r#"<html><head><style>p { margin:0; padding:0; text-indent:0 }
    .outer { display:inline-block; width:180px; padding:4px; background:#eee }
    .inner { background:#bbb; padding-top:3px; padding-bottom:4px;
      border-top:2px solid #000; border-bottom:1px solid #000; }
    </style></head><body><p>Before <span class="outer" id="outer"><span class="inner">Nested</span></span>
    after.</p></body></html>"#;
    let mut probe = render(
        html,
        Settings {
            inline_block_mode: InlineBlockMode::BoxSizing,
            ..config()
        },
    );
    let Renderer::Parley(layout) = &probe.renderer else {
        panic!("Expected Parley");
    };
    let paragraph = layout
        .paragraphs
        .iter()
        .find(|paragraph| paragraph.key == probe.fragment("outer").unwrap().block)
        .expect("the decorated child should remain in its host paragraph");
    let inline = paragraph.inline_text.as_ref().expect("host inline layout");
    let child = inline.boxes.first().expect("outer inline-block");
    let fragments = child.inner_decoration_fragments();
    assert_eq!(fragments.len(), 1, "inner wrapper decoration is retained");
    assert_eq!(fragments[0].gray, Some(187));
    assert_eq!(fragments[0].border[0].width, 2);
    assert_eq!(fragments[0].border[2].width, 1);

    let (page, selection) = span(&probe, "outer", "Nested");
    assert!(!probe.selection_rects(page, &selection).is_empty());
    assert!(probe.capture(page).unwrap().contains(&187));
}

#[test]
fn decorated_inline_ancestor_around_atomic_child_keeps_its_outer_box() {
    let html = r#"<html><head><style>p { margin:0; padding:0; text-indent:0 }
    .frame { font-size:20px; background:#ddd; padding:1em; border:2px solid #000; }
    .atom { display:inline-block; }
    </style></head><body><p>Before <span class="frame" id="frame"><span class="atom" id="atom">Reading box</span></span> after.</p></body></html>"#;
    let mut probe = render(
        html,
        Settings {
            inline_block_mode: InlineBlockMode::BoxSizing,
            ..config()
        },
    );
    let Renderer::Parley(layout) = &probe.renderer else {
        panic!("Expected Parley");
    };
    let paragraph = layout
        .paragraphs
        .iter()
        .find(|paragraph| paragraph.key == probe.fragment("atom").unwrap().block)
        .expect("the atomic box should remain in its host paragraph");
    let child = paragraph
        .inline_text
        .as_ref()
        .and_then(|inline| inline.boxes.first())
        .expect("the decorated ancestor should use the bounded atomic-box path");
    assert!(child.borders().iter().all(|edge| edge.width == 0));
    assert_eq!(child.background(), None);
    let inline = paragraph.inline_text.as_ref().unwrap();
    let decoration = inline
        .decoration_fragments(&paragraph.layout)
        .into_iter()
        .next()
        .expect("the parent wrapper paints around the atomic child");
    assert_eq!(decoration.gray, Some(221));
    assert!(decoration.border.iter().all(|edge| edge.width == 2));
    let child_item = paragraph
        .layout
        .lines()
        .flat_map(|line| line.items())
        .find_map(|item| match item {
            PositionedLayoutItem::InlineBox(item) if item.id == 0 => Some(item),
            _ => None,
        })
        .expect("the child item remains in host flow");

    let (page, selection) = span(&probe, "atom", "Reading box");
    let selected = probe.selection_rects(page, &selection)[0];
    let outer_decoration = inline
        .decorations
        .iter()
        .find(|decoration| decoration.gray == Some(221))
        .expect("the host wrapper should own one outer decoration");
    let spacer_width = |id| {
        paragraph
            .layout
            .lines()
            .flat_map(|line| line.items())
            .find_map(|item| match item {
                PositionedLayoutItem::InlineBox(item) if item.id == id => Some(item.width),
                _ => None,
            })
    };
    let expected_outer_edges = outer_decoration.padding[3]
        + outer_decoration.border[3].width as f32
        + outer_decoration.padding[1]
        + outer_decoration.border[1].width as f32;
    assert!(
        ((decoration.x1 - decoration.x0) - child_item.width - expected_outer_edges).abs() < 0.1,
        "decoration width {} should add {expected_outer_edges}px around child width {}; spacer widths {:?}/{:?}, padding {:?}, border {:?}, margin {:?}",
        decoration.x1 - decoration.x0,
        child_item.width,
        spacer_width(outer_decoration.start_spacer),
        spacer_width(outer_decoration.end_spacer),
        outer_decoration.padding,
        outer_decoration.border.map(|edge| edge.width),
        outer_decoration.margin
    );
    assert_eq!(expected_outer_edges, 84.0);
    assert!(decoration.x1 - decoration.x0 > selected.width as f32 + 40.0);
    assert!(child.hit(child.x - 21.0, child.y - 21.0));
    assert!(probe.capture(page).unwrap().contains(&221));
}

#[test]
fn decorated_inline_ancestor_composes_host_text_around_atomic_child() {
    let html = r#"<html><head><style>p { margin:0; padding:0; text-indent:0 }
    .frame { background:#ddd; padding:4px 8px; border:2px solid #000; }
    .atom { display:inline-block; }
    </style></head><body><p><span class="frame" id="frame"><span id="before">Before</span>
    <span class="atom" id="atom">Reading box</span><span id="after">after.</span></span></p></body></html>"#;
    let mut probe = render(
        html,
        Settings {
            inline_block_mode: InlineBlockMode::BoxSizing,
            ..config()
        },
    );
    let Renderer::Parley(layout) = &probe.renderer else {
        panic!("Expected Parley");
    };
    let paragraph = layout
        .paragraphs
        .iter()
        .find(|paragraph| paragraph.key == probe.fragment("atom").unwrap().block)
        .expect("the atomic child should remain in its host paragraph");
    let inline = paragraph.inline_text.as_ref().expect("host inline layout");
    assert_eq!(inline.boxes.len(), 1);
    assert_eq!(inline.decorations.len(), 1);
    assert!(inline.decorations[0].source.len() > inline.boxes[0].source.len());

    let fragments = inline.decoration_fragments(&paragraph.layout);
    assert_eq!(
        fragments.len(),
        1,
        "host spans and child form one wrapper fragment"
    );
    assert_eq!(fragments[0].gray, Some(221));
    assert!(fragments[0].border.iter().all(|edge| edge.width == 2));
    let (page, before) = span(&probe, "before", "Before");
    let (_, after) = span(&probe, "after", "after.");
    let before_bounds = probe.selection_rects(page, &before)[0];
    let after_bounds = probe.selection_rects(page, &after)[0];
    let screen_x = paragraph_screen_x(&probe, paragraph);
    assert!(screen_x + fragments[0].x0 < before_bounds.x as f32);
    assert!(screen_x + fragments[0].x1 > (after_bounds.x + after_bounds.width) as f32);
    assert!(probe.capture(page).unwrap().contains(&221));
}

#[test]
fn exact_and_projected_decorated_ancestors_compose_around_one_atomic_child() {
    let html = r#"<html><head><style>p { margin:0; padding:0; text-indent:0 }
    .frame { background:#ddd; padding:4px 8px; border:1px solid #000; }
    .inner { background:#bbb; padding:2px 4px; border:2px solid #000; }
    .atom { display:inline-block; }
    </style></head><body><p><span class="frame"><span id="before">Before</span>
    <span class="inner"><span class="atom" id="atom">Reading box</span></span>
    <span id="after">after.</span></span></p></body></html>"#;
    let mut probe = render(
        html,
        Settings {
            inline_block_mode: InlineBlockMode::BoxSizing,
            ..config()
        },
    );
    let Renderer::Parley(layout) = &probe.renderer else {
        panic!("Expected Parley");
    };
    let paragraph = layout
        .paragraphs
        .iter()
        .find(|paragraph| paragraph.key == probe.fragment("atom").unwrap().block)
        .expect("the atomic child should remain in the host paragraph");
    let inline = paragraph.inline_text.as_ref().expect("host inline layout");
    assert_eq!(inline.boxes.len(), 1);
    assert_eq!(inline.decorations.len(), 2);

    let fragments = inline.decoration_fragments(&paragraph.layout);
    assert_eq!(fragments.len(), 2);
    let outer = fragments
        .iter()
        .find(|fragment| fragment.gray == Some(221))
        .expect("the projected ancestor covers host text and child");
    let inner = fragments
        .iter()
        .find(|fragment| fragment.gray == Some(187))
        .expect("the exact ancestor covers the atomic child");
    assert_eq!(outer.border[3].width, 1);
    assert_eq!(inner.border[3].width, 2);

    let (page, before) = span(&probe, "before", "Before");
    let (_, after) = span(&probe, "after", "after.");
    let (_, atom) = span(&probe, "atom", "Reading box");
    let before_bounds = probe.selection_rects(page, &before)[0];
    let after_bounds = probe.selection_rects(page, &after)[0];
    let atom_bounds = probe.selection_rects(page, &atom)[0];
    let screen_x = paragraph_screen_x(&probe, paragraph);
    assert!(screen_x + outer.x0 < before_bounds.x as f32);
    assert!(screen_x + outer.x1 > (after_bounds.x + after_bounds.width) as f32);
    assert!(screen_x + inner.x0 < atom_bounds.x as f32);
    assert!(screen_x + inner.x1 > (atom_bounds.x + atom_bounds.width) as f32);
    assert!(inner.x1 - inner.x0 < outer.x1 - outer.x0);
    let frame = probe.capture(page).unwrap();
    assert!(frame.contains(&221) && frame.contains(&187));
}

#[test]
fn projected_decoration_wraps_multiple_atomic_children_and_host_text() {
    let html = r#"<html><head><style>p { margin:0; padding:0; text-indent:0 }
    .frame { background:#ddd; padding:4px 8px; border:1px solid #000; }
    .atom { display:inline-block; }
    </style></head><body><p><span class="frame"><span id="before">Before</span>
    <span class="atom" id="first">first</span> and
    <span class="atom" id="second">second</span><span id="after"> after.</span>
    </span></p></body></html>"#;
    let mut probe = render(
        html,
        Settings {
            inline_block_mode: InlineBlockMode::BoxSizing,
            ..config()
        },
    );
    let Renderer::Parley(layout) = &probe.renderer else {
        panic!("Expected Parley");
    };
    let paragraph = layout
        .paragraphs
        .iter()
        .find(|paragraph| paragraph.key == probe.fragment("first").unwrap().block)
        .expect("both atomic children should remain in the host paragraph");
    let inline = paragraph.inline_text.as_ref().expect("host inline layout");
    assert_eq!(inline.boxes.len(), 2);
    assert!(inline.decorations.iter().any(|decoration| {
        decoration.gray == Some(221)
            && decoration.source.start < inline.boxes[0].source.start
            && decoration.source.end > inline.boxes[1].source.end
    }));

    let (page, before) = span(&probe, "before", "Before");
    let after_start = probe.fragment("after").unwrap();
    let after_start = crate::Anchor {
        offset: after_start.offset + 1,
        ..after_start
    };
    let after_end = crate::Anchor {
        offset: after_start.offset + "after.".len(),
        ..after_start.clone()
    };
    let after = probe.select_range(&after_start, &after_end).unwrap();
    assert_eq!(after.text, "after.");
    let (_, first) = span(&probe, "first", "first");
    let (_, second) = span(&probe, "second", "second");
    let bounds = [before, after, first, second]
        .into_iter()
        .flat_map(|selection| probe.selection_rects(page, &selection))
        .collect::<Vec<_>>();
    assert_eq!(bounds.len(), 4);
    let fragments = inline.decoration_fragments(&paragraph.layout);
    let wrapper = fragments
        .iter()
        .filter(|fragment| fragment.gray == Some(221))
        .collect::<Vec<_>>();
    assert!(!wrapper.is_empty());
    let left = wrapper
        .iter()
        .map(|fragment| fragment.x0)
        .fold(f32::INFINITY, f32::min);
    let right = wrapper
        .iter()
        .map(|fragment| fragment.x1)
        .fold(f32::NEG_INFINITY, f32::max);
    let screen_x = paragraph_screen_x(&probe, paragraph);
    assert!(
        bounds.iter().all(|bounds| {
            screen_x + left <= bounds.x as f32
                && screen_x + right >= (bounds.x + bounds.width) as f32
        }),
        "wrapper [{left}, {right}] does not cover selections {bounds:?}; fragments: {wrapper:?}"
    );
    assert!(probe.capture(page).unwrap().contains(&221));
}

#[test]
fn nested_decorated_inline_ancestors_paint_each_layer_around_atomic_child() {
    let html = r#"<html><head><style>p { margin:0; padding:0; text-indent:0 }
    .outer { font-size:20px; background:#ddd; padding:1em; border:2px solid #000; }
    .inner { font-size:12px; background:#bbb; padding:1em; border:1px solid #000; }
    .atom { display:inline-block; }
    </style></head><body><p>Before <span class="outer" id="outer"><span class="inner" id="inner"><span class="atom" id="atom">Reading box</span></span></span> after.</p></body></html>"#;
    let mut probe = render(
        html,
        Settings {
            inline_block_mode: InlineBlockMode::BoxSizing,
            ..config()
        },
    );
    let Renderer::Parley(layout) = &probe.renderer else {
        panic!("Expected Parley");
    };
    let paragraph = layout
        .paragraphs
        .iter()
        .find(|paragraph| paragraph.key == probe.fragment("atom").unwrap().block)
        .expect("the atomic box should remain in its host paragraph");
    let inline = paragraph.inline_text.as_ref().expect("host inline layout");
    assert_eq!(inline.decorations.len(), 2);
    assert!(inline.decorations[0].source == inline.decorations[1].source);
    let child = inline.boxes.first().expect("the child remains atomic");
    assert!(child.borders().iter().all(|edge| edge.width == 0));
    assert_eq!(child.background(), None);

    let fragments = inline.decoration_fragments(&paragraph.layout);
    assert_eq!(fragments.len(), 2);
    assert!(fragments.iter().any(|fragment| {
        fragment.gray == Some(221) && fragment.border.iter().all(|edge| edge.width == 2)
    }));
    assert!(fragments.iter().any(|fragment| {
        fragment.gray == Some(187) && fragment.border.iter().all(|edge| edge.width == 1)
    }));
    assert!(fragments[0].y0 < fragments[1].y0);
    assert!(fragments[0].y1 > fragments[1].y1);
    let child_item = paragraph
        .layout
        .lines()
        .flat_map(|line| line.items())
        .find_map(|item| match item {
            PositionedLayoutItem::InlineBox(item) if item.id == 0 => Some(item),
            _ => None,
        })
        .expect("the child item remains in host flow");
    assert!((fragments[0].x1 - fragments[0].x0) > child_item.width + 68.0);
    assert!(child.hit(child.x - 34.0, child.y - 34.0));

    let (page, selection) = span(&probe, "atom", "Reading box");
    assert!(!probe.selection_rects(page, &selection).is_empty());
    let frame = probe.capture(page).unwrap();
    assert!(frame.contains(&221));
    assert!(frame.contains(&187));
}

#[test]
fn explicitly_sized_inline_block_child_keeps_percentage_wrapper_geometry() {
    let html = r#"<html><head><style>p { margin:0; padding:0; text-indent:0 }
    .outer { display:inline-block; width:180px; padding:4px }
    .inner { background:#bbb; padding:4px 10%; border:2px solid #000; }
    </style></head><body><p>Before <span class="outer" id="outer"><span class="inner">Nested</span></span>
    after.</p></body></html>"#;
    let mut probe = render(
        html,
        Settings {
            inline_block_mode: InlineBlockMode::BoxSizing,
            ..config()
        },
    );
    let Renderer::Parley(layout) = &probe.renderer else {
        panic!("Expected Parley");
    };
    let paragraph = layout
        .paragraphs
        .iter()
        .find(|paragraph| paragraph.key == probe.fragment("outer").unwrap().block)
        .expect("the decorated child should remain in its host paragraph");
    let inline = paragraph.inline_text.as_ref().expect("host inline layout");
    let child = inline.boxes.first().expect("outer inline-block");
    let fragments = child.inner_decoration_fragments();
    assert_eq!(fragments.len(), 1);
    assert_eq!(fragments[0].gray, Some(187));
    assert!(fragments[0].border.iter().all(|edge| edge.width == 2));

    let (page, selection) = span(&probe, "outer", "Nested");
    let rect = probe.selection_rects(page, &selection)[0];
    let decorated_width = fragments[0].x1 - fragments[0].x0;
    assert!(decorated_width > rect.width as f32 + 35.0);
    assert!(decorated_width < rect.width as f32 + 70.0);
    let frame = probe.capture(page).unwrap();
    assert!(frame.contains(&187));
    assert!(frame.contains(&0));
}

#[test]
fn auto_sized_inline_block_measures_fixed_inner_wrapper_geometry() {
    let html = r#"<html><head><style>p { margin:0; padding:0; text-indent:0 }
    .outer { display:inline-block; padding:4px }
    .inner { background:#bbb; padding:4px 8px; border:2px solid #000; }
    </style></head><body><p>Before <span class="outer" id="outer"><span class="inner">Nested</span></span>
    after.</p></body></html>"#;
    let mut probe = render(
        html,
        Settings {
            inline_block_mode: InlineBlockMode::BoxSizing,
            ..config()
        },
    );
    let Renderer::Parley(layout) = &probe.renderer else {
        panic!("Expected Parley");
    };
    let paragraph = layout
        .paragraphs
        .iter()
        .find(|paragraph| paragraph.key == probe.fragment("outer").unwrap().block)
        .expect("the decorated child should remain in its host paragraph");
    let child = paragraph
        .inline_text
        .as_ref()
        .and_then(|inline| inline.boxes.first())
        .expect("outer inline-block");
    let fragments = child.inner_decoration_fragments();
    assert_eq!(fragments.len(), 1);
    assert_eq!(fragments[0].gray, Some(187));

    let (page, selection) = span(&probe, "outer", "Nested");
    let rect = probe.selection_rects(page, &selection)[0];
    assert!(
        (fragments[0].x1 - fragments[0].x0 - rect.width as f32 - 20.0).abs() < 1.5,
        "inner decoration width {} should add 20px of horizontal padding and border to selected text width {}",
        fragments[0].x1 - fragments[0].x0,
        rect.width
    );
    assert!(probe.capture(page).unwrap().contains(&187));
}

#[test]
fn background_only_inline_wrapper_inside_inline_block_is_painted() {
    let html = r#"<html><head><style>p { margin:0; padding:0; text-indent:0 }
    .outer { display:inline-block; width:180px; padding:4px }
    .inner { background:#bbb }
    </style></head><body><p>Before <span class="outer" id="outer"><span class="inner">Nested</span></span>
    after.</p></body></html>"#;
    let mut probe = render(
        html,
        Settings {
            inline_block_mode: InlineBlockMode::BoxSizing,
            ..config()
        },
    );
    let Renderer::Parley(layout) = &probe.renderer else {
        panic!("Expected Parley");
    };
    let paragraph = layout
        .paragraphs
        .iter()
        .find(|paragraph| paragraph.key == probe.fragment("outer").unwrap().block)
        .expect("the background wrapper should remain in its host paragraph");
    let child = paragraph
        .inline_text
        .as_ref()
        .and_then(|inline| inline.boxes.first())
        .expect("outer inline-block");
    let fragments = child.inner_decoration_fragments();
    assert_eq!(
        fragments.len(),
        1,
        "background alone should create a fragment"
    );
    assert_eq!(fragments[0].gray, Some(187));

    let (page, selection) = span(&probe, "outer", "Nested");
    assert!(!probe.selection_rects(page, &selection).is_empty());
    assert!(probe.capture(page).unwrap().contains(&187));
}

#[test]
fn inline_block_signed_margins_change_advance_and_baseline() {
    let html = |margin: &str| {
        format!(
            r#"<html><head><style>p {{ margin:0; padding:0; text-indent:0 }}
            .box {{ display:inline-block; padding:6px 8px; background:#ddd;
              border:2px solid #000; margin:{margin} }}</style></head>
            <body><p><span id="before">Before</span> <span class="box" id="box">Box</span>
            <span id="after">After</span></p></body></html>"#
        )
    };
    let settings = Settings {
        inline_block_mode: InlineBlockMode::BoxSizing,
        ..config()
    };
    let plain = render(&html("0"), settings);
    let overlapping = render(&html("-4px -8px"), settings);
    let rect = |probe: &Probe, id: &str, word: &str| {
        let (page, selection) = span(probe, id, word);
        probe.selection_rects(page, &selection)[0]
    };
    let before = rect(&overlapping, "before", "Before");
    let plain_before = rect(&plain, "before", "Before");
    let box_text = rect(&overlapping, "box", "Box");
    let plain_box = rect(&plain, "box", "Box");
    let after = rect(&overlapping, "after", "After");
    let plain_after = rect(&plain, "after", "After");

    assert_eq!(
        (before.x, before.y),
        (plain_before.x, plain_before.y),
        "left-side text keeps its position"
    );
    assert!(
        box_text.y < plain_box.y,
        "negative top margin moves box content up"
    );
    assert!(
        after.x < plain_after.x - 8,
        "negative horizontal margins reduce the inline advance"
    );
}

// Cookbook badges: adjacent inline-blocks with borders and margins. Flattened,
// "Serves 4" and "20 min" ran together as "Serves 420 min".
#[test]
fn reader_layout_draws_adjacent_inline_block_badges_as_separate_boxes() {
    let html = r#"<html><head><style>p { margin:0; padding:0; text-indent:0; text-align:center }
    span.badge { display:inline-block; border:1px solid #000; padding:0.05em 0.4em;
      margin:0 0.2em; font-size:0.8em }</style></head>
    <body><p><span class="badge" id="serves">Serves 4</span><span class="badge" id="time">20 min</span></p></body></html>"#;
    let probe = render(html, config());
    let Renderer::Parley(layout) = &probe.renderer else {
        panic!("Expected Parley");
    };
    let boxes = layout
        .paragraphs
        .iter()
        .filter_map(|paragraph| paragraph.inline_text.as_ref())
        .flat_map(|inline| inline.boxes.iter())
        .filter(|child| child.borders().iter().all(|edge| edge.width == 1))
        .map(|child| child.painted_bounds().0)
        .collect::<Vec<_>>();
    assert_eq!(boxes.len(), 2, "both badges keep their frames");
    let (first, second) = if boxes[0].start < boxes[1].start {
        (&boxes[0], &boxes[1])
    } else {
        (&boxes[1], &boxes[0])
    };
    assert!(second.start - first.end >= 4.0, "margins keep the badges apart: {first:?} {second:?}");
    span(&probe, "serves", "Serves 4");
    span(&probe, "time", "20 min");
}

#[test]
fn single_line_inline_wrapper_keeps_its_padding_border_and_source_mapping() {
    let html = r#"<html><head><style>p { margin:0; padding:0; text-indent:0 }
    .box { padding:6px 8px; background:#ddd; border:2px solid #000; }</style></head>
    <body><p><span id="before">Before</span> <span class="box" id="box">Box</span>
    <span id="after">After</span></p></body></html>"#;
    let probe = render(html, config());
    let Renderer::Parley(layout) = &probe.renderer else {
        panic!("Expected Parley");
    };
    let paragraph = layout
        .paragraphs
        .iter()
        .find(|paragraph| {
            paragraph
                .inline_text
                .as_ref()
                .is_some_and(|inline| !inline.decorations.is_empty())
        })
        .expect("styled inline span should use the source-mapped fragment path");
    let inline = paragraph.inline_text.as_ref().unwrap();
    assert!(inline.boxes.is_empty());
    assert_eq!(
        inline.decorations[0]
            .border
            .iter()
            .map(|edge| edge.width)
            .collect::<Vec<_>>(),
        [2; 4]
    );
    let fragments = inline.decoration_fragments(&paragraph.layout);
    let fragment = &fragments[0];
    let (_, selected) = span(&probe, "box", "Box");
    let selection = probe.selection_rects(span(&probe, "box", "Box").0, &selected)[0];
    let screen_x = paragraph_screen_x(&probe, paragraph);
    assert!(screen_x + fragment.x0 < selection.x as f32);
    assert!(screen_x + fragment.x1 > (selection.x + selection.width) as f32);
    assert!(fragment.y1 - fragment.y0 > selection.height as f32);

    let (before_page, before) = span(&probe, "before", "Before");
    let (_, after) = span(&probe, "after", "After");
    assert_eq!(before.text, "Before");
    assert_eq!(after.text, "After");
    let before_rect = probe.selection_rects(before_page, &before)[0];
    let after_rect = probe.selection_rects(before_page, &after)[0];
    assert_eq!(
        before_rect.y, after_rect.y,
        "vertical wrapper edges do not shift the host baseline"
    );
}

#[test]
fn multiline_inline_wrapper_paints_vertical_edges_without_reflowing_text() {
    let content = "This long inline wrapper keeps flowing through the paragraph across several lines while its top and bottom edges follow each line fragment.";
    let styled = format!(
        r#"<html><head><style>p {{ margin:0; padding:0; text-indent:0 }}
        .box {{ display:inline; padding:5px 0; background:#ddd;
          border-top:2px solid #000; border-bottom:2px solid #000; }}</style></head>
        <body><p>Before <span class="box" id="wrapped">{content}</span> after.</p></body></html>"#
    );
    let plain = styled.replace(" class=\"box\"", "");
    let settings = config();
    let decorated = render(&styled, settings);
    let undecorated = render(&plain, settings);
    let (page, selected) = span(&decorated, "wrapped", content);
    let (_, plain_selected) = span(&undecorated, "wrapped", content);
    assert!(decorated.selection_rects(page, &selected).len() >= 2);
    assert_eq!(
        decorated.selection_rects(page, &selected),
        undecorated.selection_rects(page, &plain_selected),
        "vertical-only inline decoration must preserve line wrapping and source geometry"
    );

    let Renderer::Parley(layout) = &decorated.renderer else {
        panic!("Expected Parley");
    };
    let paragraph = layout
        .paragraphs
        .iter()
        .find(|paragraph| {
            paragraph
                .inline_text
                .as_ref()
                .is_some_and(|text| !text.decorations.is_empty())
        })
        .expect("wrapped inline span should use the fragment decorator");
    let inline = paragraph.inline_text.as_ref().unwrap();
    assert!(inline.boxes.is_empty(), "wrapped text remains in host flow");
    assert_eq!(inline.decorations.len(), 1);
    let fragments = inline.decoration_fragments(&paragraph.layout);
    assert!(fragments.len() >= 2);
    assert!(fragments.iter().all(|fragment| {
        fragment.border[0].width == 2 && fragment.border[2].width == 2 && fragment.gray == Some(221)
    }));
}

#[test]
fn wrapped_inline_wrapper_horizontal_edges_follow_first_and_last_fragments() {
    let content = "A padded inline wrapper keeps its text in the paragraph while the first and last edges consume line width and the borders follow every wrapped line fragment.";
    let html = format!(
        r#"<html><head><style>p {{ margin:0; padding:0; text-indent:0 }}
        .box {{ padding:4px 8px; background:#ddd; border:2px solid #000; }}</style></head>
        <body><p>Before <span class="box" id="wrapped"> {content} </span> after.</p></body></html>"#
    );
    let probe = render(&html, config());
    let (page, selected) = span(&probe, "wrapped", content);
    let selection_rects = probe.selection_rects(page, &selected);
    assert!(selection_rects.len() >= 2);

    let Renderer::Parley(layout) = &probe.renderer else {
        panic!("Expected Parley");
    };
    let paragraph = layout
        .paragraphs
        .iter()
        .find(|paragraph| {
            paragraph
                .inline_text
                .as_ref()
                .is_some_and(|inline| !inline.decorations.is_empty())
        })
        .expect("wrapped inline span should remain source mapped");
    let inline = paragraph.inline_text.as_ref().unwrap();
    assert!(inline.boxes.is_empty());
    assert!(inline.decorations[0].source.len() > content.len());
    let fragments = inline.decoration_fragments(&paragraph.layout);
    assert_eq!(fragments.len(), selection_rects.len());
    let screen_x = paragraph_screen_x(&probe, paragraph);
    assert!(screen_x + fragments[0].x0 < selection_rects[0].x as f32);
    let last_selection = selection_rects.last().unwrap();
    let last_fragment = fragments.last().unwrap();
    assert!(screen_x + last_fragment.x1 > (last_selection.x + last_selection.width) as f32);
    assert_eq!(
        fragments[0].border[3].width, 2,
        "left edge belongs to the first fragment"
    );
    assert_eq!(
        fragments[0].border[1].width, 0,
        "right edge stays off an interior fragment"
    );
    assert_eq!(
        last_fragment.border[1].width, 2,
        "right edge belongs to the final fragment"
    );
    assert!(
        fragments
            .iter()
            .all(|fragment| { fragment.border[0].width == 2 && fragment.border[2].width == 2 })
    );
}

#[test]
fn rtl_inline_wrapper_reserves_logical_edges_and_keeps_source_selection() {
    let content = "قراءة بسيطة";
    let html = format!(
        r#"<html><head><style>p {{ direction:rtl; text-align:right; margin:0; padding:0; text-indent:0 }}
        .box {{ margin:0 3px; padding:4px 8px; background:#ddd; border:2px solid #000; }}</style></head>
        <body><p><span class="box" id="wrapped">{content}</span> تتمة القراءة.</p></body></html>"#
    );
    let plain = html.replace(" class=\"box\"", "");
    let decorated = render(&html, config());
    let undecorated = render(&plain, config());
    let (page, selection) = span(&decorated, "wrapped", content);
    let (_, plain_selection) = span(&undecorated, "wrapped", content);
    assert_eq!(selection.text, plain_selection.text);
    let selected = decorated.selection_rects(page, &selection);
    let plain_selected = undecorated.selection_rects(page, &plain_selection);
    assert_eq!(selected.len(), 1);
    assert_eq!(plain_selected.len(), 1);

    let Renderer::Parley(layout) = &decorated.renderer else {
        panic!("Expected Parley");
    };
    let paragraph = layout
        .paragraphs
        .iter()
        .find(|paragraph| {
            paragraph
                .inline_text
                .as_ref()
                .is_some_and(|inline| !inline.decorations.is_empty())
        })
        .expect("RTL decorated text should remain in host flow");
    assert!(paragraph.layout.is_rtl());
    let inline = paragraph.inline_text.as_ref().unwrap();
    let fragments = inline.decoration_fragments(&paragraph.layout);
    let screen_x = paragraph_screen_x(&decorated, paragraph);
    assert_eq!(fragments.len(), 1);
    assert!(screen_x + fragments[0].x0 < selected[0].x as f32);
    assert!(screen_x + fragments[0].x1 > (selected[0].x + selected[0].width) as f32);
    assert_eq!(
        fragments[0].border[1].width, 2,
        "logical start is on the right"
    );
    assert_eq!(
        fragments[0].border[3].width, 2,
        "logical end is on the left"
    );
    assert!(
        selected[0].x != plain_selected[0].x || selected[0].width != plain_selected[0].width,
        "RTL padding and border widths participate in line geometry"
    );
}

#[test]
fn mixed_direction_inline_wrappers_keep_their_own_logical_edges() {
    for (host_rtl, wrapper_rtl, content, prefix, suffix) in [
        (false, true, "עברית פשוטה", "Before", "after"),
        (true, false, "inline notes", "תוספת לפני", "תוספת אחרי"),
    ] {
        let host_direction = if host_rtl { "rtl" } else { "ltr" };
        let wrapper_direction = if wrapper_rtl { "rtl" } else { "ltr" };
        let decorated_html = format!(
            r#"<html><head><style>p {{ direction:{host_direction}; margin:0; padding:0; text-indent:0 }}
            .box {{ direction:{wrapper_direction}; margin:0 3px; padding:4px 8px;
            background:#ddd; border:2px solid #000; }}</style></head>
            <body><p>{prefix} <span class="box" id="wrapped">{content}</span> {suffix}</p></body></html>"#
        );
        let plain_html = format!(
            r#"<html><head><style>p {{ direction:{host_direction}; margin:0; padding:0; text-indent:0 }}</style></head>
            <body><p>{prefix} <span id="wrapped" style="direction:{wrapper_direction}">{content}</span> {suffix}</p></body></html>"#
        );
        let decorated = render(&decorated_html, config());
        let plain = render(&plain_html, config());
        let (page, selection) = span(&decorated, "wrapped", content);
        let (_, plain_selection) = span(&plain, "wrapped", content);
        assert_eq!(selection.text, plain_selection.text);
        let selected = decorated.selection_rects(page, &selection);
        let plain_selected = plain.selection_rects(page, &plain_selection);
        assert_eq!(selected.len(), 1);
        assert_eq!(plain_selected.len(), 1);

        let Renderer::Parley(layout) = &decorated.renderer else {
            panic!("Expected Parley");
        };
        let paragraph = layout
            .paragraphs
            .iter()
            .find(|paragraph| {
                paragraph
                    .inline_text
                    .as_ref()
                    .is_some_and(|inline| !inline.decorations.is_empty())
            })
            .expect("mixed-direction decorated text should remain in host flow");
        assert_eq!(paragraph.layout.is_rtl(), host_rtl);
        let inline = paragraph.inline_text.as_ref().unwrap();
        assert_eq!(inline.decorations[0].rtl, wrapper_rtl);
        let fragments = inline.decoration_fragments(&paragraph.layout);
        let screen_x = paragraph_screen_x(&decorated, paragraph);
        assert_eq!(fragments.len(), 1);
        assert!(screen_x + fragments[0].x0 < selected[0].x as f32);
        assert!(screen_x + fragments[0].x1 > (selected[0].x + selected[0].width) as f32);
        assert_eq!(fragments[0].border[1].width, 2, "right border");
        assert_eq!(fragments[0].border[3].width, 2, "left border");
        assert!(
            selected[0].x != plain_selected[0].x || selected[0].width != plain_selected[0].width,
            "wrapper padding and borders participate in line geometry"
        );
    }
}

#[test]
fn decorated_demoted_blocks_keep_source_mapping_in_joined_flow() {
    let html = r#"<html><head><style>
        div { margin:0; padding:0; text-indent:0 }
        p { display:inline; margin:0 3px; padding:3px 6px; border:2px solid #000; background:#ddd; }
        </style></head><body><div><p id="first">Hello</p><p id="second">World</p></div></body></html>"#;
    let probe = render(html, config());
    let (page, first) = span(&probe, "first", "Hello");
    let (_, second) = span(&probe, "second", "World");
    assert_eq!(first.text, "Hello");
    assert_eq!(second.text, "World");

    let Renderer::Parley(layout) = &probe.renderer else {
        panic!("Expected Parley");
    };
    let paragraph = layout
        .paragraphs
        .iter()
        .find(|paragraph| {
            paragraph
                .joined_note
                .as_ref()
                .is_some_and(|note| note.text == "HelloWorld")
        })
        .expect("demoted siblings should share one source-mapped paragraph");
    let inline = paragraph
        .inline_text
        .as_ref()
        .expect("joined text should retain its per-block box decorations");
    assert_eq!(inline.decorations.len(), 2);
    let fragments = inline.decoration_fragments(&paragraph.layout);
    assert_eq!(fragments.len(), 2);
    assert!(
        fragments
            .iter()
            .all(|fragment| { fragment.border[1].width == 2 && fragment.border[3].width == 2 })
    );
    assert_eq!(
        probe.page_for(&probe.fragment("first").unwrap()).unwrap(),
        page
    );
    assert_eq!(
        probe.page_for(&probe.fragment("second").unwrap()).unwrap(),
        page
    );
}

#[test]
fn decorated_ancestor_wrapper_keeps_demoted_blocks_in_joined_flow() {
    let html = r#"<html><head><style>
        div { margin:0; padding:0; text-indent:0 }
        .frame { padding:2px 4px; border:1px solid #000; background:#ddd; }
        p { display:inline; margin:0; padding:0; text-indent:0; }
        </style></head><body><div><span class="frame">
        <p id="first">First</p>
        <p id="second">Second</p>
        </span></div></body></html>"#;
    let probe = render(html, config());
    let (page, first) = span(&probe, "first", "First");
    let (_, second) = span(&probe, "second", "Second");
    assert_eq!(first.text, "First");
    assert_eq!(second.text, "Second");

    let Renderer::Parley(layout) = &probe.renderer else {
        panic!("Expected Parley");
    };
    let paragraph = layout
        .paragraphs
        .iter()
        .find(|paragraph| {
            paragraph
                .joined_note
                .as_ref()
                .is_some_and(|note| note.text == "First Second")
        })
        .expect("demoted siblings should remain in one source-mapped paragraph");
    let inline = paragraph
        .inline_text
        .as_ref()
        .expect("the geometric inline ancestor should be represented as a decoration");
    assert_eq!(inline.decorations.len(), 1);
    assert_eq!(inline.decorations[0].border[3].width, 1);
    assert_eq!(
        probe.page_for(&probe.fragment("second").unwrap()).unwrap(),
        page
    );
}

#[test]
fn nested_geometric_inline_wrappers_keep_distinct_spacers_and_source_ranges() {
    let html = r#"<html><head><style>p { margin:0; padding:0; text-indent:0 }
        .outer { padding:2px 4px; background:#ddd; border:1px solid #000; }
        .inner { margin:0 3px; padding:4px 6px; background:#bbb; border:3px solid #000; }
        </style></head><body><p><span class="outer" id="outer">outside
        <span class="inner" id="inner">inside words</span> after</span></p></body></html>"#;
    let mut decorated = render(html, config());
    let (page, selected) = span(&decorated, "inner", "inside words");
    assert_eq!(decorated.selection_rects(page, &selected).len(), 1);

    let Renderer::Parley(layout) = &decorated.renderer else {
        panic!("Expected Parley");
    };
    let paragraph = layout
        .paragraphs
        .iter()
        .find(|paragraph| {
            paragraph
                .inline_text
                .as_ref()
                .is_some_and(|inline| inline.decorations.len() == 2)
        })
        .expect("both nested boxes should remain source-mapped inline decorations");
    let inline = paragraph.inline_text.as_ref().unwrap();
    assert!(inline.boxes.is_empty());
    assert!(inline.decorations[0].source.start < inline.decorations[1].source.start);
    assert!(inline.decorations[0].source.end > inline.decorations[1].source.end);
    let spacer_ids: Vec<_> = paragraph
        .layout
        .lines()
        .flat_map(|line| line.items())
        .filter_map(|item| match item {
            PositionedLayoutItem::InlineBox(item) => Some(item.id),
            _ => None,
        })
        .collect();
    for decoration in &inline.decorations {
        assert!(spacer_ids.contains(&decoration.start_spacer));
        assert!(spacer_ids.contains(&decoration.end_spacer));
    }
    let fragments = inline.decoration_fragments(&paragraph.layout);
    assert!(
        fragments
            .iter()
            .any(|fragment| fragment.border[3].width == 1)
    );
    assert!(
        fragments
            .iter()
            .any(|fragment| fragment.border[3].width == 3)
    );
    let frame = decorated.capture(page).unwrap();
    assert!(frame.iter().any(|&pixel| pixel == 221));
    assert!(frame.iter().any(|&pixel| pixel == 187));
}

#[test]
fn child_owned_raster_floats_honor_clear_and_keep_box_paint() {
    let encoded =
        base64::engine::general_purpose::STANDARD.encode(include_bytes!("../../icon.png"));
    let href = format!("data:image/png;base64,{encoded}");
    let html = format!(
        r#"<html><head><style>
        p {{ margin:0; padding:0; text-indent:0 }}
        .outer {{ float:left; width:70%; margin:0; padding:0 }}
        .child {{ float:right; width:180px; margin:0; padding:0 }}
        </style></head><body><div class="outer"><p>Host
        <span class="child" id="child">Text begins before the two raster floats.
        <img id="first" alt="right float" src="{href}" style="float:right;width:32px;height:40px;margin:0;padding:0"/>
        More child text introduces a cleared raster float.
        <img id="cleared" alt="cleared float" src="{href}" style="float:left;width:24px;height:20px;clear:right;margin:0;padding:3px;border:2px solid #000;background:#bbb"/>
        Text after both images remains mapped to this child.</span> Host tail.</p></div></body></html>"#
    );
    let mut probe = render(
        &html,
        Settings {
            inline_block_mode: InlineBlockMode::BoxSizing,
            ..float_config()
        },
    );
    let (page, selection) = span(&probe, "child", "Text begins");
    assert!(!probe.selection_rects(page, &selection).is_empty());
    let frame = probe
        .capture(page)
        .expect("the decorated float should paint");
    let width = config().width as usize;

    let Renderer::Parley(layout) = &probe.renderer else {
        panic!("Expected Parley");
    };
    let child = layout
        .paragraphs
        .iter()
        .filter_map(|paragraph| paragraph.inline_text.as_ref())
        .flat_map(|inline| inline.boxes.iter())
        .find(|child| child.nested_raster_floats().len() == 2)
        .expect("both child-owned raster floats should share the nested contour");
    let [first, cleared] = child.nested_raster_floats() else {
        panic!("Expected exactly two child-owned raster floats");
    };
    assert!(
        cleared.outer_top >= first.outer_bottom,
        "clear:right must place the second float below the first right float"
    );

    let image = &layout.illustrations[cleared.illustration];
    let image_x = image
        .x
        .expect("the cleared image needs a horizontal position");
    let image_y = image.y.round() as usize;
    assert_eq!(
        cleared.spec.edges.borders.map(|border| border.width),
        [2; 4]
    );
    let settings = config();
    let screen_x = (settings.text_columns().start as i32 + image_x) as usize;
    let screen_y = settings.top_margin() as usize + image_y;
    assert_eq!(
        frame[(screen_y - 4) * width + screen_x],
        0,
        "top border is painted"
    );
    assert_eq!(
        frame[screen_y * width + screen_x - 3],
        187,
        "background fills the image padding"
    );
}

#[test]
fn nested_text_float_reflows_around_child_float_with_decorated_inline_text() {
    let html = r#"<html><head><style>
        p { margin:0; padding:0; text-indent:0 }
        .outer { float:left; width:70%; margin:0; padding:0 }
        .child { float:right; width:180px; margin:0; padding:0 }
        .marked { background:#bbb; padding:1px 3px; border-bottom:1px solid #000 }
        </style></head><body><div class="outer"><p>Host text before
        <span class="child" id="child">Child before <em class="marked">decorated words</em>
        <img id="child-image" src="diagram-a.png" style="float:left;width:72px;clear:right;margin:0;padding:0"/>
        child text continues after the image.</span> Host text follows the child float.</p></div></body></html>"#;
    let mut probe = render(
        html,
        Settings {
            inline_block_mode: InlineBlockMode::BoxSizing,
            ..float_config()
        },
    );
    let Renderer::Parley(layout) = &probe.renderer else {
        panic!("Expected Parley");
    };
    let child = layout
        .paragraphs
        .iter()
        .filter_map(|paragraph| paragraph.inline_text.as_ref())
        .flat_map(|inline| inline.boxes.iter())
        .find(|child| !child.nested_raster_floats().is_empty())
        .expect("the child-owned raster float should stay inside its text float");
    assert_eq!(child.nested_raster_floats().len(), 1);
    assert!(
        !child.inner_decoration_fragments().is_empty(),
        "decorated inline text should remain in the child layout"
    );
    let image_index = child.nested_raster_floats()[0].illustration;
    assert!(layout.illustrations[image_index].x.is_some());

    let (page, selection) = span(&probe, "child", "Child");
    assert!(!probe.selection_rects(page, &selection).is_empty());
    assert!(probe.capture(page).is_ok());
}

#[test]
fn auto_width_nested_text_float_reflows_around_a_bounded_child_float() {
    let html = r#"<html><head><style>
        p { margin:0; padding:0; text-indent:0 }
        .outer { float:left; width:70%; margin:0; padding:0 }
        .child { float:right; margin:0; padding:0 }
        .grandchild { float:left; width:64px; margin:0; padding:0 }
        </style></head><body><div class="outer"><p>Host text before
        <span class="child" id="child">The child has enough prose to establish its auto width
        <span class="grandchild" id="grandchild">Nested detail occupies its own bounded float.</span>
        and more prose after the nested float.</span> Host text follows the child.</p></div></body></html>"#;
    let mut probe = render(
        html,
        Settings {
            inline_block_mode: InlineBlockMode::BoxSizing,
            ..float_config()
        },
    );
    let Renderer::Parley(layout) = &probe.renderer else {
        panic!("Expected Parley");
    };
    let child = layout
        .paragraphs
        .iter()
        .filter_map(|paragraph| paragraph.inline_text.as_ref())
        .flat_map(|inline| inline.boxes.iter())
        .find(|child| !child.inner_boxes().is_empty())
        .expect("the auto-width text float should retain its nested child flow");
    assert_eq!(child.inner_boxes().len(), 1);

    let (page, selection) = span(&probe, "grandchild", "Nested detail");
    assert!(!probe.selection_rects(page, &selection).is_empty());
    assert!(probe.capture(page).is_ok());
}

#[test]
fn auto_width_owner_expands_to_contain_a_wider_nested_float() {
    let html = r#"<html><head><style>
        p { margin:0; padding:0; text-indent:0 }
        .outer { float:left; width:70%; margin:0; padding:0 }
        .child { float:right; margin:0; padding:0 }
        .grandchild { float:left; width:104px; margin:0; padding:0 }
        </style></head><body><div class="outer"><p>Host
        <span class="child" id="child">A
        <span class="grandchild" id="grandchild">One small child.</span>
        B</span> tail.</p></div></body></html>"#;
    let mut probe = render(
        html,
        Settings {
            inline_block_mode: InlineBlockMode::BoxSizing,
            ..float_config()
        },
    );
    let Renderer::Parley(layout) = &probe.renderer else {
        panic!("Expected Parley");
    };
    let owner = layout
        .paragraphs
        .iter()
        .filter_map(|paragraph| paragraph.inline_text.as_ref())
        .flat_map(|inline| inline.boxes.iter())
        .find(|owner| !owner.inner_boxes().is_empty())
        .expect("the auto-width owner should retain its nested float");
    let nested = &owner.inner_boxes()[0];
    assert!(nested.outer_width() >= 104.0);
    assert!(
        owner.outer_width() >= nested.outer_width(),
        "the auto-width owner must grow to contain the nested float"
    );

    let (page, selection) = span(&probe, "grandchild", "One small");
    assert!(!probe.selection_rects(page, &selection).is_empty());
    assert!(probe.capture(page).is_ok());
}

#[test]
fn auto_width_owner_max_width_contains_a_wider_nested_float() {
    let html = r#"<html><head><style>
        p { margin:0; padding:0; text-indent:0 }
        .outer { float:left; width:70%; margin:0; padding:0 }
        .child { float:right; max-width:90px; margin:0; padding:0 }
        .grandchild { float:left; width:104px; margin:0; padding:0 }
        </style></head><body><div class="outer"><p>Host
        <span class="child" id="child"><span id="before">Before</span>
        <span class="grandchild" id="grandchild">Wide child text.</span>
        <span id="after">After.</span></span> tail.</p></div></body></html>"#;
    let mut probe = render(
        html,
        Settings {
            inline_block_mode: InlineBlockMode::BoxSizing,
            ..float_config()
        },
    );
    let Renderer::Parley(layout) = &probe.renderer else {
        panic!("Expected Parley");
    };
    let owner = layout
        .paragraphs
        .iter()
        .filter_map(|paragraph| paragraph.inline_text.as_ref())
        .flat_map(|inline| inline.boxes.iter())
        .find(|owner| owner.inner_boxes().len() == 1 && owner.outer_width() <= 90.5)
        .expect("the capped text float should retain its nested float");
    assert!(owner.outer_width() <= 90.5);
    let nested = &owner.inner_boxes()[0];
    assert!(nested.outer_width() >= 104.0);
    let (page, selection) = span(&probe, "grandchild", "Wide child");
    let selection_rects = probe.selection_rects(page, &selection);
    assert!(!selection_rects.is_empty());
    let frame = probe.capture(page).unwrap();
    let stride = probe.settings.width as usize;
    let has_ink_in = |rects: &[crate::selection::HighlightRect]| {
        rects.iter().any(|rect| {
            let x0 = rect.x.max(0) as usize;
            let y0 = rect.y.max(0) as usize;
            let x1 = (rect.x + rect.width)
                .min(probe.settings.width as i32)
                .max(0) as usize;
            let y1 = (rect.y + rect.height)
                .min(probe.settings.height as i32)
                .max(0) as usize;
            (y0..y1).any(|y| (x0..x1).any(|x| frame[y * stride + x] < 220))
        })
    };
    assert!(
        has_ink_in(&selection_rects),
        "the selected nested text must be painted in its source-mapped bounds"
    );
    for (id, word) in [("before", "Before"), ("after", "After.")] {
        let (_, selection) = span(&probe, id, word);
        let rects = probe.selection_rects(page, &selection);
        assert!(!rects.is_empty(), "{word} must retain source selection");
        assert!(
            has_ink_in(&rects),
            "{word} must be painted when a wider child float overflows the capped owner"
        );
    }
    if let Some(folder) = std::env::var_os("READER_INLINE_BLOCK_CAPTURES") {
        let folder = std::path::Path::new(&folder);
        std::fs::create_dir_all(folder).unwrap();
        image::save_buffer(
            folder.join("float-owner-max-width.png"),
            &frame,
            probe.settings.width,
            probe.settings.height,
            image::ColorType::L8,
        )
        .unwrap();
    }
}

#[test]
fn auto_width_owner_max_width_reflows_an_auto_sized_nested_float() {
    let html = r#"<html><head><style>
        p { margin:0; padding:0; text-indent:0 }
        .outer { float:left; width:70%; margin:0; padding:0 }
        .child { float:right; max-width:90px; margin:0; padding:0 }
        .grandchild { float:left; margin:0; padding:0 }
        </style></head><body><div class="outer"><p>Host
        <span class="child" id="child"><span id="before">Before</span>
        <span class="grandchild" id="grandchild">three four one two five six seven eight nine ten</span>
        <span id="after">After.</span></span> tail.</p></div></body></html>"#;
    let mut probe = render(
        html,
        Settings {
            inline_block_mode: InlineBlockMode::BoxSizing,
            ..float_config()
        },
    );
    let Renderer::Parley(layout) = &probe.renderer else {
        panic!("Expected Parley");
    };
    let owners = layout
        .paragraphs
        .iter()
        .filter_map(|paragraph| paragraph.inline_text.as_ref())
        .flat_map(|inline| inline.boxes.iter())
        .collect::<Vec<_>>();
    let widths = owners
        .iter()
        .map(|owner| (owner.outer_width(), owner.inner_boxes().len()))
        .collect::<Vec<_>>();
    let owner = owners
        .into_iter()
        .find(|owner| owner.inner_boxes().len() == 1 && owner.outer_width() <= 90.5)
        .unwrap_or_else(|| {
            panic!("the capped parent should retain its nested float; found {widths:?}")
        });
    let nested = &owner.inner_boxes()[0];
    assert!(owner.outer_width() <= 90.5);
    assert!(
        nested.outer_width() <= 90.5,
        "the auto-sized nested float must reflow to the capped owner's width"
    );

    let (page, selection) = span(&probe, "grandchild", "three four");
    let rects = probe.selection_rects(page, &selection);
    assert!(
        !rects.is_empty(),
        "nested text must remain source-selectable"
    );
    let frame = probe.capture(page).unwrap();
    let stride = probe.settings.width as usize;
    let visible_ink = |rects: &[crate::selection::HighlightRect]| {
        rects.iter().any(|rect| {
            let x0 = rect.x.max(0) as usize;
            let y0 = rect.y.max(0) as usize;
            let x1 = (rect.x + rect.width)
                .min(probe.settings.width as i32)
                .max(0) as usize;
            let y1 = (rect.y + rect.height)
                .min(probe.settings.height as i32)
                .max(0) as usize;
            (y0..y1).any(|y| (x0..x1).any(|x| frame[y * stride + x] < 220))
        })
    };
    assert!(visible_ink(&rects), "nested text must remain painted");
    for (id, word) in [("before", "Before"), ("after", "After.")] {
        let (_, selection) = span(&probe, id, word);
        let rects = probe.selection_rects(page, &selection);
        assert!(!rects.is_empty(), "{word} must remain source-selectable");
        assert!(visible_ink(&rects), "{word} must remain painted");
    }
    if let Some(folder) = std::env::var_os("READER_INLINE_BLOCK_CAPTURES") {
        let folder = std::path::Path::new(&folder);
        std::fs::create_dir_all(folder).unwrap();
        image::save_buffer(
            folder.join("nested-auto-float-max-width-owner.png"),
            &frame,
            probe.settings.width,
            probe.settings.height,
            image::ColorType::L8,
        )
        .unwrap();
    }
}

#[test]
fn auto_width_owner_max_width_right_aligns_a_wider_nested_float() {
    let html = r#"<html><head><style>
        p { margin:0; padding:0; text-indent:0 }
        .outer { float:right; width:70%; margin:0; padding:0 }
        .child { float:right; max-width:90px; margin:0; padding:0 }
        .grandchild { float:right; width:104px; margin:0; padding:0 }
        </style></head><body><div class="outer"><p>Host
        <span class="child" id="child"><span id="before">Before</span>
        <span class="grandchild" id="grandchild">three four one two five six seven eight nine ten</span>
        <span id="after">After.</span></span> tail.</p></div></body></html>"#;
    let mut probe = render(
        html,
        Settings {
            inline_block_mode: InlineBlockMode::BoxSizing,
            ..float_config()
        },
    );
    let Renderer::Parley(layout) = &probe.renderer else {
        panic!("Expected Parley");
    };
    let owner = layout
        .paragraphs
        .iter()
        .filter_map(|paragraph| paragraph.inline_text.as_ref())
        .flat_map(|inline| inline.boxes.iter())
        .find(|owner| owner.inner_boxes().len() == 1 && owner.outer_width() <= 90.5)
        .expect("the capped parent should retain its nested right float");
    let nested = &owner.inner_boxes()[0];
    assert!(owner.outer_width() <= 90.5);
    assert!(nested.outer_width() >= 104.0);
    assert!(nested.x < 0.0, "the overwide right float must extend left");
    assert!(
        (nested.x + nested.size[0] - owner.size[0]).abs() <= 1.0,
        "the nested float's right edge must align with the capped owner's right edge"
    );

    let (page, selection) = span(&probe, "grandchild", "three four");
    let rects = probe.selection_rects(page, &selection);
    assert!(
        !rects.is_empty(),
        "nested text must remain source-selectable"
    );
    let frame = probe.capture(page).unwrap();
    let stride = probe.settings.width as usize;
    let visible_ink = |rects: &[crate::selection::HighlightRect]| {
        rects.iter().any(|rect| {
            let x0 = rect.x.max(0) as usize;
            let y0 = rect.y.max(0) as usize;
            let x1 = (rect.x + rect.width)
                .min(probe.settings.width as i32)
                .max(0) as usize;
            let y1 = (rect.y + rect.height)
                .min(probe.settings.height as i32)
                .max(0) as usize;
            (y0..y1).any(|y| (x0..x1).any(|x| frame[y * stride + x] < 220))
        })
    };
    assert!(visible_ink(&rects), "nested text must remain painted");
    for (id, word) in [("before", "Before"), ("after", "After.")] {
        let (_, selection) = span(&probe, id, word);
        let rects = probe.selection_rects(page, &selection);
        assert!(!rects.is_empty(), "{word} must remain source-selectable");
        assert!(visible_ink(&rects), "{word} must remain painted");
    }
    if let Some(folder) = std::env::var_os("READER_INLINE_BLOCK_CAPTURES") {
        let folder = std::path::Path::new(&folder);
        std::fs::create_dir_all(folder).unwrap();
        image::save_buffer(
            folder.join("nested-right-overwide-float.png"),
            &frame,
            probe.settings.width,
            probe.settings.height,
            image::ColorType::L8,
        )
        .unwrap();
    }
}

#[test]
fn auto_width_owner_can_contain_a_nested_text_float_wider_than_the_page() {
    let html = r#"<html><head><style>
        p { margin:0; padding:0; text-indent:0 }
        .outer { float:right; width:70%; margin:0; padding:0 }
        .child { float:right; max-width:90px; margin:0; padding:0 }
        .grandchild { float:right; width:700px; margin:0; padding:0 }
        </style></head><body><div class="outer"><p>Host
        <span class="child" id="child"><span id="before">Before</span>
        <span class="grandchild" id="grandchild">one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen sixteen seventeen eighteen nineteen twenty</span>
        <span id="after">After.</span></span> tail.</p></div></body></html>"#;
    let mut probe = render(
        html,
        Settings {
            inline_block_mode: InlineBlockMode::BoxSizing,
            ..float_config()
        },
    );
    let Renderer::Parley(layout) = &probe.renderer else {
        panic!("Expected Parley");
    };
    let owner = layout
        .paragraphs
        .iter()
        .filter_map(|paragraph| paragraph.inline_text.as_ref())
        .flat_map(|inline| inline.boxes.iter())
        .find(|owner| owner.inner_boxes().len() == 1 && owner.outer_width() <= 90.5)
        .expect("the capped owner should retain its page-wide nested float");
    let nested = &owner.inner_boxes()[0];
    assert!(owner.outer_width() <= 90.5);
    assert!(nested.outer_width() > probe.settings.width as f32);
    assert!(nested.x < 0.0);
    assert!(
        (nested.x + nested.size[0] - owner.size[0]).abs() <= 1.0,
        "the page-wide right float must preserve its owner-aligned right edge"
    );

    let start = probe
        .matches("seven eight")
        .into_iter()
        .next()
        .expect("visible nested text should remain searchable");
    let end = Anchor {
        raw_caret: None,
        offset: start.offset + "seven eight".len(),
        ..start.clone()
    };
    let selection = probe.select_range(&start, &end).unwrap();
    assert_eq!(selection.text, "seven eight");
    let page = probe.page_for(&start).unwrap();
    let rects = probe.selection_rects(page, &selection);
    assert!(
        !rects.is_empty(),
        "nested text must remain source-selectable"
    );
    let frame = probe.capture(page).unwrap();
    let stride = probe.settings.width as usize;
    assert!(rects.iter().any(|rect| {
        let x0 = rect.x.max(0) as usize;
        let y0 = rect.y.max(0) as usize;
        let x1 = (rect.x + rect.width)
            .min(probe.settings.width as i32)
            .max(0) as usize;
        let y1 = (rect.y + rect.height)
            .min(probe.settings.height as i32)
            .max(0) as usize;
        (y0..y1).any(|y| (x0..x1).any(|x| frame[y * stride + x] < 220))
    }));
    for (id, word) in [("before", "Before"), ("after", "After.")] {
        let (_, selection) = span(&probe, id, word);
        let rects = probe.selection_rects(page, &selection);
        assert!(!rects.is_empty(), "{word} must remain source-selectable");
    }
    if let Some(folder) = std::env::var_os("READER_INLINE_BLOCK_CAPTURES") {
        let folder = std::path::Path::new(&folder);
        std::fs::create_dir_all(folder).unwrap();
        image::save_buffer(
            folder.join("nested-text-float-wider-than-page.png"),
            &frame,
            probe.settings.width,
            probe.settings.height,
            image::ColorType::L8,
        )
        .unwrap();
    }
}

#[test]
fn auto_width_owner_can_contain_a_nested_raster_float_wider_than_the_page() {
    let encoded =
        base64::engine::general_purpose::STANDARD.encode(include_bytes!("../../icon.png"));
    let href = format!("data:image/png;base64,{encoded}");
    let html = format!(
        r#"<html><head><style>
        p {{ margin:0; padding:0; text-indent:0 }}
        .outer {{ float:right; width:70%; margin:0; padding:0 }}
        .child {{ float:right; max-width:90px; margin:0; padding:0 }}
        </style></head><body><div class="outer"><p>Host
        <span class="child" id="child"><span id="before">Before</span>
        <img id="wide-raster" src="{href}" style="float:right;width:1800px;height:40px;margin:0;padding:2px;border:2px solid #000;background:#bbb"/>
        <span id="after">After.</span></span> tail.</p></div></body></html>"#
    );
    let mut probe = render(
        &html,
        Settings {
            inline_block_mode: InlineBlockMode::BoxSizing,
            ..float_config()
        },
    );
    let Renderer::Parley(layout) = &probe.renderer else {
        panic!("Expected Parley");
    };
    let owner = layout
        .paragraphs
        .iter()
        .filter_map(|paragraph| paragraph.inline_text.as_ref())
        .flat_map(|inline| inline.boxes.iter())
        .find(|owner| owner.nested_raster_floats().len() == 1 && owner.outer_width() <= 90.5)
        .expect("the capped owner should retain its page-wide raster float");
    let raster = &owner.nested_raster_floats()[0];
    assert!(owner.outer_width() <= 90.5);
    assert_eq!(raster.display.0, 1800);
    assert!(raster.content_left < 0);
    assert!(raster.outer_left < 0);
    assert!(
        (raster.outer_left as f32 + raster.spec.width as f32 - owner.size[0]).abs() <= 1.0,
        "the page-wide raster must keep its right edge aligned with the capped owner"
    );

    let illustration = &layout.illustrations[raster.illustration];
    assert_eq!(illustration.display.0, 1800);
    assert!(illustration.x.is_some_and(|x| x < 0));
    let (page, selection) = span(&probe, "before", "Before");
    let before = probe.selection_rects(page, &selection);
    let (_, selection) = span(&probe, "after", "After.");
    let after = probe.selection_rects(page, &selection);
    assert!(!before.is_empty());
    assert!(!after.is_empty());

    let range = probe.pages.range(page).unwrap();
    let (left, top) = illustration.origin_signed(range.start, &probe.settings.text_columns());
    let visible_left = left.max(0) as f32;
    let visible_right =
        (left + illustration.display.0 as i32).min(probe.settings.width as i32) as f32;
    assert!(visible_left < visible_right);
    assert!(
        probe
            .illustration_at(
                page,
                visible_left + 1.0,
                probe.settings.top_margin() as f32 + top as f32 + 1.0
            )
            .is_some()
    );
    assert!(
        probe
            .illustration_at(
                page,
                visible_right + 1.0,
                probe.settings.top_margin() as f32 + top as f32 + 1.0
            )
            .is_none()
    );

    let frame = probe.capture(page).unwrap();
    let stride = probe.settings.width as usize;
    let visible_ink = |rects: &[crate::selection::HighlightRect]| {
        rects.iter().any(|rect| {
            let x0 = rect.x.max(0) as usize;
            let y0 = rect.y.max(0) as usize;
            let x1 = (rect.x + rect.width)
                .min(probe.settings.width as i32)
                .max(0) as usize;
            let y1 = (rect.y + rect.height)
                .min(probe.settings.height as i32)
                .max(0) as usize;
            (y0..y1).any(|y| (x0..x1).any(|x| frame[y * stride + x] < 220))
        })
    };
    assert!(visible_ink(&before));
    assert!(visible_ink(&after));
    if let Some(folder) = std::env::var_os("READER_INLINE_BLOCK_CAPTURES") {
        let folder = std::path::Path::new(&folder);
        std::fs::create_dir_all(folder).unwrap();
        image::save_buffer(
            folder.join("nested-raster-float-wider-than-page.png"),
            &frame,
            probe.settings.width,
            probe.settings.height,
            image::ColorType::L8,
        )
        .unwrap();
    }
}

#[test]
fn auto_width_owner_can_clip_a_nested_left_raster_float_at_the_page_edge() {
    let encoded =
        base64::engine::general_purpose::STANDARD.encode(include_bytes!("../../icon.png"));
    let href = format!("data:image/png;base64,{encoded}");
    let html = format!(
        r#"<html><head><style>
        p {{ margin:0; padding:0; text-indent:0 }}
        .outer {{ float:left; width:70%; margin:0; padding:0 }}
        .child {{ float:left; max-width:90px; margin:0; padding:0 }}
        </style></head><body><div class="outer"><p>Host
        <span class="child" id="child"><span id="before">Before</span>
        <img id="wide-raster" src="{href}" style="float:left;width:1800px;height:40px;margin:0;padding:2px;border:2px solid #000;background:#bbb"/>
        <span id="after">After.</span></span> tail.</p></div></body></html>"#
    );
    let mut probe = render(
        &html,
        Settings {
            inline_block_mode: InlineBlockMode::BoxSizing,
            ..float_config()
        },
    );
    let Renderer::Parley(layout) = &probe.renderer else {
        panic!("Expected Parley");
    };
    let owner = layout
        .paragraphs
        .iter()
        .filter_map(|paragraph| paragraph.inline_text.as_ref())
        .flat_map(|inline| inline.boxes.iter())
        .find(|owner| owner.nested_raster_floats().len() == 1 && owner.outer_width() <= 90.5)
        .expect("the capped owner should retain its page-wide left raster float");
    let raster = &owner.nested_raster_floats()[0];
    assert!(owner.outer_width() <= 90.5);
    assert_eq!(raster.display.0, 1800);
    assert!(raster.outer_left + raster.spec.width as i32 > probe.settings.width as i32);
    assert!(
        raster.outer_left.abs() <= 1,
        "the overwide left raster should keep its left edge aligned with the capped owner"
    );

    let illustration = &layout.illustrations[raster.illustration];
    assert_eq!(illustration.display.0, 1800);
    assert!(illustration.x.is_some_and(|x| x >= 0));
    let (page, selection) = span(&probe, "before", "Before");
    let before = probe.selection_rects(page, &selection);
    let (_, selection) = span(&probe, "after", "After.");
    let after = probe.selection_rects(page, &selection);
    assert!(!before.is_empty());
    assert!(!after.is_empty());

    let range = probe.pages.range(page).unwrap();
    let (left, top) = illustration.origin_signed(range.start, &probe.settings.text_columns());
    let visible_left = left.max(0) as f32;
    let visible_right =
        (left + illustration.display.0 as i32).min(probe.settings.width as i32) as f32;
    assert!(visible_left < visible_right);
    let image_y = probe.settings.top_margin() as f32 + top as f32 + 1.0;
    assert!(
        probe
            .illustration_at(page, visible_right - 1.0, image_y)
            .is_some()
    );
    assert!(
        probe
            .illustration_at(page, visible_right + 1.0, image_y)
            .is_none()
    );

    let frame = probe.capture(page).unwrap();
    let stride = probe.settings.width as usize;
    let visible_ink = |rects: &[crate::selection::HighlightRect]| {
        rects.iter().any(|rect| {
            let x0 = rect.x.max(0) as usize;
            let y0 = rect.y.max(0) as usize;
            let x1 = (rect.x + rect.width)
                .min(probe.settings.width as i32)
                .max(0) as usize;
            let y1 = (rect.y + rect.height)
                .min(probe.settings.height as i32)
                .max(0) as usize;
            (y0..y1).any(|y| (x0..x1).any(|x| frame[y * stride + x] < 220))
        })
    };
    assert!(visible_ink(&before));
    assert!(visible_ink(&after));
    if let Some(folder) = std::env::var_os("READER_INLINE_BLOCK_CAPTURES") {
        let folder = std::path::Path::new(&folder);
        std::fs::create_dir_all(folder).unwrap();
        image::save_buffer(
            folder.join("nested-raster-float-wider-than-page-left.png"),
            &frame,
            probe.settings.width,
            probe.settings.height,
            image::ColorType::L8,
        )
        .unwrap();
    }
}

#[test]
fn auto_width_owner_max_width_right_aligns_a_wider_nested_raster_float() {
    let encoded =
        base64::engine::general_purpose::STANDARD.encode(include_bytes!("../../icon.png"));
    let href = format!("data:image/png;base64,{encoded}");
    let html = format!(
        r#"<html><head><style>
        p {{ margin:0; padding:0; text-indent:0 }}
        .outer {{ float:right; width:70%; margin:0; padding:0 }}
        .child {{ float:right; max-width:90px; margin:0; padding:0 }}
        </style></head><body><div class="outer"><p>Host
        <span class="child" id="child"><span id="before">Before</span>
        <img id="wide-raster" src="{href}" style="float:right;width:104px;height:24px;margin:0;padding:0"/>
        <span id="after">After.</span></span> tail.</p></div></body></html>"#
    );
    let mut probe = render(
        &html,
        Settings {
            inline_block_mode: InlineBlockMode::BoxSizing,
            ..float_config()
        },
    );
    let Renderer::Parley(layout) = &probe.renderer else {
        panic!("Expected Parley");
    };
    let owner = layout
        .paragraphs
        .iter()
        .filter_map(|paragraph| paragraph.inline_text.as_ref())
        .flat_map(|inline| inline.boxes.iter())
        .find(|owner| owner.nested_raster_floats().len() == 1 && owner.outer_width() <= 90.5)
        .expect("the capped parent should retain its nested right raster float");
    let raster = &owner.nested_raster_floats()[0];
    assert!(owner.outer_width() <= 90.5);
    assert_eq!(raster.display.0, 104);
    assert!(raster.content_left < 0);
    assert!(raster.outer_left < 0);
    assert!(
        (raster.outer_left as f32 + raster.spec.width as f32 - owner.size[0]).abs() <= 1.0,
        "the raster's outer edge must align with the capped owner's right edge"
    );
    assert!(
        (raster.content_left as f32 + raster.display.0 as f32 - owner.size[0]).abs() <= 1.0,
        "the raster's right edge must align with the capped owner's right edge"
    );
    assert_eq!(layout.illustrations.len(), 1);
    let image_x = layout.illustrations[0]
        .x
        .expect("the raster must be positioned");
    assert!(image_x > 0);
    assert!(image_x + raster.display.0 as i32 <= probe.settings.width as i32);

    let (page, selection) = span(&probe, "before", "Before");
    let before_rects = probe.selection_rects(page, &selection);
    let (_, selection) = span(&probe, "after", "After.");
    let after_rects = probe.selection_rects(page, &selection);
    assert!(!before_rects.is_empty());
    assert!(!after_rects.is_empty());
    let frame = probe.capture(page).unwrap();
    let stride = probe.settings.width as usize;
    let visible_ink = |rects: &[crate::selection::HighlightRect]| {
        rects.iter().any(|rect| {
            let x0 = rect.x.max(0) as usize;
            let y0 = rect.y.max(0) as usize;
            let x1 = (rect.x + rect.width)
                .min(probe.settings.width as i32)
                .max(0) as usize;
            let y1 = (rect.y + rect.height)
                .min(probe.settings.height as i32)
                .max(0) as usize;
            (y0..y1).any(|y| (x0..x1).any(|x| frame[y * stride + x] < 220))
        })
    };
    assert!(visible_ink(&before_rects));
    assert!(visible_ink(&after_rects));
    if let Some(folder) = std::env::var_os("READER_INLINE_BLOCK_CAPTURES") {
        let folder = std::path::Path::new(&folder);
        std::fs::create_dir_all(folder).unwrap();
        image::save_buffer(
            folder.join("nested-right-overwide-raster-float.png"),
            &frame,
            probe.settings.width,
            probe.settings.height,
            image::ColorType::L8,
        )
        .unwrap();
    }
}

#[test]
fn auto_width_owner_max_width_contains_a_wider_nested_raster_float() {
    let encoded =
        base64::engine::general_purpose::STANDARD.encode(include_bytes!("../../icon.png"));
    let href = format!("data:image/png;base64,{encoded}");
    let html = format!(
        r#"<html><head><style>
        p {{ margin:0; padding:0; text-indent:0 }}
        .outer {{ float:left; width:70%; margin:0; padding:0 }}
        .child {{ float:right; max-width:90px; margin:0; padding:0 }}
        </style></head><body><div class="outer"><p>Host
        <span class="child" id="child"><span id="before">Before</span>
        <img id="wide-raster" src="{href}" style="float:left;width:104px;height:24px;margin:0;padding:0"/>
        <span id="after">After.</span></span> tail.</p></div></body></html>"#
    );
    let mut probe = render(
        &html,
        Settings {
            inline_block_mode: InlineBlockMode::BoxSizing,
            ..float_config()
        },
    );
    let Renderer::Parley(layout) = &probe.renderer else {
        panic!("Expected Parley");
    };
    let owner = layout
        .paragraphs
        .iter()
        .filter_map(|paragraph| paragraph.inline_text.as_ref())
        .flat_map(|inline| inline.boxes.iter())
        .find(|owner| owner.nested_raster_floats().len() == 1)
        .expect("the capped owner should retain the nested raster float");
    assert!(owner.outer_width() <= 90.5);
    assert_eq!(layout.illustrations.len(), 1);
    assert_eq!(layout.illustrations[0].display.0, 104);
    assert!(layout.illustrations[0].x.is_some());
    assert!(layout.illustrations[0].render_line.is_some());

    let (page, nested_text) = span(&probe, "before", "Before");
    let before_rects = probe.selection_rects(page, &nested_text);
    let (_, after) = span(&probe, "after", "After.");
    let after_rects = probe.selection_rects(page, &after);
    assert!(!before_rects.is_empty());
    assert!(!after_rects.is_empty());
    let frame = probe.capture(page).unwrap();
    let stride = probe.settings.width as usize;
    let visible_ink = |rects: &[crate::selection::HighlightRect]| {
        rects.iter().any(|rect| {
            let x0 = rect.x.max(0) as usize;
            let y0 = rect.y.max(0) as usize;
            let x1 = (rect.x + rect.width)
                .min(probe.settings.width as i32)
                .max(0) as usize;
            let y1 = (rect.y + rect.height)
                .min(probe.settings.height as i32)
                .max(0) as usize;
            (y0..y1).any(|y| (x0..x1).any(|x| frame[y * stride + x] < 220))
        })
    };
    assert!(visible_ink(&before_rects));
    assert!(visible_ink(&after_rects));
    if let Some(folder) = std::env::var_os("READER_INLINE_BLOCK_CAPTURES") {
        let folder = std::path::Path::new(&folder);
        std::fs::create_dir_all(folder).unwrap();
        image::save_buffer(
            folder.join("raster-float-owner-max-width.png"),
            &frame,
            probe.settings.width,
            probe.settings.height,
            image::ColorType::L8,
        )
        .unwrap();
    }
}

#[test]
fn auto_width_owner_expands_to_contain_a_wider_raster_float() {
    let encoded =
        base64::engine::general_purpose::STANDARD.encode(include_bytes!("../../icon.png"));
    let href = format!("data:image/png;base64,{encoded}");
    let html = format!(
        r#"<html><head><style>
        p {{ margin:0; padding:0; text-indent:0 }}
        .outer {{ float:left; width:70%; margin:0; padding:0 }}
        .child {{ float:right; margin:0; padding:0 }}
        </style></head><body><div class="outer"><p>Host
        <span class="child" id="child">A
        <img id="wide-raster" src="{href}" style="float:right;width:104px;height:24px;margin:0;padding:0"/>
        B</span> tail.</p></div></body></html>"#
    );
    let mut probe = render(
        &html,
        Settings {
            inline_block_mode: InlineBlockMode::BoxSizing,
            ..float_config()
        },
    );
    let Renderer::Parley(layout) = &probe.renderer else {
        panic!("Expected Parley");
    };
    let owner = layout
        .paragraphs
        .iter()
        .filter_map(|paragraph| paragraph.inline_text.as_ref())
        .flat_map(|inline| inline.boxes.iter())
        .find(|owner| !owner.nested_raster_floats().is_empty())
        .expect("the auto-width text owner should retain its raster float");
    assert_eq!(owner.nested_raster_floats().len(), 1);
    assert!(owner.outer_width() >= 104.0);
    assert_eq!(layout.illustrations.len(), 1);
    assert!(layout.illustrations[0].x.is_some());

    let (page, selection) = span(&probe, "child", "A");
    assert!(!probe.selection_rects(page, &selection).is_empty());
    assert!(probe.capture(page).is_ok());
}

#[test]
fn nested_text_float_keeps_a_bounded_block_image_with_a_nested_float() {
    let encoded =
        base64::engine::general_purpose::STANDARD.encode(include_bytes!("../../icon.png"));
    let href = format!("data:image/png;base64,{encoded}");
    let html = format!(
        r#"<html><head><style>
        p {{ margin:0; padding:0; text-indent:0 }}
        .outer {{ float:left; width:70%; margin:0; padding:0 }}
        .child {{ float:right; margin:0; padding:0 }}
        .grandchild {{ float:left; width:64px; margin:0; padding:0 }}
        .block-image {{ display:block; width:32px; height:24px; margin:0; padding:0 }}
        </style></head><body><div class="outer"><p>Host
        <span class="child" id="child">Text before
        <img class="block-image" id="nested-block-image" src="{href}"/>
        text after <span class="grandchild" id="grandchild">Nested text remains selectable.</span>
        trailing child text.</span> Host tail.</p></div></body></html>"#
    );
    let mut probe = render(
        &html,
        Settings {
            inline_block_mode: InlineBlockMode::BoxSizing,
            ..float_config()
        },
    );
    let Renderer::Parley(layout) = &probe.renderer else {
        panic!("Expected Parley");
    };
    let outer = layout
        .paragraphs
        .iter()
        .filter_map(|paragraph| paragraph.inline_text.as_ref())
        .flat_map(|inline| inline.boxes.iter())
        .find(|owner| {
            !owner.inner_boxes().is_empty()
                && owner
                    .layout
                    .lines()
                    .flat_map(|line| line.items())
                    .any(|item| {
                        matches!(item, PositionedLayoutItem::InlineBox(item)
                        if item.kind == parley::InlineBoxKind::Block)
                    })
        })
        .expect("the nested text float should own its block image and nested float");
    assert!(outer.outer_width() >= 32.0);
    assert_eq!(outer.inner_boxes().len(), 1);
    assert_eq!(layout.illustrations.len(), 1);
    assert!(layout.illustrations[0].x.is_some());
    assert!(layout.illustrations[0].render_line.is_some());

    let (page, selection) = span(&probe, "grandchild", "Nested text remains");
    assert!(!probe.selection_rects(page, &selection).is_empty());
    assert!(probe.capture(page).is_ok());
}

#[test]
fn nested_text_float_keeps_ordinary_first_letter_styling_with_a_child_float() {
    let html = r#"<html><head><style>
        p { margin:0; padding:0; text-indent:0 }
        p::first-letter { font-size:150%; font-weight:bold; color:#555 }
        .outer { float:left; width:70%; margin:0; padding:0 }
        .child { float:right; margin:0; padding:0 }
        .grandchild { float:left; width:64px; margin:0; padding:0 }
        </style></head><body><div class="outer"><p><span class="child" id="child">Nested owner begins with a styled initial and continues through enough text to wrap around its child float. <span class="grandchild" id="grandchild">Nested child text remains selectable.</span> The owner continues after the child.</span> Host tail.</p></div></body></html>"#;
    let mut probe = render(
        html,
        Settings {
            inline_block_mode: InlineBlockMode::BoxSizing,
            ..float_config()
        },
    );
    let Renderer::Parley(layout) = &probe.renderer else {
        panic!("Expected Parley");
    };
    let nested_owner = layout
        .paragraphs
        .iter()
        .filter_map(|paragraph| paragraph.inline_text.as_ref())
        .flat_map(|inline| inline.boxes.iter())
        .find(|owner| {
            !owner.inner_boxes().is_empty()
                && owner.layout.lines().any(|line| {
                    line.items().any(|item| {
                        matches!(
                            item,
                            PositionedLayoutItem::GlyphRun(glyphs)
                                if glyphs.run().font_size() > config().font_size
                        )
                    })
                })
        })
        .expect("the nested owner should retain its child float and styled first letter");
    assert_eq!(nested_owner.inner_boxes().len(), 1);

    let (page, selection) = span(&probe, "grandchild", "Nested child text");
    assert!(!probe.selection_rects(page, &selection).is_empty());
    assert!(probe.capture(page).is_ok());
}

#[test]
fn auto_width_nested_text_float_combines_inline_and_sibling_raster_float_flow() {
    let encoded =
        base64::engine::general_purpose::STANDARD.encode(include_bytes!("../../icon.png"));
    let href = format!("data:image/png;base64,{encoded}");
    let html = format!(
        r#"<html><head><style>
        p {{ margin:0; padding:0; text-indent:0 }}
        .outer {{ float:left; width:70%; margin:0; padding:0 }}
        .child {{ float:right; margin:0; padding:0 }}
        .grandchild {{ float:left; width:64px; margin:0; padding:0 }}
        img {{ display:inline; width:16px; height:16px }}
        </style></head><body><div class="outer"><p>Host text before
        <span class="child" id="child">The child owns an inline image
        <img id="inline-image" src="{href}"/> and a sibling raster float
        <img id="raster-float" src="{href}" style="float:right;width:24px;height:24px;margin:0;padding:0"/>
        before a nested text float
        <span class="grandchild" id="grandchild">Nested detail stays selectable.</span>
        with more prose after both items.</span> Host text follows the child.</p></div></body></html>"#
    );
    let mut probe = render(
        &html,
        Settings {
            inline_block_mode: InlineBlockMode::BoxSizing,
            ..float_config()
        },
    );
    let Renderer::Parley(layout) = &probe.renderer else {
        panic!("Expected Parley");
    };
    let child = layout
        .paragraphs
        .iter()
        .filter_map(|paragraph| paragraph.inline_text.as_ref())
        .flat_map(|inline| inline.boxes.iter())
        .find(|child| !child.inner_boxes().is_empty())
        .expect("the text float should retain both nested text and raster float flow");
    assert_eq!(child.inner_boxes().len(), 1);
    assert_eq!(child.nested_raster_floats().len(), 1);
    assert_eq!(layout.illustrations.len(), 2);
    assert!(layout.illustrations.iter().all(|image| image.x.is_some()));
    assert!(
        layout
            .illustrations
            .iter()
            .all(|image| image.render_line.is_some())
    );

    let (page, selection) = span(&probe, "grandchild", "Nested detail");
    assert!(!probe.selection_rects(page, &selection).is_empty());
    assert!(probe.capture(page).is_ok());
}

#[test]
fn auto_width_nested_text_float_keeps_a_raster_float_owned_by_its_child() {
    let encoded =
        base64::engine::general_purpose::STANDARD.encode(include_bytes!("../../icon.png"));
    let href = format!("data:image/png;base64,{encoded}");
    let html = format!(
        r#"<html><head><style>
        p {{ margin:0; padding:0; text-indent:0 }}
        .outer {{ float:left; width:70%; margin:0; padding:0 }}
        .child {{ float:right; margin:0; padding:0 }}
        .grandchild {{ float:left; width:128px; margin:0; padding:0 }}
        img {{ width:20px; height:20px }}
        </style></head><body><div class="outer"><p>Host text before
        <span class="child" id="child">The outer float carries enough prose to establish its auto width
        <span class="grandchild" id="grandchild">Nested detail wraps around its own raster image
        <img id="owned-raster-float" src="{href}" style="float:right;width:20px;height:20px;margin:0;padding:0"/>
        and keeps its text mapped.</span>
        and more prose after the nested float.</span> Host text follows the child.</p></div></body></html>"#
    );
    let mut probe = render(
        &html,
        Settings {
            inline_block_mode: InlineBlockMode::BoxSizing,
            ..float_config()
        },
    );
    let Renderer::Parley(layout) = &probe.renderer else {
        panic!("Expected Parley");
    };
    let outer = layout
        .paragraphs
        .iter()
        .filter_map(|paragraph| paragraph.inline_text.as_ref())
        .flat_map(|inline| inline.boxes.iter())
        .find(|outer| !outer.inner_boxes().is_empty())
        .expect("the auto-width float should retain its nested text owner");
    assert!(
        outer.nested_raster_floats().is_empty(),
        "the child-owned image should not be attached to its ancestor float"
    );
    assert_eq!(outer.inner_boxes().len(), 1);
    assert_eq!(outer.inner_boxes()[0].nested_raster_floats().len(), 1);
    assert_eq!(layout.illustrations.len(), 1);
    assert!(layout.illustrations[0].x.is_some());
    assert!(layout.illustrations[0].render_line.is_some());

    let (page, selection) = span(&probe, "grandchild", "Nested detail");
    assert!(!probe.selection_rects(page, &selection).is_empty());
    assert!(probe.capture(page).is_ok());
}

#[test]
fn nested_text_float_keeps_paragraph_gap_before_its_child_float() {
    let html = r#"<html><head><style>
        p { margin:0; padding:0; text-indent:0 }
        .outer { float:left; width:70%; margin:0; padding:0 }
        .child { float:right; margin:0; padding:0 }
        .paragraph { display:block; margin:0; padding:0 }
        .grandchild { float:left; width:160px; margin:0; padding:0 }
        </style></head><body><div class="outer"><p id="host">Host text before
        <span class="child" id="child">
        <span class="paragraph" id="first">The nested owner starts with a separate paragraph and enough text to take visible height.</span>
        <span class="paragraph" id="second">The second paragraph leads into
        <span class="grandchild" id="grandchild">Nested detail begins after the paragraph boundary.</span>
        and continues after the child float.</span>
        </span> Host text follows the auto-width child float.</p></div></body></html>"#;
    let mut probe = render(
        html,
        Settings {
            inline_block_mode: InlineBlockMode::BoxSizing,
            ..float_config()
        },
    );
    let Renderer::Parley(layout) = &probe.renderer else {
        panic!("Expected Parley");
    };
    let outer = layout
        .paragraphs
        .iter()
        .filter_map(|paragraph| paragraph.inline_text.as_ref())
        .flat_map(|inline| inline.boxes.iter())
        .find(|outer| !outer.inner_boxes().is_empty())
        .expect("the outer text float should keep its nested child flow");
    assert_eq!(outer.inner_boxes().len(), 1);
    assert!(
        outer.inner_boxes()[0].y > 0.0,
        "the nested float anchor should follow the first paragraph gap"
    );

    let (page, selection) = span(&probe, "grandchild", "Nested detail");
    assert!(!probe.selection_rects(page, &selection).is_empty());
    assert!(probe.capture(page).is_ok());
}

#[test]
fn nested_text_float_keeps_its_own_generated_edge_text() {
    let base = r#"<html><head><style>
        p { margin:0; padding:0; text-indent:0 }
        .outer { float:left; width:70%; margin:0; padding:0 }
        .child { float:right; width:180px; margin:0; padding:0 }
        .marked { background:#bbb; padding:1px 3px; border-bottom:1px solid #000 }
        </style></head><body><div class="outer"><p>Host text before
        <span class="child" id="child">Child before <em class="marked">decorated words</em>
        <img id="child-image" src="diagram-a.png" style="float:left;width:72px;clear:right;margin:0;padding:0"/>
        child text continues after the image.</span> Host text follows the child float.</p></div></body></html>"#;
    let with_pseudo = base.replace(
        ".child { float:right; width:180px; margin:0; padding:0 }",
        ".child { float:right; width:180px; margin:0; padding:0 }\
         .child::before { content: \"FLOAT \" }\
         .child::after { content: \" END\" }",
    );
    let settings = Settings {
        inline_block_mode: InlineBlockMode::BoxSizing,
        ..float_config()
    };
    let base_probe = render(base, settings);
    let pseudo_probe = render(&with_pseudo, settings);

    let lengths = |probe: &Probe| {
        let Renderer::Parley(layout) = &probe.renderer else {
            panic!("Expected Parley");
        };
        fn raster_owner(
            boxes: &[crate::parley_layout::inline_blocks::TextBox],
        ) -> Option<&crate::parley_layout::inline_blocks::TextBox> {
            boxes.iter().find_map(|child| {
                if !child.nested_raster_floats().is_empty() {
                    Some(child)
                } else {
                    raster_owner(child.inner_boxes())
                }
            })
        }
        let (paragraph, child) = layout
            .paragraphs
            .iter()
            .find_map(|paragraph| {
                let child = raster_owner(&paragraph.inline_text.as_ref()?.boxes)?;
                Some((paragraph, child))
            })
            .expect("the host paragraph should retain its nested float");
        assert!(
            !child.inner_decoration_fragments().is_empty(),
            "generated edge text and decorated inline text should share the child layout"
        );
        (child.layout.text_len(), paragraph.layout.text_len())
    };
    let (base_child_len, base_host_len) = lengths(&base_probe);
    let (pseudo_child_len, pseudo_host_len) = lengths(&pseudo_probe);

    // Generated edge text belongs to the nested float's local layout. It must
    // not leak into the host paragraph's shaped text or source projection.
    assert_eq!(
        pseudo_child_len,
        base_child_len + "FLOAT ".len() + " END".len()
    );
    assert_eq!(pseudo_host_len, base_host_len);

    let (page, selection) = span(&pseudo_probe, "child", "Child");
    assert!(!pseudo_probe.selection_rects(page, &selection).is_empty());
}

#[test]
fn nested_text_float_places_and_paints_its_first_letter() {
    let base = r#"<html><head><style>
        p { margin:0; padding:0; text-indent:0 }
        .outer { float:left; width:70%; margin:0; padding:0 }
        .child { float:right; width:220px; margin:0; padding:0 }
        </style></head><body><div class="outer"><p><span class="child" id="child">Children in this nested float have enough words to flow along several lines while the enlarged initial takes space at the opening. Another sentence continues inside.</span> Host paragraph text follows the child float and wraps outside it.</p></div></body></html>"#;
    let with_initial = base.replace(
        "</style>",
        "p::first-letter { float:left; font-size:2.5em; margin-right:2px } </style>",
    );
    let settings = Settings {
        inline_block_mode: InlineBlockMode::BoxSizing,
        ..float_config()
    };
    let mut plain_probe = render(base, settings);
    let mut initial_probe = render(&with_initial, settings);
    fn find_child(probe: &Probe) -> &crate::parley_layout::inline_blocks::TextBox {
        let Renderer::Parley(layout) = &probe.renderer else {
            panic!("Expected Parley");
        };
        layout
            .paragraphs
            .iter()
            .filter_map(|paragraph| paragraph.inline_text.as_ref())
            .flat_map(|inline| inline.boxes.iter())
            .find(|child| !child.inner_initial_letters().is_empty())
            .expect("the placed initial should stay with the nested float child")
    }
    let child = find_child(&initial_probe);
    let initials = child.inner_initial_letters();
    assert_eq!(initials.len(), 1);
    assert!(initials[0].layout.width() > 0.0);
    assert!(initials[0].layout.height() > 0.0);

    let (page, selection) = span(&initial_probe, "child", "Children");
    assert!(!initial_probe.selection_rects(page, &selection).is_empty());
    let Renderer::Parley(layout) = &initial_probe.renderer else {
        panic!("Expected Parley");
    };
    let paragraph = layout
        .paragraphs
        .iter()
        .find(|paragraph| {
            paragraph.inline_text.as_ref().is_some_and(|inline| {
                inline
                    .boxes
                    .iter()
                    .any(|child| !child.inner_initial_letters().is_empty())
            })
        })
        .expect("the host paragraph should retain the initial-bearing float");
    let initial = &initials[0];
    let page_start = initial_probe.page_range(page).start;
    let hit_x = settings.left_margin() as f32
        + paragraph.x
        + child.x
        + initial.x
        + initial.layout.width() / 2.0;
    let hit_y = settings.top_margin() as f32 + paragraph.y - page_start
        + child.y
        + initial.y
        + initial.layout.height() / 2.0;
    let picked = initial_probe
        .word_at(page, hit_x, hit_y)
        .expect("tapping the detached initial should resolve its source word");
    let first_letter = initial_probe.fragment("child").unwrap();
    assert_eq!(picked.start, first_letter);
    let caret = initial_probe
        .text_position_at(page, hit_x, hit_y)
        .expect("tapping the detached initial should resolve a source caret");
    assert_eq!(caret.block, first_letter.block);
    assert!((first_letter.offset..=first_letter.offset + 1).contains(&caret.offset));
    let (letter_page, letter_selection) = span(&initial_probe, "child", "C");
    let letter_rects = initial_probe.selection_rects(letter_page, &letter_selection);
    let cap_left = (paragraph.x + child.x + initial.x + settings.left_margin() as f32) as i32;
    let cap_right = cap_left + initial.layout.width().ceil() as i32;
    assert!(
        letter_rects
            .iter()
            .any(|rect| rect.x < cap_right && rect.x + rect.width > cap_left),
        "the initial source character should highlight over its detached glyph: {letter_rects:?}"
    );
    let (plain_page, _) = span(&plain_probe, "child", "Children");
    assert_ne!(
        plain_probe.capture(plain_page).unwrap(),
        initial_probe.capture(page).unwrap(),
        "the nested initial should change the rendered page",
    );

    let with_numeric_initial = base.replace(
        "</style>",
        "p::first-letter { initial-letter: 2; } </style>",
    );
    let mut numeric_probe = render(&with_numeric_initial, settings);
    let numeric_child = find_child(&numeric_probe);
    let numeric_initial = &numeric_child.inner_initial_letters()[0];
    assert!(numeric_initial.layout.height() > 0.0);
    let Renderer::Parley(numeric_layout) = &numeric_probe.renderer else {
        panic!("Expected Parley");
    };
    let numeric_paragraph = numeric_layout
        .paragraphs
        .iter()
        .find(|paragraph| {
            paragraph.inline_text.as_ref().is_some_and(|inline| {
                inline
                    .boxes
                    .iter()
                    .any(|child| !child.inner_initial_letters().is_empty())
            })
        })
        .expect("the numeric initial should remain in the nested float");
    let (numeric_page, numeric_selection) = span(&numeric_probe, "child", "Children");
    assert!(
        !numeric_probe
            .selection_rects(numeric_page, &numeric_selection)
            .is_empty()
    );
    let numeric_page_start = numeric_probe.page_range(numeric_page).start;
    let numeric_hit_x = settings.left_margin() as f32
        + numeric_paragraph.x
        + numeric_child.x
        + numeric_initial.x
        + numeric_initial.layout.width() / 2.0;
    let numeric_hit_y = settings.top_margin() as f32 + numeric_paragraph.y - numeric_page_start
        + numeric_child.y
        + numeric_initial.y
        + numeric_initial.layout.height() / 2.0;
    let numeric_pick = numeric_probe
        .word_at(numeric_page, numeric_hit_x, numeric_hit_y)
        .expect("tapping a numeric initial should resolve its source word");
    assert_eq!(numeric_pick.start, numeric_probe.fragment("child").unwrap());
}

#[test]
fn nested_initial_keeps_styled_generated_text_after_the_cap() {
    let base = r#"<html><head><style>
        p { margin:0; padding:0; text-indent:0 }
        .outer { float:left; width:70%; margin:0; padding:0 }
        .child { float:right; width:220px; margin:0; padding:0 }
        p::first-letter { float:left; font-size:2.5em; margin-right:2px }
        </style></head><body><div class="outer"><p id="host"><span class="child" id="child">Children in this nested float have enough words to flow along several lines while the enlarged initial occupies the opening. Another sentence continues inside.</span> Host paragraph text follows the child float.</p></div></body></html>"#;
    let with_suffix = base.replace(
        "</style>",
        ".child::after { content:' END'; font-weight:bold } </style>",
    );
    let settings = Settings {
        inline_block_mode: InlineBlockMode::BoxSizing,
        ..float_config()
    };
    let mut base_probe = render(base, settings);
    let mut suffix_probe = render(&with_suffix, settings);

    let nested_lengths = |probe: &Probe| {
        let Renderer::Parley(layout) = &probe.renderer else {
            panic!("Expected Parley");
        };
        let (paragraph, child) = layout
            .paragraphs
            .iter()
            .find_map(|paragraph| {
                paragraph
                    .inline_text
                    .as_ref()?
                    .boxes
                    .iter()
                    .find(|child| !child.inner_initial_letters().is_empty())
                    .map(|child| (paragraph, child))
            })
            .expect("the detached initial should remain inside the nested float");
        (paragraph.layout.text_len(), child.layout.text_len())
    };
    let (base_host_len, base_child_len) = nested_lengths(&base_probe);
    let (suffix_host_len, suffix_child_len) = nested_lengths(&suffix_probe);
    assert_eq!(suffix_host_len, base_host_len);
    assert_eq!(suffix_child_len, base_child_len + " END".len());

    let (page, selection) = span(&suffix_probe, "child", "Children");
    assert!(!suffix_probe.selection_rects(page, &selection).is_empty());
    let (base_page, _) = span(&base_probe, "child", "Children");
    assert_ne!(
        base_probe.capture(base_page).unwrap(),
        suffix_probe.capture(page).unwrap(),
        "the generated child suffix should paint beside the detached initial",
    );
}

#[test]
fn initial_letters_preserve_ruby_after_the_detached_cap() {
    let style = "p::first-letter { float:left; font-size:2.5em; margin-right:2px }";
    let ruby_selection = |probe: &Probe, id: &str| {
        let origin = probe.fragment(id).unwrap();
        let start = Anchor {
            raw_caret: None,
            offset: origin.offset + "Children ".len(),
            ..origin
        };
        let end = Anchor {
            raw_caret: None,
            offset: start.offset + "world".len(),
            ..start.clone()
        };
        let selection = probe.select_range(&start, &end).unwrap();
        assert_eq!(selection.text, "world");
        selection
    };
    let ordinary = format!(
        r#"<html><head><style>
            p {{ margin:0; padding:0; text-indent:0 }}
            {style}
            </style></head><body>
            <p id="dropcap">Children <ruby>world<rt>world</rt></ruby> continue in this paragraph after the initial.</p>
            </body></html>"#
    );
    let ordinary_probe = render(&ordinary, config());
    let ordinary_selection = ruby_selection(&ordinary_probe, "dropcap");
    let ordinary_page = ordinary_probe.page_for(&ordinary_selection.start).unwrap();
    assert!(
        !ordinary_probe
            .selection_rects(ordinary_page, &ordinary_selection)
            .is_empty()
    );
    let Renderer::Parley(ordinary_layout) = &ordinary_probe.renderer else {
        panic!("Expected Parley");
    };
    assert!(
        ordinary_layout
            .paragraphs
            .iter()
            .any(|paragraph| paragraph.ruby.len() == 1)
    );

    let nested = format!(
        r#"<html><head><style>
            p {{ margin:0; padding:0; text-indent:0 }}
            .outer {{ float:left; width:70%; margin:0; padding:0 }}
            .child {{ float:right; width:220px; margin:0; padding:0 }}
            {style}
            </style></head><body><div class="outer"><p id="host">
            <span class="child" id="child">Children <ruby>world<rt>world</rt></ruby> continue in this nested float across enough lines to exercise the text contour. Host text follows it.</span>
            </p></div></body></html>"#
    );
    let nested_probe = render(
        &nested,
        Settings {
            inline_block_mode: InlineBlockMode::BoxSizing,
            ..float_config()
        },
    );
    let nested_selection = ruby_selection(&nested_probe, "child");
    let nested_page = nested_probe.page_for(&nested_selection.start).unwrap();
    assert!(
        !nested_probe
            .selection_rects(nested_page, &nested_selection)
            .is_empty()
    );
    let Renderer::Parley(nested_layout) = &nested_probe.renderer else {
        panic!("Expected Parley");
    };
    assert!(nested_layout.paragraphs.iter().any(|paragraph| {
        paragraph.inline_text.as_ref().is_some_and(|inline| {
            inline
                .boxes
                .iter()
                .any(|child| !child.inner_initial_letters().is_empty() && child.ruby.len() == 1)
        })
    }));
}

#[test]
fn nested_initial_keeps_an_in_flow_image_after_the_cap() {
    let encoded =
        base64::engine::general_purpose::STANDARD.encode(include_bytes!("../../icon.png"));
    let href = format!("data:image/png;base64,{encoded}");
    let html = format!(
        r#"<html><head><style>
            p {{ margin:0; padding:0; text-indent:0 }}
            .outer {{ float:left; width:70%; margin:0; padding:0 }}
            .child {{ float:right; width:220px; margin:0; padding:0 }}
            p::first-letter {{ float:left; font-size:2.5em; margin-right:2px }}
            img {{ width:24px; height:24px }}
            </style></head><body><div class="outer"><p id="host">
            <span class="child" id="child">Children <img id="detail" src="{href}"/>
            continue in this nested float across enough lines to exercise the text contour.
            Host text follows the child float.</span>
            </p></div></body></html>"#
    );
    let mut probe = render(
        &html,
        Settings {
            inline_block_mode: InlineBlockMode::BoxSizing,
            ..float_config()
        },
    );
    let (page, selection) = span(&probe, "child", "Children");
    assert!(!probe.selection_rects(page, &selection).is_empty());
    let Renderer::Parley(layout) = &probe.renderer else {
        panic!("Expected Parley");
    };
    let child = layout
        .paragraphs
        .iter()
        .filter_map(|paragraph| paragraph.inline_text.as_ref())
        .flat_map(|inline| inline.boxes.iter())
        .find(|child| !child.inner_initial_letters().is_empty())
        .expect("the nested floated initial should remain source mapped");
    assert!(!child.inner_initial_letters().is_empty());
    assert_eq!(layout.illustrations.len(), 1);
    assert!(layout.illustrations[0].x.is_some());
    assert!(layout.illustrations[0].render_line.is_some());
}

#[test]
fn nested_initial_composes_with_a_raster_float_after_the_cap() {
    let html = r#"<html><head><style>
        p { margin:0; padding:0; text-indent:0 }
        .outer { float:left; width:70%; margin:0; padding:0 }
        .child { float:right; width:220px; margin:0; padding:0 }
        p::first-letter { float:left; font-size:2.5em; margin-right:2px }
        </style></head><body><div class="outer"><p id="host">
        <span class="child" id="child">Children
        <img id="detail" src="diagram-a.png" style="float:right;width:48px;clear:left;margin:0;padding:0"/>
        continue in this nested float around its image while the detached initial occupies the opening lines.
        Host text follows the child float.</span>
        </p></div></body></html>"#;
    let mut probe = render(
        html,
        Settings {
            inline_block_mode: InlineBlockMode::BoxSizing,
            ..float_config()
        },
    );
    let (page, selection) = span(&probe, "child", "Children");
    assert!(!probe.selection_rects(page, &selection).is_empty());
    let Renderer::Parley(layout) = &probe.renderer else {
        panic!("Expected Parley");
    };
    let child = layout
        .paragraphs
        .iter()
        .filter_map(|paragraph| paragraph.inline_text.as_ref())
        .flat_map(|inline| inline.boxes.iter())
        .find(|child| {
            !child.inner_initial_letters().is_empty() && !child.nested_raster_floats().is_empty()
        })
        .expect("the detached initial and child raster float should share the local flow");
    assert_eq!(child.nested_raster_floats().len(), 1);
    let image = &layout.illustrations[child.nested_raster_floats()[0].illustration];
    assert!(
        image.x.is_some(),
        "the raster float needs a resolved horizontal position"
    );
    assert!(
        image.render_line.is_some(),
        "the image must retain its source line"
    );
    assert!(probe.capture(page).is_ok());
}

#[test]
fn initial_keeps_an_in_flow_image_after_the_cap() {
    let encoded =
        base64::engine::general_purpose::STANDARD.encode(include_bytes!("../../icon.png"));
    let href = format!("data:image/png;base64,{encoded}");
    let html = format!(
        r#"<html><head><style>
            p {{ margin:0; padding:0; text-indent:0 }}
            p::first-letter {{ float:left; font-size:2.5em; margin-right:2px }}
            img {{ width:24px; height:24px }}
            </style></head><body>
            <p id="dropcap">Children <img id="detail" src="{href}"/>
            continue after the detached initial and image.</p>
            </body></html>"#
    );
    let probe = render(&html, float_config());
    let (page, selection) = span(&probe, "dropcap", "Children");
    assert!(!probe.selection_rects(page, &selection).is_empty());
    let Renderer::Parley(layout) = &probe.renderer else {
        panic!("Expected Parley");
    };
    assert!(layout.paragraphs.iter().any(|paragraph| {
        paragraph
            .inline_text
            .as_ref()
            .is_some_and(|inline| !inline.detached_initial_boxes().is_empty())
    }));
    assert_eq!(layout.illustrations.len(), 1);
    assert!(layout.illustrations[0].x.is_some());
    assert!(layout.illustrations[0].render_line.is_some());
}
