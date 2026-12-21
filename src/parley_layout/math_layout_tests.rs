//! Formula and floated-picture placement, as seen beside the pinned KOReader
//! runtime (2026-12-19).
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

fn chapter(probe: &Probe) -> &ParleyChapter {
    match &probe.renderer {
        crate::Renderer::Parley(chapter) => chapter,
        _ => panic!("expected the Parley renderer"),
    }
}

/// The first formula's painted box: left, top, width, height.
fn formula(probe: &Probe) -> (f32, f32, f32, f32) {
    let image = chapter(probe)
        .illustrations
        .iter()
        .find(|image| image.mathml)
        .expect("a formula illustration");
    (
        image.x.expect("a placed formula") as f32,
        image.y,
        image.display.0 as f32,
        image.display.1 as f32,
    )
}

const M: &str = r#"xmlns="http://www.w3.org/1998/Math/MathML""#;

#[test]
fn an_inline_fraction_hangs_below_the_text_baseline() {
    let probe = render(&format!(
        r#"<html><body><p>Value <math {M}><mfrac><mi>D</mi><mrow><mi>R</mi><mo>-</mo><mi>g</mi></mrow></mfrac></math> here.</p></body></html>"#
    ));
    let paragraph = &chapter(&probe).paragraphs[0];
    let baseline = paragraph.y + paragraph.layout.first_baseline().unwrap();
    let (_, top, _, height) = formula(&probe);
    // CREngine sets the formula's own baseline on the text baseline, so the
    // denominator reaches below it; the bottom no longer rests on it.
    let share = (baseline - top) / height;
    assert!(
        (0.35..0.8).contains(&share),
        "baseline={baseline}, top={top}, height={height}"
    );
}

#[test]
fn a_block_formula_is_centred_on_its_line() {
    for html in [
        format!(r#"<html><body><p>Before.</p><math {M} display="block"><mi>x</mi><mo>=</mo><mn>1</mn></math><p>After.</p></body></html>"#),
        format!(r#"<html><body><p>Before <math {M} display="block"><mi>x</mi><mo>=</mo><mn>1</mn></math> after.</p></body></html>"#),
    ] {
        let probe = render(&html);
        let (left, _, width, _) = formula(&probe);
        // Illustration x is measured from the text column (900 - 2 × 35).
        let centre = left + width / 2.0;
        assert!((centre - 415.0).abs() <= 6.0, "left={left}, width={width}");
    }
}

#[test]
fn a_picture_floated_in_a_paragraph_lets_the_text_wrap_beside_it() {
    // Seen beside the pinned runtime (2026-12-19): KOReader floats the
    // picture right and wraps the paragraph's text to its left.
    let picture = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAoAAAAUCAAAAACRhfOKAAAADElEQVR4nGNgGL4AAADcAAHxxK7gAAAAAElFTkSuQmCC";
    let probe = render(&format!(
        r#"<html><head><style>img.right {{ float: right; width: 30%; margin: 0 0 0.5em 0.8em; }}</style></head><body><p><img class="right" src="{picture}" alt="tower"/>The lighthouse stands at the end of the breakwater. Its lamp is trimmed every evening at dusk, and the keeper records the time in the log before climbing down again to the cottage by the quay, where the kettle is already on.</p><p>Afterwards.</p><p style="clear: both">Cleared.</p></body></html>"#
    ));
    let image = chapter(&probe)
        .illustrations
        .first()
        .expect("the floated picture");
    let image_left = image.x.expect("a placed picture");
    let first = word_box(&probe, "The");
    let next = word_box(&probe, "breakwater");
    // The text starts at the paragraph's start, beside the picture, not after it.
    assert!(first.x < 120, "first={first:?}");
    assert!((first.y - 35).abs() < 20, "first={first:?}");
    assert!(image_left > 500, "image x={image_left}");
    assert!(next.x + next.width <= image_left + 35, "next={next:?}, image x={image_left}");
    // The picture is taller than the text beside it. As in KOReader, the
    // next paragraph wraps beside it too, and a cleared one starts below it.
    let picture_bottom = image.y + image.display.1 as f32;
    let after = word_box(&probe, "Afterwards");
    assert!((after.y as f32) < picture_bottom, "after={after:?}, picture bottom={picture_bottom}");
    assert!(after.x + after.width <= image_left, "after={after:?}, image x={image_left}");
    let cleared = word_box(&probe, "Cleared");
    assert!(cleared.y as f32 >= picture_bottom, "cleared={cleared:?}, picture bottom={picture_bottom}");
}

#[test]
fn common_book_float_patterns_float_as_in_koreader() {
    // Seen beside the pinned runtime (2026-12-19, perf/compare/floatmix.epub):
    // KOReader floats each of these; Reader stacked them as full-width blocks.
    let picture = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAoAAAAUCAAAAACRhfOKAAAADElEQVR4nGNgGL4AAADcAAHxxK7gAAAAAElFTkSuQmCC";
    let text = "The harbour wakes before the town. Gulls circle the fish market, the ferry sounds its horn, and the first carts rattle over the cobbles towards the quay.";
    let css = "<style>div.fig { float: right; width: 40%; margin: 0 0 0.6em 1em; text-align: center; } div.fig img { width: 100%; } p.cap { font-size: 0.8em; font-style: italic; text-indent: 0; } img.l { float: left; width: 25%; margin: 0 0.8em 0.4em 0; } img.r { float: right; width: 25%; margin: 0 0 0.4em 0.8em; } div.side { float: right; width: 40%; }</style>";
    let render_body = |body: String| {
        let html = format!("<html><head>{css}</head><body>{body}<p>{text}</p></body></html>");
        Probe::from_book_content(
            Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap(),
            Engine::Parley,
            &[crate::test_fixture("fonts/NotoSans-Regular.ttf")],
            crate::PublisherRenderMode::Reader.apply(Settings {
                width: 900,
                height: 1200,
                margin: 35,
                font_size: 34.,
                ..Default::default()
            }),
            0,
            Some(html),
        )
        .unwrap()
    };
    // A captioned figure: the picture sits directly in the floated div.
    let probe = render_body(format!(
        r#"<div class="fig"><img src="{picture}"/><p class="cap">The fish market.</p></div>"#
    ));
    let image = &chapter(&probe).illustrations[0];
    assert!(image.x.is_some_and(|x| x > 400), "figure x={:?}", image.x);
    assert!(image.display.0 < 400, "figure width {}", image.display.0);
    assert!(word_box(&probe, "harbour").y < 100, "text wraps beside the figure");
    // A sidebar of ordinary paragraphs, which carry the default first-line indent.
    let probe = render_body(r#"<div class="side"><p>Note one.</p><p>Note two.</p></div>"#.into());
    assert!(word_box(&probe, "harbour").y < 100, "text wraps beside the sidebar");
    assert!(word_box(&probe, "two").x > 450, "the sidebar floats right");
    // A left and a right picture side by side, with the text between them.
    let probe = render_body(format!(
        r#"<img class="l" src="{picture}"/><img class="r" src="{picture}"/>"#
    ));
    let images = &chapter(&probe).illustrations;
    assert_eq!(images[0].x, Some(0));
    assert!(images[1].x.is_some_and(|x| x > 600), "right picture x={:?}", images[1].x);
    assert_eq!(images[0].y, images[1].y);
    let harbour = word_box(&probe, "harbour");
    assert!(harbour.y < 100 && harbour.x > 200, "text between the pictures: {harbour:?}");
    // A picture floated inside a blockquote floats within the quote's indent,
    // and the quote's text wraps beside it.
    let probe = render_body(format!(
        r#"<blockquote style="margin: 1em 2em"><img class="l" src="{picture}"/><p class="cap">The ferry sounds its horn and the gulls rise over the quay.</p></blockquote>"#
    ));
    let image = &chapter(&probe).illustrations[0];
    let gulls = word_box(&probe, "gulls");
    assert!(image.x.is_some_and(|x| x >= 60), "inside the quote: {:?}", image.x);
    assert!(gulls.y < (image.y + image.display.1 as f32) as i32, "quote wraps beside: {gulls:?}");
    assert!(gulls.x > image.x.unwrap() + image.display.0 as i32, "quote wraps beside: {gulls:?}");
}

#[test]
fn an_indented_verse_line_keeps_its_margin_inside_an_indented_stanza() {
    // Seen beside the pinned runtime (2026-12-19, perf/compare/figtab.epub):
    // `p.indent { margin-left: 2em }` inside `div.stanza { margin: 1em 2em }`
    // indents the line a further 2em in KOReader; Reader dropped it.
    let html = r#"<html><body><div style="margin: 1em 2em"><p>The tide comes in.</p><p style="margin-left: 2em">And gulls go round.</p></div></body></html>"#;
    let probe = Probe::from_book_content(
        Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap(),
        Engine::Parley,
        &[crate::test_fixture("fonts/NotoSans-Regular.ttf")],
        crate::PublisherRenderMode::Reader.apply(Settings {
            width: 900,
            height: 1200,
            margin: 35,
            font_size: 34.,
            ..Default::default()
        }),
        0,
        Some(html.into()),
    )
    .unwrap();
    let stanza = word_box(&probe, "The").x;
    let indented = word_box(&probe, "And").x;
    assert!(
        (indented - stanza - 68).abs() <= 4,
        "the line is indented 2em past the stanza: {stanza} -> {indented}"
    );
}

#[test]
fn a_page_sized_svg_cover_fills_the_page() {
    // Seen beside the pinned runtime (2026-12-19, perf/compare/frontmatter.epub):
    // KOReader fits an SVG cover with a 100% viewport to the page; Reader drew
    // the image at its natural size.
    let picture = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAoAAAAUCAAAAACRhfOKAAAADElEQVR4nGNgGL4AAADcAAHxxK7gAAAAAElFTkSuQmCC";
    let probe = render(&format!(
        r#"<html><body><div><svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="100%" height="100%" viewBox="0 0 600 900" preserveAspectRatio="xMidYMid meet"><image width="600" height="900" xlink:href="{picture}"/></svg></div></body></html>"#
    ));
    let (width, height) = chapter(&probe).illustrations[0].display;
    let settings = Settings {
        width: 900,
        height: 1200,
        margin: 35,
        font_size: 34.,
        ..Default::default()
    };
    assert!(
        width + 2 >= settings.text_width() || height + 2 >= settings.text_height(),
        "the cover fills the page: {width}x{height}"
    );
    assert_eq!(height, width * 2, "its aspect is kept");
}


#[test]
fn paragraphs_with_margins_wrap_beside_floats_in_bordered_callouts() {
    // Seen beside the pinned runtime (2026-12-19, perf/compare/callout.epub):
    // with `p { margin: 0 0 0.5em }`, a tip's text and an aside's text wrap
    // beside their floated pictures in KOReader; Reader started them below.
    let picture = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAoAAAAUCAAAAACRhfOKAAAADElEQVR4nGNgGL4AAADcAAHxxK7gAAAAAElFTkSuQmCC";
    let t = "The harbour wakes before the town. Gulls circle the fish market, the ferry sounds its horn.";
    let css = "p { text-indent: 0; margin: 0 0 0.5em; } div.tip { border: 2px solid #000; padding: 0.6em; margin: 1em 0; } div.tip img { float: left; width: 2.5em; margin: 0 0.6em 0.2em 0; } aside { border-left: 4px solid #000; padding-left: 0.8em; margin: 1em 0 1em 1em; } aside img { float: right; width: 30%; margin: 0 0 0.3em 0.6em; }";
    for body in [
        format!(r#"<div class="tip"><img src="{picture}"/><p>{t}</p></div>"#),
        format!(r#"<aside><img src="{picture}"/><p>{t}</p></aside>"#),
    ] {
        let html = format!("<html><head><style>{css}</style></head><body>{body}</body></html>");
        let probe = Probe::from_book_content(
            Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap(),
            Engine::Parley,
            &[crate::test_fixture("fonts/NotoSans-Regular.ttf")],
            crate::PublisherRenderMode::Reader.apply(Settings {
                width: 900,
                height: 1200,
                margin: 35,
                font_size: 34.,
                ..Default::default()
            }),
            0,
            Some(html),
        )
        .unwrap();
        let image = &chapter(&probe).illustrations[0];
        let harbour = word_box(&probe, "harbour");
        assert!(
            (harbour.y as f32) < image.y + image.display.1 as f32,
            "the text starts beside the picture: {harbour:?}, picture {:?}",
            (image.x, image.y, image.display)
        );
    }
}

#[test]
fn an_image_drop_cap_sized_by_height_floats_beside_its_paragraph() {
    // Seen beside the pinned runtime (2026-12-20, perf/compare/fiction.epub):
    // `img { float: left; height: 3.2em }` at a paragraph's start floats in
    // KOReader with the first lines beside it; Reader left it inline.
    let picture = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAoAAAAUCAAAAACRhfOKAAAADElEQVR4nGNgGL4AAADcAAHxxK7gAAAAAElFTkSuQmCC";
    let html = format!(
        r#"<html><head><style>img.d {{ float: left; height: 3.2em; margin: 0.1em 0.3em 0 0; }}</style></head><body><p><img class="d" src="{picture}"/>he harbour wakes before the town. The harbour wakes before the town. Gulls circle the fish market, the ferry sounds its horn.</p></body></html>"#
    );
    let probe = render(&html);
    let image = &chapter(&probe).illustrations[0];
    let (width, _) = image.display;
    assert_eq!(image.x, Some(0), "the drop cap floats left");
    let first = word_box(&probe, "harbour");
    let second = word_box(&probe, "Gulls");
    assert!(first.y < 60 && first.x > width as i32, "first line beside it: {first:?}");
    assert!(second.x > width as i32, "second line beside it: {second:?}");
}

#[test]
fn floats_without_a_width_shrink_to_their_text() {
    // Seen beside the pinned runtime (2026-12-20, perf/compare/fiction.epub):
    // chat bubbles with only `max-width` shrink to their text in KOReader,
    // left and right; Reader showed them as full-width blocks.
    let html = r#"<html><head><style>div.msg { max-width: 65%; padding: 0.3em 0.6em; border: 1px solid #000; clear: both; } div.me { float: right; } div.them { float: left; } p { margin: 0; text-indent: 0; }</style></head><body><div class="msg them"><p>Is the ferry running?</p></div><div class="msg me"><p>Yes, at seven.</p></div><p style="clear: both">After.</p></body></html>"#;
    let probe = Probe::from_book_content(
        Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap(),
        Engine::Parley,
        &[crate::test_fixture("fonts/NotoSans-Regular.ttf")],
        crate::PublisherRenderMode::Reader.apply(Settings {
            width: 900,
            height: 1200,
            margin: 35,
            font_size: 34.,
            ..Default::default()
        }),
        0,
        Some(html.into()),
    )
    .unwrap();
    let them = word_box(&probe, "ferry");
    let me = word_box(&probe, "seven");
    let after = word_box(&probe, "After");
    assert!(them.x < 400, "the left bubble sits left: {them:?}");
    assert!(me.x > 450, "the right bubble shrinks and sits right: {me:?}");
    assert!(after.y > me.y, "a cleared paragraph follows the bubbles: {after:?}");
}

#[test]
fn floats_without_a_width_shrink_to_their_pictures() {
    // perf/compare/shrinkfig.epub beside the pinned runtime (2026-12-20): a
    // floated figure with no width (a picture alone, a framed picture, a
    // picture over its caption) shrinks to the picture in KOReader, and the
    // text wraps beside it; Reader stacked them full width.
    let at = |figure: &str| {
        let html = format!(
            r##"<html><head><style>div.f {{ margin: 0 0 0.4em 0.6em; }} div.l {{ float: left; border: 2px solid black; padding: 4px; }} div.r {{ float: right; text-align: center; }} div.r p {{ font-size: 0.6em; }} p {{ margin: 0; text-indent: 0; }}</style></head><body>{figure}<p>Harbour wakes before the town. Gulls circle the fish market, the ferry sounds its horn, and the first carts rattle over the cobbles towards the quay.</p></body></html>"##
        );
        Probe::from_book_content(
            Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap(),
            Engine::Parley,
            &[crate::test_fixture("fonts/NotoSans-Regular.ttf")],
            crate::PublisherRenderMode::Reader.apply(Settings {
                width: 900,
                height: 1200,
                margin: 35,
                font_size: 34.,
                ..Default::default()
            }),
            0,
            Some(html),
        )
        .unwrap()
    };
    // Picture positions are measured from the text area, word boxes from the
    // page edge (35 px margin).
    let probe = at(r##"<div class="f l"><img src="../images/shore.png"/></div>"##);
    let image = &chapter(&probe).illustrations[0];
    let text = word_box(&probe, "Harbour");
    assert_eq!(image.x, Some(26), "margin, border and padding before the picture");
    let box_right = 26 + 144 + 4 + 2 + 35;
    assert!(
        text.y < 60 && (box_right..box_right + 4).contains(&text.x),
        "the text starts right after the box: {text:?}"
    );

    let probe = at(
        r##"<div class="f r"><img src="../images/shore.png"/><p>Dawn.</p></div>"##,
    );
    let image = &chapter(&probe).illustrations[0];
    let text = word_box(&probe, "Harbour");
    let caption = word_box(&probe, "Dawn");
    assert_eq!(image.x, Some(830 - 144), "the figure is as wide as its picture, at the right");
    assert!(text.y < 60 && text.x == 35, "the text starts at the left margin: {text:?}");
    let left = 35 + 830 - 144;
    assert!(
        caption.x > left && caption.x + caption.width < left + 144,
        "the caption sits under the picture: {caption:?}"
    );
}

#[test]
fn a_line_break_that_ends_a_block_adds_no_empty_line() {
    // A private-corpus book (046, converted by pdftohtml) ends every note with
    // `<br />` before `</li>`. KOReader, like CSS, opens no line after a break
    // that ends a block; Reader added an empty line to each note, so its notes
    // chapter took 355 pages to KOReader's 248 (2026-12-20).
    let gap = |body: &str| {
        let html = format!(
            r##"<html><head><style>p {{ margin: 0; text-indent: 0; }}</style></head><body>{body}</body></html>"##
        );
        let probe = Probe::from_book_content(
            Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap(),
            Engine::Parley,
            &[crate::test_fixture("fonts/NotoSans-Regular.ttf")],
            crate::PublisherRenderMode::Reader.apply(Settings {
                width: 900,
                height: 1200,
                margin: 35,
                font_size: 34.,
                ..Default::default()
            }),
            0,
            Some(html),
        )
        .unwrap();
        word_box(&probe, "Bravo").y - word_box(&probe, "Alpha").y
    };
    let plain = gap("<p>Alpha</p><p>Bravo</p>");
    for body in [
        "<p>Alpha<br/></p><p>Bravo</p>",
        "<ol><li>Alpha <i>note</i>.<br/></li>\n<li>Bravo</li></ol>",
        "<div>Alpha<br/></div><div>Bravo</div>",
    ] {
        assert_eq!(gap(body), plain, "no empty line after the final break: {body}");
    }
    let line = gap("<p>Alpha<br/>Bravo</p>");
    assert_eq!(
        gap("<p>Alpha<br/><br/></p><p>Bravo</p>"),
        plain + line,
        "two final breaks still leave one empty line"
    );
    assert!(
        gap("<p>Alpha</p><p><br/></p><p>Bravo</p>") >= plain + line - 2,
        "a paragraph holding only a break is still one empty line"
    );
}

#[test]
fn a_framed_box_holding_a_floats_content_directly_floats_with_its_frame() {
    // perf/compare/shrinkfig.epub (2026-12-20): `<div style="float:right"><div
    // class="frame"><img/></div></div>` floats in KOReader, shrunk to the
    // framed picture; Reader stacked it full width, with or without a width,
    // because the frame holds the float's content directly.
    let at = |css: &str, inner: &str| {
        let html = format!(
            r##"<html><head><style>{css} div.frame {{ border: 1px solid black; padding: 6px; background: #ddd; }} p {{ margin: 0; text-indent: 0; }}</style></head><body><div class="fw"><div class="frame">{inner}</div></div><p>Harbour wakes before the town. Gulls circle the fish market.</p></body></html>"##
        );
        Probe::from_book_content(
            Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap(),
            Engine::Parley,
            &[crate::test_fixture("fonts/NotoSans-Regular.ttf")],
            crate::PublisherRenderMode::Reader.apply(Settings {
                width: 900,
                height: 1200,
                margin: 35,
                font_size: 34.,
                ..Default::default()
            }),
            0,
            Some(html),
        )
        .unwrap()
    };
    // Content box 830 px wide; the frame's border and padding are 7 px a side.
    let probe = at("div.fw { float: right; width: 300px; }", "Inner words");
    let inner = word_box(&probe, "Inner");
    let text = word_box(&probe, "Harbour");
    assert_eq!(inner.x, 35 + 830 - 300 + 7, "the framed text sits inside the frame");
    assert!(text.y < inner.y && text.x == 35, "the page text wraps beside it: {text:?}");

    let probe = at("div.fw { float: right; }", r##"<img src="../images/shore.png"/>"##);
    let image = &chapter(&probe).illustrations[0];
    let text = word_box(&probe, "Harbour");
    assert_eq!(
        image.x,
        Some(830 - 144 - 7),
        "with no width the float shrinks to the framed picture"
    );
    assert!(text.y < 60 && text.x == 35, "the page text wraps beside it: {text:?}");
    assert!(
        chapter(&probe)
            .padded_backgrounds
            .iter()
            .all(|fill| fill.left >= 830 - 144 - 14 && fill.right <= 830),
        "the frame paints with the float, not as a page-wide band"
    );
}

#[test]
fn a_text_box_shown_as_a_table_or_fitted_is_centred_by_auto_margins() {
    // perf/compare/tablecentre.epub (2026-12-20): `display: table; margin:
    // auto` around a short note shrinks to the note and is centred in
    // KOReader, as is `width: fit-content`; Reader drew both full width.
    let at = |css: &str, tag: &str| {
        let html = format!(
            r##"<html><head><style>p {{ margin: 0; text-indent: 0; }} .t {{ {css}; margin: 0.8em auto; border: 2px solid black; padding: 0.3em 0.8em; }}</style></head><body><p>Alpha.</p><{tag} class="t">Centred note.</{tag}><p>Bravo.</p></body></html>"##
        );
        let probe = Probe::from_book_content(
            Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap(),
            Engine::Parley,
            &[crate::test_fixture("fonts/NotoSans-Regular.ttf")],
            crate::PublisherRenderMode::Reader.apply(Settings {
                width: 900,
                height: 1200,
                margin: 35,
                font_size: 34.,
                ..Default::default()
            }),
            0,
            Some(html),
        )
        .unwrap();
        let note = word_box(&probe, "Centred");
        let end = word_box(&probe, "note");
        // The fitted box draws its own frame; no full-width table frame.
        assert!(chapter(&probe).table_frames.is_empty(), "{css}: one frame only");
        (note.x, end.x + end.width)
    };
    // The table box fits its note exactly, so the note is centred on the
    // page; a fit-content box keeps CREngine's extra edge demand on the right.
    let (left, right) = at("display: table", "div");
    let (left_gap, right_gap) = (left - 35, 900 - 35 - right);
    assert!(left_gap > 200, "the note is not full width: {left}");
    assert!(
        (left_gap - right_gap).abs() <= 16,
        "centred: {left_gap} vs {right_gap}"
    );
    let (left, _) = at("width: fit-content", "p");
    assert!(left - 35 > 200, "the fitted note is not full width: {left}");
}

#[test]
fn a_hanging_indent_reaches_into_the_entrys_own_margin() {
    // A private-corpus index (037) writes entries as `.idx1 { margin-left:
    // 3em; text-indent: -3em }`. KOReader starts the first line at the margin
    // and wraps the rest at 3em; Reader's outdent could only use padding, so
    // the first line stayed at 3em and the rest moved to 6em (2026-12-20).
    let words: Vec<String> = (0..30).map(|n| format!("w{n}x")).collect();
    let html = format!(
        r##"<html><head><style>p.i {{ margin: 0 0 0 3em; text-indent: -3em; }}</style></head><body><p class="i">{}</p></body></html>"##,
        words.join(" ")
    );
    let probe = Probe::from_book_content(
        Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap(),
        Engine::Parley,
        &[crate::test_fixture("fonts/NotoSans-Regular.ttf")],
        crate::PublisherRenderMode::Reader.apply(Settings {
            width: 900,
            height: 1200,
            margin: 35,
            font_size: 34.,
            ..Default::default()
        }),
        0,
        Some(html),
    )
    .unwrap();
    let boxes: Vec<_> = words.iter().map(|word| word_box(&probe, word)).collect();
    let first = boxes[0];
    let second_line = boxes
        .iter()
        .filter(|word| word.y > first.y)
        .map(|word| word.x)
        .min()
        .unwrap();
    assert_eq!(first.x, 35, "the first line starts at the entry's margin");
    assert_eq!(second_line, 35 + 102, "wrapped lines start at 3em");
}

#[test]
fn a_percentage_picture_width_follows_its_sized_figure() {
    // A private-corpus book (061) draws a small alert icon as `figure {
    // width: 8% } img { width: 100% }`; KOReader shows it at 8 % of the
    // column, Reader stretched it across the page (2026-12-20).
    let display = |body: &str| {
        let html = format!(r##"<html><head></head><body>{body}<p>After.</p></body></html>"##);
        let probe = Probe::from_book_content(
            Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap(),
            Engine::Parley,
            &[crate::test_fixture("fonts/NotoSans-Regular.ttf")],
            crate::PublisherRenderMode::Reader.apply(Settings {
                width: 900,
                height: 1200,
                margin: 35,
                font_size: 34.,
                ..Default::default()
            }),
            0,
            Some(html),
        )
        .unwrap();
        chapter(&probe).illustrations[0].display
    };
    // The column is 830 px; the picture is 144 x 96.
    assert_eq!(
        display(r#"<figure style="width: 8%"><span><img style="width: 100%" src="../images/shore.png"/></span></figure>"#),
        (66, 44)
    );
    assert_eq!(
        display(r#"<div style="width: 100px"><img style="width: 100%" src="../images/shore.png"/></div>"#),
        (100, 67)
    );
    assert_eq!(
        display(r#"<div style="width: 8%"><img src="../images/shore.png"/></div>"#),
        (144, 96),
        "a picture with no percentage width keeps its size"
    );
    // A sized wrapper above the picture's own block (062: `div.width-95 {
    // width: 94% }` around `div.pc`) narrows it too.
    assert_eq!(
        display(r#"<div style="width: 50%"><div class="pc"><img style="width: 100%" src="../images/shore.png"/></div></div>"#).0,
        415
    );
}

#[test]
fn a_page_tall_picture_in_a_padded_block_stays_on_its_page() {
    // A private-corpus title page (062) is one tall picture in a block with
    // 0.5em padding. Scaled to the bare page height, picture and padding
    // overran the page: the picture moved on and left a blank page, where
    // KOReader shows it on the first (2026-12-20).
    let html = r##"<html><head><style>.pc { margin: 0; padding: 0.5em 0; text-align: center; } .pc img { width: 100%; }</style></head><body><section><div class="pc"><img src="data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAoAAAAOCAAAAAAzyNJ3AAAAD0lEQVR4nGNogAOGwcUEAA/VRgGdTLAUAAAAAElFTkSuQmCC"/></div></section></body></html>"##;
    let probe = Probe::from_book_content(
        Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap(),
        Engine::Parley,
        &[crate::test_fixture("fonts/NotoSans-Regular.ttf")],
        crate::PublisherRenderMode::Reader.apply(Settings {
            width: 600,
            height: 500,
            margin: 35,
            font_size: 34.,
            ..Default::default()
        }),
        0,
        Some(html.into()),
    )
    .unwrap();
    let image = &chapter(&probe).illustrations[0];
    assert_eq!(probe.page_count(), 1, "the title page is one page");
    assert!(
        image.y + image.display.1 as f32 + 17.0 <= 430.0,
        "picture and padding fit the 430 px page: {:?}",
        (image.y, image.display)
    );
}

#[test]
fn a_percentage_picture_height_without_a_sized_container_is_ignored() {
    // A private-corpus cover (057) is `<img style="height:100%">` in a plain
    // div. CREngine applies a percentage height only against a definite
    // container height; KOReader shows the cover at its own size, Reader
    // stretched it to the page height (2026-12-20).
    let display = |img: &str| {
        let html = format!(
            r##"<html><head></head><body><div>{img}</div><p>After.</p></body></html>"##
        );
        let probe = Probe::from_book_content(
            Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap(),
            Engine::Parley,
            &[crate::test_fixture("fonts/NotoSans-Regular.ttf")],
            crate::PublisherRenderMode::Reader.apply(Settings {
                width: 900,
                height: 1200,
                margin: 35,
                font_size: 34.,
                ..Default::default()
            }),
            0,
            Some(html),
        )
        .unwrap();
        chapter(&probe).illustrations[0].display
    };
    assert_eq!(
        display(r#"<img style="height:100%" src="../images/shore.png"/>"#),
        display(r#"<img src="../images/shore.png"/>"#)
    );
}

#[test]
fn rules_late_in_a_long_book_stylesheet_still_apply() {
    // A private-corpus book (057) keeps 467 rules in one book-wide sheet;
    // its copyright page's `.crt { text-align: center }` is rule 400 or so.
    // Reader read only the first 256 rules of a sheet before keeping the ones
    // that can match the chapter, so later rules never applied (2026-12-20).
    let filler: String = (0..300)
        .map(|n| format!(".unused{n} {{ color: #333; }}\n"))
        .collect();
    let html = format!(
        r##"<html><head><style>{filler}p.late {{ text-align: right; text-indent: 0; }}</style></head><body><p class="late">Late rule</p></body></html>"##
    );
    let probe = Probe::from_book_content(
        Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap(),
        Engine::Parley,
        &[crate::test_fixture("fonts/NotoSans-Regular.ttf")],
        crate::PublisherRenderMode::Reader.apply(Settings {
            width: 900,
            height: 1200,
            margin: 35,
            font_size: 34.,
            ..Default::default()
        }),
        0,
        Some(html),
    )
    .unwrap();
    let word = word_box(&probe, "rule");
    assert!(word.x + word.width > 900 - 35 - 4, "right aligned: {word:?}");
}

#[test]
fn a_heading_holding_a_page_marker_keeps_its_case_transform() {
    // A private-corpus heading (069) is `h1 { text-transform: uppercase }`
    // holding an EPUB page marker, `<span epub:type="pagebreak" title="43"/>`.
    // Hidden elements project the block's runs, and Reader then refused the
    // transform, so the heading kept its mixed case (2026-12-21).
    let width = |body: &str| {
        let html = format!(
            r##"<html xmlns:epub="http://www.idpf.org/2007/ops"><head><style>h1 {{ text-transform: uppercase; }}</style></head><body>{body}</body></html>"##
        );
        let probe = Probe::from_book_content(
            Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap(),
            Engine::Parley,
            &[crate::test_fixture("fonts/NotoSans-Regular.ttf")],
            crate::PublisherRenderMode::Reader.apply(Settings {
                width: 900,
                height: 1200,
                margin: 35,
                font_size: 34.,
                ..Default::default()
            }),
            0,
            Some(html),
        )
        .unwrap();
        word_box(&probe, "Quine").width
    };
    let plain = width("<h1>The Quine thesis</h1>");
    assert_eq!(
        width(r#"<h1><span epub:type="pagebreak" id="Page_43" title="43"/>The Quine thesis</h1>"#),
        plain
    );
    assert_eq!(
        width(r#"<h1><span style="display:none">x</span><span>5</span><br/><span>The Quine thesis</span></h1>"#),
        plain
    );
    // A ligature scalar (U+FB01) has no one-letter capital; it stays as it is
    // and the rest of the heading is still uppercased, as in KOReader.
    let ligature = width(
        "<h1><span epub:type=\"pagebreak\" title=\"43\"/>The Quine thesis for Scienti\u{fb01}c Method</h1>",
    );
    assert!(
        ligature.abs_diff(plain) <= 2,
        "uppercase despite the ligature: {ligature} vs {plain}"
    );
}

#[test]
fn declared_column_widths_hold_in_a_table_with_a_picture() {
    // perf/compare/tables2.epub (2026-12-21): `<col>` widths of 30 % and 70 %
    // set the columns in KOReader; a picture in any cell made Reader skip
    // the table's width pass, so its columns came out even.
    let second = |cell: &str| {
        let html = format!(
            r##"<html><head><style>table {{ border-collapse: collapse; width: 100%; }} td {{ border: 1px solid black; }} col.a {{ width: 30%; }} col.b {{ width: 70%; }}</style></head><body><table><colgroup><col class="a"/><col class="b"/></colgroup><tr><td>Boat</td><td>{cell}</td></tr><tr><td>Nets</td><td>Mended each morning.</td></tr></table></body></html>"##
        );
        let probe = Probe::from_book_content(
            Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap(),
            Engine::Parley,
            &[crate::test_fixture("fonts/NotoSans-Regular.ttf")],
            crate::PublisherRenderMode::Reader.apply(Settings {
                width: 900,
                height: 1200,
                margin: 35,
                font_size: 34.,
                ..Default::default()
            }),
            0,
            Some(html),
        )
        .unwrap();
        word_box(&probe, "Mended").x
    };
    let text_only = second("Ferry");
    assert!(text_only < 35 + 830 / 2, "the first column takes 30 %: {text_only}");
    assert_eq!(
        second(r#"<img src="../images/shore.png" style="height:1em"/> Ferry"#),
        text_only,
        "a picture in a cell keeps the declared columns"
    );
}

#[test]
fn an_unsized_picture_in_a_table_cell_widens_its_column() {
    // A picture in a cell with no declared size counts at its natural width
    // in the table's width pass, as in CREngine; Reader skipped the width pass
    // for any illustrated table and split the columns evenly, so a long text
    // beside a small picture got only half the width (2026-12-21).
    let html = r##"<html><head><style>table { border-collapse: collapse; } td { border: 1px solid black; padding: 0; }</style></head><body><table><tr><td><img src="../images/shore.png"/></td><td>Harbour wakes before the town. Gulls circle the fish market, the ferry sounds its horn, and the first carts rattle over the cobbles towards the quay.</td></tr></table></body></html>"##;
    let probe = Probe::from_book_content(
        Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap(),
        Engine::Parley,
        &[crate::test_fixture("fonts/NotoSans-Regular.ttf")],
        crate::PublisherRenderMode::Reader.apply(Settings {
            width: 900,
            height: 1200,
            margin: 35,
            font_size: 34.,
            ..Default::default()
        }),
        0,
        Some(html.into()),
    )
    .unwrap();
    let image = &chapter(&probe).illustrations[0];
    let text = word_box(&probe, "Harbour");
    assert_eq!(image.display.0, 144, "the picture keeps its natural width");
    assert!(
        (35 + 144..35 + 260).contains(&text.x),
        "the text column starts just after the picture's column: {text:?}"
    );
}

#[test]
fn an_empty_styled_box_draws_its_border_like_a_rule() {
    // perf/compare/selectors.epub (2026-12-21): `<p class="e"></p>` with
    // `border-top` (books draw scene breaks this way) shows a rule in KOReader;
    // Reader dropped empty elements before styling, so nothing was drawn.
    // An unstyled empty box still adds nothing.
    let at = |body: &str| {
        let html = format!(
            r##"<html><head><style>p {{ margin: 0; }} .rule {{ border-top: 2px solid black; }}</style></head><body><p>Alpha.</p>{body}<p>Bravo.</p></body></html>"##
        );
        let probe = Probe::from_book_content(
            Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap(),
            Engine::Parley,
            &[crate::test_fixture("fonts/NotoSans-Regular.ttf")],
            crate::PublisherRenderMode::Reader.apply(Settings {
                width: 900,
                height: 1200,
                margin: 35,
                font_size: 34.,
                ..Default::default()
            }),
            0,
            Some(html),
        )
        .unwrap();
        let gap = word_box(&probe, "Bravo").y - word_box(&probe, "Alpha").y;
        (gap, chapter(&probe).padded_backgrounds.len())
    };
    let (plain, _) = at("");
    let (ruled, fills) = at(r#"<div class="rule"></div>"#);
    assert!(fills > 0, "the border is drawn");
    assert!(
        (plain + 2..plain + 20).contains(&ruled),
        "it takes its border and a block gap, not a line: {ruled} vs {plain}"
    );
    assert_eq!(at(r#"<div class="clear"></div>"#), (plain, 0), "an unstyled box adds nothing");
}

#[test]
fn a_lone_picture_follows_its_paragraphs_side_alignment() {
    // perf/compare/images2.epub (2026-12-21): KOReader places a picture alone
    // in a paragraph by the paragraph's text-align. Reader centres it when
    // the book sets no alignment, and now follows an explicit side.
    let x = |style: &str| {
        let html = format!(
            r##"<html><head></head><body><p style="{style}"><img src="../images/shore.png"/></p></body></html>"##
        );
        let probe = Probe::from_book_content(
            Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap(),
            Engine::Parley,
            &[crate::test_fixture("fonts/NotoSans-Regular.ttf")],
            crate::PublisherRenderMode::Reader.apply(Settings {
                width: 900,
                height: 1200,
                margin: 35,
                font_size: 34.,
                ..Default::default()
            }),
            0,
            Some(html),
        )
        .unwrap();
        let image = &chapter(&probe).illustrations[0];
        image.x
    };
    // The column is 830 px; the picture is 144 px wide.
    assert!(matches!(x(""), None | Some(343)), "centred by default");
    assert_eq!(x("text-align: left; text-indent: 0"), Some(0));
    // A first-line indent comes before the picture, as it does in KOReader.
    assert_eq!(x("text-align: left; text-indent: 40px"), Some(40));
    assert_eq!(x("text-align: right"), Some(830 - 144));
}

#[test]
fn an_svg_wrapper_sized_as_a_share_of_the_page_fits_its_box() {
    // perf/compare/images2.epub (2026-12-21): `<svg width="100%" height="30%"
    // viewBox=...><image .../></svg>` fits its image to 30 % of the page
    // height in KOReader; Reader drew it at its natural size.
    let html = r##"<html><head></head><body><div><svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="100%" height="30%" viewBox="0 0 144 96" preserveAspectRatio="xMidYMid meet"><image width="144" height="96" xlink:href="../images/shore.png"/></svg></div></body></html>"##;
    let probe = Probe::from_book_content(
        Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap(),
        Engine::Parley,
        &[crate::test_fixture("fonts/NotoSans-Regular.ttf")],
        crate::PublisherRenderMode::Reader.apply(Settings {
            width: 900,
            height: 1200,
            margin: 35,
            font_size: 34.,
            ..Default::default()
        }),
        0,
        Some(html.into()),
    )
    .unwrap();
    let (width, height) = chapter(&probe).illustrations[0].display;
    let text_height = probe.settings.text_height() as f32;
    assert!(
        (height as f32 - text_height * 0.3).abs() <= 2.0,
        "30 % of the page height: {height} of {text_height}"
    );
    assert!(
        (width as f32 / height as f32 - 1.5).abs() < 0.05,
        "the aspect is kept: {width}x{height}"
    );
}

#[test]
fn a_marker_less_list_item_keeps_its_margin_and_hanging_indent() {
    // A private-corpus index (035) is a list of `li { display: list-item;
    // list-style-type: none; margin-left: 1.9em; text-indent: -1em }` sub
    // entries; KOReader indents them 0.9em, Reader dropped the margin of a
    // list item, so every entry started at the margin (2026-12-21).
    let html = r##"<html><head><style>.ind { display: block; list-style-type: none; margin: 0; padding: 0 } .ix { display: list-item; list-style-type: none; text-indent: -1.9em; margin: 0 0 0 1.9em } .ixs { display: list-item; list-style-type: none; text-indent: -1em; margin: 0 0 0 1.9em }</style></head><body><ul class="ind"><li class="ix">Alpha entry</li><li class="ixs">Bravo sub</li></ul></body></html>"##;
    let probe = Probe::from_book_content(
        Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap(),
        Engine::Parley,
        &[crate::test_fixture("fonts/NotoSans-Regular.ttf")],
        crate::PublisherRenderMode::Reader.apply(Settings {
            width: 900,
            height: 1200,
            margin: 35,
            font_size: 34.,
            ..Default::default()
        }),
        0,
        Some(html.into()),
    )
    .unwrap();
    assert_eq!(word_box(&probe, "Alpha").x, 35, "the entry starts at the margin");
    let sub = word_box(&probe, "Bravo").x;
    assert!((60..=70).contains(&sub), "the sub-entry is indented 0.9em: {sub}");
}

#[test]
fn an_empty_padded_span_keeps_its_padding_without_source_text() {
    // A private-corpus book (037, 449 times) writes bullets as
    // `•<span class="spaces"/>Text` with `.spaces { padding-left: 1.2em }`.
    // KOReader draws the empty span's padding as the gap after the bullet;
    // Reader dropped it, so the text touched the bullet (2026-12-21). The gap
    // adds no source text, so offsets and selection are unchanged.
    let at = |body: &str| {
        let html = format!(
            r##"<html><head><style>p {{ margin: 0; text-indent: 0; }} .spaces {{ padding-left: 1.2em; }}</style></head><body>{body}</body></html>"##
        );
        Probe::from_book_content(
            Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap(),
            Engine::Parley,
            &[crate::test_fixture("fonts/NotoSans-Regular.ttf")],
            crate::PublisherRenderMode::Reader.apply(Settings {
                width: 900,
                height: 1200,
                margin: 35,
                font_size: 34.,
                ..Default::default()
            }),
            0,
            Some(html),
        )
        .unwrap()
    };
    let plain = at("<p>•Bravo</p>");
    let spaced = at(r#"<p>•<span class="spaces"></span>Bravo</p>"#);
    let gap = word_box(&spaced, "Bravo").x - word_box(&plain, "Bravo").x;
    assert!((38..=43).contains(&gap), "a 1.2em gap after the bullet: {gap}");
    assert_eq!(spaced.source.blocks[0].text, "•Bravo", "no source text is added");
}

#[test]
fn tabs_in_a_styled_books_preformatted_text_reach_tab_stops() {
    // perf/compare/pregen.epub (2026-12-21): in a chapter with publisher CSS,
    // tabs in `<pre>` drew as missing-glyph boxes and columns did not line up;
    // KOReader aligns them to tab stops.
    let html = "<html><head><style>p { margin: 0; } pre { font-size: 1em; }</style></head><body><pre>alpha\tbravo\nx\tyankee</pre></body></html>";
    let probe = Probe::from_book_content(
        Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap(),
        Engine::Parley,
        &[crate::test_fixture("fonts/NotoSans-Regular.ttf")],
        crate::PublisherRenderMode::Reader.apply(Settings {
            width: 900,
            height: 1200,
            margin: 35,
            font_size: 34.,
            ..Default::default()
        }),
        0,
        Some(html.into()),
    )
    .unwrap();
    let alpha = word_box(&probe, "alpha");
    let bravo = word_box(&probe, "bravo");
    let yankee = word_box(&probe, "yankee");
    assert!(
        (bravo.x - yankee.x).abs() <= 1,
        "both columns start at the same tab stop: {bravo:?} {yankee:?}"
    );
    // The tab itself draws nothing (fonts map it to their missing-glyph box).
    let mut probe = probe;
    let frame = probe.capture(0).unwrap();
    let ink = (alpha.y + 4..alpha.y + alpha.height - 4)
        .flat_map(|y| (alpha.x + alpha.width + 3..bravo.x - 3).map(move |x| (x, y)))
        .filter(|&(x, y)| frame[y as usize * 900 + x as usize] < 200)
        .count();
    assert_eq!(ink, 0, "the tab gap is blank");
}

#[test]
fn a_float_with_no_width_shrinks_around_its_framed_text_box() {
    // perf/compare/shrink2.epub (2026-12-21): `div { float: right }` holding a
    // framed `div` of two short lines shrinks to the frame in KOReader and the
    // text wraps beside it; Reader drew the frame full width above the text.
    let html = r##"<html><head><style>div.fr { float: right; margin: 0 0 0.6em 1em; } div.frame { border: 2px solid black; padding: 6px; background: #ddd; } div.fr p { margin: 0; text-indent: 0; } p { margin: 0; text-indent: 0; }</style></head><body><div class="fr"><div class="frame"><p>Tide table</p><p>High 06:12</p></div></div><p>Harbour wakes before the town. Gulls circle the fish market, the ferry sounds its horn, and the first carts rattle over the cobbles.</p></body></html>"##;
    let probe = Probe::from_book_content(
        Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap(),
        Engine::Parley,
        &[crate::test_fixture("fonts/NotoSans-Regular.ttf")],
        crate::PublisherRenderMode::Reader.apply(Settings {
            width: 900,
            height: 1200,
            margin: 35,
            font_size: 34.,
            ..Default::default()
        }),
        0,
        Some(html.into()),
    )
    .unwrap();
    let tide = word_box(&probe, "Tide");
    let text = word_box(&probe, "Harbour");
    assert!(tide.x > 450, "the framed box floats right, shrunk: {tide:?}");
    assert!(text.y < tide.y + 20 && text.x == 35, "the text wraps beside it: {text:?}");
    let frame_left = chapter(&probe)
        .padded_backgrounds
        .iter()
        .map(|fill| fill.left)
        .min();
    assert!(
        frame_left.is_some_and(|left| left > 400),
        "the frame is drawn around the shrunk box: {frame_left:?}"
    );
}

#[test]
fn a_float_with_no_width_shrinks_around_a_picture_beside_text() {
    // perf/compare/shrink2.epub (2026-12-21): `div { float: left; border }`
    // holding `<p><img/> Icon</p>` shrinks to the picture and its word in
    // KOReader; Reader did not float it, and lost its border.
    let html = r##"<html><head><style>div.fl { float: left; margin: 0 1em 0.6em 0; border: 1px solid black; padding: 4px; } div.fl p { margin: 0; text-indent: 0; } p { margin: 0; text-indent: 0; }</style></head><body><div class="fl"><p><img src="../images/shore.png"/> Icon</p></div><p>Harbour wakes before the town. Gulls circle the fish market, the ferry sounds its horn, and the first carts rattle over the cobbles.</p></body></html>"##;
    let probe = Probe::from_book_content(
        Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap(),
        Engine::Parley,
        &[crate::test_fixture("fonts/NotoSans-Regular.ttf")],
        crate::PublisherRenderMode::Reader.apply(Settings {
            width: 900,
            height: 1200,
            margin: 35,
            font_size: 34.,
            ..Default::default()
        }),
        0,
        Some(html.into()),
    )
    .unwrap();
    let icon = word_box(&probe, "Icon");
    let text = word_box(&probe, "Harbour");
    let image = &chapter(&probe).illustrations[0];
    assert!(
        icon.y < image.y as i32 + image.display.1 as i32,
        "the word stays on the picture's line: {icon:?} {:?}",
        (image.y, image.display)
    );
    assert!(icon.x < 35 + 144 + 60, "the float holds picture and word: {icon:?}");
    assert!(
        text.x > icon.x + icon.width && text.y < icon.y + icon.height,
        "the text wraps beside the shrunk float: {text:?} {icon:?}"
    );
}

#[test]
fn a_formula_with_a_tex_annotation_keeps_its_chapter() {
    // perf/compare/math3.epub (2026-12-21): MathML from LaTeX converters wraps
    // each formula in `<semantics>` with an `<annotation encoding="TeX">`.
    // `annotation` is also a FictionBook block name, so the paragraph was split
    // and the whole chapter failed to lay out; KOReader draws the formula.
    let html = r##"<html><head></head><body><p>Growth <math xmlns="http://www.w3.org/1998/Math/MathML"><semantics><mrow><msup><mi>e</mi><mi>x</mi></msup></mrow><annotation encoding="TeX">e^x</annotation></semantics></math> grows.</p></body></html>"##;
    let probe = Probe::from_book_content(
        Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap(),
        Engine::Parley,
        &[crate::test_fixture("fonts/NotoSans-Regular.ttf")],
        crate::PublisherRenderMode::Reader.apply(Settings {
            width: 900,
            height: 1200,
            margin: 35,
            font_size: 34.,
            ..Default::default()
        }),
        0,
        Some(html.into()),
    )
    .expect("the chapter lays out");
    assert_eq!(probe.source.blocks.len(), 1, "one paragraph");
    assert_eq!(chapter(&probe).illustrations.len(), 1, "the formula is drawn");
    let growth = word_box(&probe, "Growth");
    let grows = word_box(&probe, "grows");
    assert_eq!(growth.y, grows.y, "text and formula share the line");
}

#[test]
fn a_space_before_a_picture_that_ends_its_paragraph_is_kept() {
    // perf/compare/math3.epub (2026-12-21): `<p>menclose: <math/></p>` drew
    // the formula against the colon; KOReader keeps the space. The space
    // was held for following text that never came.
    let x = |body: &str| {
        let html = format!(r##"<html><head></head><body>{body}</body></html>"##);
        let probe = Probe::from_book_content(
            Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap(),
            Engine::Parley,
            &[crate::test_fixture("fonts/NotoSans-Regular.ttf")],
            crate::PublisherRenderMode::Reader.apply(Settings {
                width: 900,
                height: 1200,
                margin: 35,
                font_size: 34.,
                ..Default::default()
            }),
            0,
            Some(html),
        )
        .unwrap();
        chapter(&probe).illustrations[0].x.unwrap()
    };
    let m = r#"xmlns="http://www.w3.org/1998/Math/MathML""#;
    let spaced = x(&format!(r#"<p>Alpha: <math {m}><mi>x</mi></math></p>"#));
    let joined = x(&format!(r#"<p>Alpha:<math {m}><mi>x</mi></math></p>"#));
    let middle = x(&format!(r#"<p>Alpha: <math {m}><mi>x</mi></math> after</p>"#));
    assert!(spaced - joined >= 6, "the space is kept: {spaced} vs {joined}");
    assert_eq!(spaced, middle, "the same space as before a picture mid-line");
}

#[test]
fn an_html_cite_stays_inline_in_its_paragraph() {
    // perf/compare/inlinenames.epub (2026-12-21): `<p>As <cite>Title</cite>
    // says…</p>` split into three lines in Reader; CREngine defines `cite`
    // inline (only fb2.css makes FictionBook's quote a block).
    let html = r##"<html><head></head><body><p>As <cite>Harbour Notes</cite> says, gulls wake early.</p></body></html>"##;
    let probe = Probe::from_book_content(
        Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap(),
        Engine::Parley,
        &[crate::test_fixture("fonts/NotoSans-Regular.ttf")],
        crate::PublisherRenderMode::Reader.apply(Settings {
            width: 900,
            height: 1200,
            margin: 35,
            font_size: 34.,
            ..Default::default()
        }),
        0,
        Some(html.into()),
    )
    .unwrap();
    assert_eq!(probe.source.blocks.len(), 1, "one paragraph");
    assert_eq!(word_box(&probe, "As").y, word_box(&probe, "says").y, "one line");
}

#[test]
fn tabs_beside_bold_and_italic_code_reach_the_same_stops() {
    // perf/compare/pregen.epub follow-up (2026-12-21): `<pre><b>kw</b>\tx\n
    // y\t<i>z</i></pre>` fell off its tab stops. The font query shared by
    // the tab probes kept the italic attributes of an earlier run, so the
    // probe for the regular run found the italic face and gave up.
    let html = "<html><head></head><body><pre><b>alpha</b>\tbravo\nx\t<i>yankee</i></pre></body></html>";
    let probe = Probe::from_book_content(
        Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap(),
        Engine::Parley,
        &[crate::test_fixture("fonts/NotoSans-Regular.ttf")],
        crate::PublisherRenderMode::Reader.apply(Settings {
            width: 900,
            height: 1200,
            margin: 35,
            font_size: 34.,
            ..Default::default()
        }),
        0,
        Some(html.into()),
    )
    .unwrap();
    let bravo = word_box(&probe, "bravo");
    let yankee = word_box(&probe, "yankee");
    assert!((bravo.x - yankee.x).abs() <= 1, "same tab stop: {bravo:?} {yankee:?}");
}

#[test]
fn a_long_chapter_that_ends_with_a_rule_lays_out_its_last_page() {
    // A private-corpus MOBI (one long chapter ending `<hr /><a></a>`) crashed
    // the reader (2026-12-21): the long-chapter page bottom read a rule's
    // layout line, which has no source text, as a slice of the empty text.
    let long: String = (0..1800)
        .map(|n| format!("<p>Paragraph {n} of the harbour book, with a line of text.</p>"))
        .collect();
    let html = format!(r##"<html><head></head><body>{long}<hr /></body></html>"##);
    let mut probe = Probe::from_book_content(
        Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap(),
        Engine::Parley,
        &[crate::test_fixture("fonts/NotoSans-Regular.ttf")],
        crate::PublisherRenderMode::Reader.apply(Settings {
            width: 900,
            height: 1200,
            margin: 35,
            font_size: 34.,
            ..Default::default()
        }),
        0,
        Some(html),
    )
    .unwrap();
    let pages = probe.page_count();
    assert!(pages > 100);
    probe.capture(pages - 1).unwrap();
}

#[test]
fn an_empty_box_with_a_forced_break_starts_a_new_page() {
    // A Kindle page break (`<mbp:pagebreak/>`) becomes an empty box with a
    // forced break; the next text opens a new page, as in KOReader, instead
    // of the rule Reader drew (2026-12-21).
    let html = r##"<html><head></head><body><p>Alpha dedication.</p><div style="page-break-before: always"></div><p>Bravo contents.</p></body></html>"##;
    let probe = Probe::from_book_content(
        Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap(),
        Engine::Parley,
        &[crate::test_fixture("fonts/NotoSans-Regular.ttf")],
        crate::PublisherRenderMode::Reader.apply(Settings {
            width: 900,
            height: 1200,
            margin: 35,
            font_size: 34.,
            ..Default::default()
        }),
        0,
        Some(html.into()),
    )
    .unwrap();
    let alpha = probe.matches("Alpha")[0].clone();
    let bravo = probe.matches("Bravo")[0].clone();
    assert_eq!(probe.page_for(&alpha), Some(0));
    assert_eq!(probe.page_for(&bravo), Some(1), "the text after the break opens page 2");
    assert!(chapter(&probe).padded_backgrounds.is_empty(), "no rule is drawn");
}

#[test]
fn floated_list_items_without_markers_form_two_columns() {
    // Seen beside the pinned runtime (2026-12-20, perf/compare/cookbook.epub):
    // an ingredient list of `float: left; width: 50%` items with
    // `list-style: none` shows two columns in KOReader; Reader stacked them.
    let html = r#"<html><head><style>ul { list-style: none; margin: 0; padding: 0; } li { float: left; width: 50%; margin: 0; } p { margin: 0; text-indent: 0; clear: both; }</style></head><body><ul><li>flour</li><li>butter</li><li>salt</li><li>milk</li></ul><p>Method follows.</p></body></html>"#;
    let probe = Probe::from_book_content(
        Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap(),
        Engine::Parley,
        &[crate::test_fixture("fonts/NotoSans-Regular.ttf")],
        crate::PublisherRenderMode::Reader.apply(Settings {
            width: 900,
            height: 1200,
            margin: 35,
            font_size: 34.,
            ..Default::default()
        }),
        0,
        Some(html.into()),
    )
    .unwrap();
    let flour = word_box(&probe, "flour");
    let butter = word_box(&probe, "butter");
    let salt = word_box(&probe, "salt");
    let milk = word_box(&probe, "milk");
    let after = word_box(&probe, "Method");
    assert!((flour.y - butter.y).abs() < 4, "first pair shares a row: {flour:?} {butter:?}");
    assert!(butter.x > flour.x + 300, "second item in the right column: {butter:?}");
    assert!(salt.y > flour.y && (salt.y - milk.y).abs() < 4, "second row: {salt:?} {milk:?}");
    assert!((salt.x - flour.x).abs() < 4 && (milk.x - butter.x).abs() < 4);
    assert!(after.y > salt.y, "a cleared paragraph follows the list: {after:?}");
}

#[test]
fn floated_spans_sit_at_the_right_margin_of_their_line() {
    // Seen beside the pinned runtime (2026-12-20, perf/compare/drama.epub):
    // a cast list puts each role in `span { float: right }` and verse puts its
    // line number the same way; KOReader sets them at the right margin.
    let html = r#"<html><head><style>p { margin: 0; text-indent: 0; } span.role { float: right; font-style: italic; } p.v { margin-left: 1.5em; } span.ln { float: right; font-size: 0.75em; }</style></head><body><p>MARA<span class="role">captain</span></p><p>TOMAS<span class="role">brother</span></p><p class="v">and every bell is still;<span class="ln">10</span></p><p>Next line.</p></body></html>"#;
    let probe = Probe::from_book_content(
        Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap(),
        Engine::Parley,
        &[crate::test_fixture("fonts/NotoSans-Regular.ttf")],
        crate::PublisherRenderMode::Reader.apply(Settings {
            width: 900,
            height: 1200,
            margin: 35,
            font_size: 34.,
            ..Default::default()
        }),
        0,
        Some(html.into()),
    )
    .unwrap();
    let mara = word_box(&probe, "MARA");
    let captain = word_box(&probe, "captain");
    let tomas = word_box(&probe, "TOMAS");
    let brother = word_box(&probe, "brother");
    let still = word_box(&probe, "still");
    let number = word_box(&probe, "10");
    let next = word_box(&probe, "Next");
    let right = 900 - 35;
    assert!(captain.x + captain.width as i32 > right - 6, "role at the right margin: {captain:?}");
    assert!((captain.y - mara.y).abs() < 6, "role on its name's line: {captain:?} {mara:?}");
    assert!(brother.x + brother.width as i32 > right - 6 && (brother.y - tomas.y).abs() < 6);
    assert!(tomas.y > mara.y + 20, "each cast row on its own line: {tomas:?}");
    assert!(number.x + number.width as i32 > right - 6 && (number.y - still.y).abs() < 12);
    assert!(next.y > still.y + 20 && next.x < 60);
}

#[test]
fn a_page_break_between_framed_boxes_keeps_both_frames_closed() {
    // Seen beside the pinned runtime (2026-12-20, perf/compare/article.epub):
    // at a break between a framed details box and a framed figure, Reader lost
    // the box's bottom edge and the figure's top edge; CREngine keeps a box's
    // top edge with its first line and its bottom edge with its last.
    let border_rows = |frame: &[u8], width: usize| -> Vec<usize> {
        frame
            .chunks_exact(width)
            .enumerate()
            .filter(|(_, row)| row.iter().filter(|&&pixel| pixel < 128).count() > width * 7 / 10)
            .map(|(y, _)| y)
            .collect()
    };
    let mut checked = 0;
    for fillers in 10..26 {
        let filler = "<p>Filler line of plain text.</p>".repeat(fillers);
        let html = format!(
            r#"<html><head><style>p {{ margin: 0; text-indent: 0; }} div.box {{ border: 2px solid #000; padding: 0.4em; margin: 0.6em 0; }}</style></head><body>{filler}<div class="box"><p>Alpha closes the first box.</p></div><div class="box"><p>Bravo opens the second box.</p></div></body></html>"#
        );
        let mut probe = Probe::from_book_content(
            Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap(),
            Engine::Parley,
            &[crate::test_fixture("fonts/NotoSans-Regular.ttf")],
            crate::PublisherRenderMode::Reader.apply(Settings {
                width: 900,
                height: 1200,
                margin: 35,
                font_size: 34.,
                ..Default::default()
            }),
            0,
            Some(html),
        )
        .unwrap();
        let alpha = probe.matches("Alpha")[0].clone();
        let bravo = probe.matches("Bravo")[0].clone();
        let (pa, pb) = (probe.page_for(&alpha).unwrap(), probe.page_for(&bravo).unwrap());
        if pa == pb {
            continue;
        }
        checked += 1;
        let alpha_box = word_box(&probe, "Alpha");
        let bravo_box = word_box(&probe, "Bravo");
        let first = probe.capture(pa).unwrap();
        let second = probe.capture(pb).unwrap();
        assert!(
            border_rows(&first, 900).iter().any(|&y| y > (alpha_box.y + alpha_box.height as i32) as usize),
            "{fillers} fillers: the first box closes on its page"
        );
        assert!(
            border_rows(&second, 900).iter().any(|&y| y < bravo_box.y as usize),
            "{fillers} fillers: the second box opens with its top edge"
        );
    }
    assert!(checked > 0, "some filler count puts the break between the boxes");
}

#[test]
fn sized_boxes_with_auto_margins_sit_right_or_centred() {
    // Seen beside the pinned runtime (2026-12-20, perf/compare/automargin.epub):
    // an epigraph `div { width: 60%; margin: 1em 0 1em auto }` sits at the
    // right and a `width: 60%; margin: 0 auto` paragraph is centred in
    // KOReader; Reader's own layout ran both across the full column.
    let html = r#"<html><head><style>p { margin: 0; text-indent: 0; } div.epigraph { width: 60%; margin: 1em 0 1em auto; font-style: italic; } p.centre { width: 60%; margin: 0 auto; }</style></head><body><div class="epigraph"><p>Alpha opens the epigraph and wraps onto a second line.</p></div><p class="centre">Bravo is a centred narrow paragraph.</p><p>Charlie runs the full column.</p></body></html>"#;
    let probe = Probe::from_book_content(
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
    .unwrap();
    let column = 830;
    let alpha = word_box(&probe, "Alpha");
    let bravo = word_box(&probe, "Bravo");
    let charlie = word_box(&probe, "Charlie");
    assert_eq!(charlie.x, 35);
    assert!((alpha.x - (35 + column * 2 / 5)).abs() <= 2, "epigraph at the right: {alpha:?}");
    assert!((bravo.x - (35 + column / 5)).abs() <= 2, "paragraph centred: {bravo:?}");
}

#[test]
fn contents_entries_keep_the_rules_drawn_under_their_list_items() {
    // Seen beside the pinned runtime (2026-12-20, perf/compare/toc.epub): a
    // printed contents page draws `li { border-bottom: 1px dotted }` under
    // each entry; Reader framed only `display: block` boxes, not list items.
    let html = r##"<html><head><style>ol { list-style: none; margin: 0; padding: 0; } li { border-bottom: 2px solid #000; } span.pg { float: right; } p { margin: 0; text-indent: 0; }</style></head><body><ol><li><a href="#x">Alpha entry<span class="pg">7</span></a></li><li><a href="#y">Bravo entry<span class="pg">19</span></a></li></ol><p>After.</p></body></html>"##;
    let mut probe = Probe::from_book_content(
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
    .unwrap();
    let alpha = word_box(&probe, "Alpha");
    let bravo = word_box(&probe, "Bravo");
    let page = word_box(&probe, "19");
    let frame = probe.capture(0).unwrap();
    let rules = frame
        .chunks_exact(900)
        .enumerate()
        .filter(|(_, row)| row.iter().filter(|&&pixel| pixel < 128).count() > 600)
        .map(|(y, _)| y as i32)
        .collect::<Vec<_>>();
    let under = |line: &crate::selection::HighlightRect, next: i32| {
        rules.iter().any(|&y| y >= line.y + line.height as i32 - 4 && y < next)
    };
    assert!(under(&alpha, bravo.y + 4), "a rule under the first entry: {rules:?}");
    assert!(under(&bravo, bravo.y + 120), "a rule under the second entry: {rules:?}");
    assert!(page.x > 780, "the page number sits at the right margin: {page:?}");
}

#[test]
fn a_floated_span_floats_in_a_paragraph_with_a_first_line_indent() {
    // Book paragraphs usually carry `text-indent`; the nested-float path
    // required none, so a verse line number stayed inline there
    // (perf/compare/toc.epub probe, 2026-12-20).
    let html = r##"<html><head><style>p { margin: 0; text-indent: 2em; } span.ln { float: right; }</style></head><body><p>Alpha opens an indented paragraph with enough words to wrap onto a second line here.<span class="ln">10</span></p><p>Bravo plain indented paragraph with enough words to wrap onto a second line here.</p></body></html>"##;
    let probe = Probe::from_book_content(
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
    .unwrap();
    let alpha = word_box(&probe, "Alpha");
    let bravo = word_box(&probe, "Bravo");
    let number = word_box(&probe, "10");
    assert_eq!(alpha.x, bravo.x, "the first-line indent is kept: {alpha:?} {bravo:?}");
    assert!(alpha.x > 90, "indented: {alpha:?}");
    assert!(number.x + number.width as i32 >= 900 - 35 - 2, "at the right margin: {number:?}");
}

#[test]
fn a_forced_break_before_a_framed_box_keeps_its_top_edge_with_the_box() {
    // Seen in a private-corpus book beside the pinned runtime (2026-12-20):
    // chapter summaries are `figure { border; padding: 1em; page-break-before:
    // always }`; Reader drew the frame's top edge on the previous page.
    let html = r##"<html><head><style>p { margin: 0; text-indent: 0; } div.box { border: 2px solid #000; padding: 1em; page-break-before: always; } h4 { margin: 0; }</style></head><body><p>Alpha before the box.</p><div class="box"><h4>Bravo summary</h4><p>Charlie inside the box.</p></div><p>Delta after.</p></body></html>"##;
    let mut probe = Probe::from_book_content(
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
    .unwrap();
    let alpha = probe.matches("Alpha")[0].clone();
    let bravo = probe.matches("Bravo")[0].clone();
    let (first, second) = (probe.page_for(&alpha).unwrap(), probe.page_for(&bravo).unwrap());
    assert!(second > first, "the forced break moves the box to a new page");
    let rows = |frame: &[u8]| {
        frame
            .chunks_exact(900)
            .enumerate()
            .filter(|(_, row)| row.iter().filter(|&&pixel| pixel < 128).count() > 600)
            .map(|(y, _)| y as i32)
            .collect::<Vec<_>>()
    };
    let bravo_box = word_box(&probe, "Bravo");
    let before = rows(&probe.capture(first).unwrap());
    let after = rows(&probe.capture(second).unwrap());
    assert!(before.is_empty(), "no frame edge left on the earlier page: {before:?}");
    assert!(after.iter().any(|&y| y < bravo_box.y), "the top edge opens the box: {after:?} {bravo_box:?}");
}

#[test]
fn a_framed_sized_box_keeps_its_width_and_is_centred() {
    // perf/compare/automargin.epub (2026-12-20): a letter box
    // `width: 70%; margin: 1em auto; border; padding` is centred at its width
    // in KOReader; Reader's own layout ran it across the full column.
    let html = r##"<html><head><style>p { margin: 0; text-indent: 0; } div.letter { width: 70%; margin: 1em auto; border: 2px solid #000; padding: 0.5em; }</style></head><body><div class="letter"><p>Alpha words for a framed narrow letter box that wraps.</p></div><p>After.</p></body></html>"##;
    let mut probe = Probe::from_book_content(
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
    .unwrap();
    let alpha = word_box(&probe, "Alpha");
    let frame = probe.capture(0).unwrap();
    let edges = frame
        .chunks_exact(900)
        .filter_map(|row| {
            let dark: Vec<usize> = row
                .iter()
                .enumerate()
                .filter(|(_, pixel)| **pixel < 128)
                .map(|(x, _)| x)
                .collect();
            (dark.len() > 300).then(|| (dark[0] as i32, *dark.last().unwrap() as i32))
        })
        .next()
        .expect("the frame's top edge");
    // 70% of the 830 px column, plus 2 x 17 px padding and 2 x 2 px border.
    let outer = 830 * 7 / 10 + 34 + 4;
    assert!((edges.1 + 1 - edges.0 - outer).abs() <= 3, "frame width: {edges:?}");
    assert!(((edges.0 - 35) - (830 - outer) / 2).abs() <= 3, "centred: {edges:?}");
    assert!((alpha.x - (edges.0 + 2 + 17)).abs() <= 3, "text inset by border and padding: {alpha:?}");
}

#[test]
fn a_framed_summary_box_with_a_heading_and_a_list_keeps_its_width() {
    // A private-corpus book (061) has 72 chapter summaries as
    // `figure.box { width: 90%; margin: auto; border; padding }` holding a
    // heading and a list, inside a plain `section`; KOReader insets them,
    // Reader ran them full width.
    let html = r##"<html><head><style>p { margin: 0; text-indent: 0; } figure.box { width: 90%; margin: 1em auto; border: 2px solid #000; padding: 1em 2%; clear: both; page-break-inside: avoid; }</style></head><body><section><figure class="box"><h4>Bravo summary</h4><ul><li>Alpha point one</li><li>Charlie point two</li></ul></figure><p>After.</p></section></body></html>"##;
    let mut probe = Probe::from_book_content(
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
    .unwrap();
    let heading = word_box(&probe, "Bravo");
    let item = word_box(&probe, "Charlie");
    let frame = probe.capture(0).unwrap();
    let (left, right) = frame
        .chunks_exact(900)
        .filter_map(|row| {
            let dark: Vec<usize> = row
                .iter()
                .enumerate()
                .filter(|(_, pixel)| **pixel < 128)
                .map(|(x, _)| x)
                .collect();
            (dark.len() > 300).then(|| (dark[0] as i32, *dark.last().unwrap() as i32))
        })
        .next()
        .expect("the frame's top edge");
    assert!(left > 45 && right < 855, "the frame is inset from the column: {left}..{right}");
    assert!((left - 35 - (864 - right)).abs() <= 2, "and centred: {left}..{right}");
    assert!(heading.x > left && item.x > heading.x, "content inside the frame: {heading:?} {item:?}");
}

#[test]
fn a_short_centred_rule_keeps_space_on_both_sides() {
    // perf/compare/automargin.epub (2026-12-20): `hr { width: 30%; margin: 1em
    // auto }` took no space after it in Reader's layout and touched the next
    // line or frame; KOReader keeps it apart.
    let html = r##"<html><head><style>p { margin: 0; text-indent: 0; } hr { width: 30%; margin: 1em auto; }</style></head><body><p>Alpha above.</p><hr/><p>Bravo below.</p></body></html>"##;
    let mut probe = Probe::from_book_content(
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
    .unwrap();
    let alpha = word_box(&probe, "Alpha");
    let bravo = word_box(&probe, "Bravo");
    let frame = probe.capture(0).unwrap();
    let rule: Vec<i32> = frame
        .chunks_exact(900)
        .enumerate()
        .filter(|(y, row)| {
            *y as i32 > alpha.y + alpha.height as i32 - 2
                && *y as i32 <= bravo.y
                && row.iter().filter(|&&pixel| pixel < 200).count() > 150
        })
        .map(|(y, _)| y as i32)
        .collect();
    let (top, bottom) = (rule[0], *rule.last().unwrap());
    assert!(top - (alpha.y + alpha.height as i32) >= 6, "space above the rule: {rule:?} {alpha:?}");
    assert!(bravo.y - bottom >= 6, "space below the rule: {rule:?} {bravo:?}");
}

#[test]
fn a_space_after_a_bullet_picture_at_the_start_of_a_paragraph_is_kept() {
    // A private-corpus book (045) writes list bullets as
    // `<p><img src="bullet.png"/> Item text</p>`; KOReader keeps the space after
    // the picture, Reader dropped it at the start of a block (2026-12-20).
    let at = |body: &str| {
        let html = format!(
            r##"<html><head><style>p {{ margin: 0; text-indent: 0; }}</style></head><body>{body}</body></html>"##
        );
        let probe = Probe::from_book_content(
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
            Some(html),
        )
        .unwrap();
        word_box(&probe, "Cultivate").x
    };
    let spaced = at(r##"<p><img src="../images/shore.png" style="height:0.3em"/> Cultivate words</p>"##);
    let joined = at(r##"<p><img src="../images/shore.png" style="height:0.3em"/>Cultivate words</p>"##);
    let middle = at(r##"<p>Alpha <img src="../images/shore.png" style="height:0.3em"/> Cultivate words</p>"##)
        - at(r##"<p>Alpha <img src="../images/shore.png" style="height:0.3em"/>Cultivate words</p>"##);
    assert!(spaced - joined >= 6, "the space after the picture is kept: {spaced} vs {joined}");
    assert_eq!(spaced - joined, middle, "the same space as after a picture mid-line");
}

#[test]
fn a_contents_entry_with_sub_entries_floats_its_page_number() {
    // perf/compare/toc.epub (2026-12-20): a part entry holds its own
    // sub-list, so its text is an anonymous block; the floated page number
    // stayed inline ("HARBOUR1") while KOReader sets it at the right margin.
    let html = r##"<html><head><style>ol { list-style: none; margin: 0; padding: 0; } span.pg { float: right; } p { margin: 0; text-indent: 0; } li.part > a { text-transform: uppercase; }</style></head><body><ol><li class="part"><a href="#x">Alpha part<span class="pg">7</span></a><ol><li><a href="#y">Bravo chapter<span class="pg">9</span></a></li></ol></li></ol><p>After.</p></body></html>"##;
    let probe = Probe::from_book_content(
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
    .unwrap();
    let part = word_box(&probe, "Alpha");
    let seven = word_box(&probe, "7");
    let nine = word_box(&probe, "9");
    assert!(seven.x + seven.width as i32 >= 900 - 35 - 2, "part page number at the right: {seven:?}");
    assert!((seven.y - part.y).abs() < 6, "on the part's line: {seven:?} {part:?}");
    assert!(nine.x + nine.width as i32 >= 900 - 35 - 2, "chapter page number at the right: {nine:?}");
    // The part keeps its own styles (here uppercase): the same width as an
    // entry without sub-entries.
    let flat = Probe::from_book_content(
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
        Some(html.replace("<ol><li><a href=\"#y\">Bravo chapter<span class=\"pg\">9</span></a></li></ol>", "")),
    )
    .unwrap();
    let flat_part = word_box(&flat, "Alpha");
    assert!(
        (part.width as i32 - flat_part.width as i32).abs() <= 2,
        "the part keeps its text-transform: {part:?} {flat_part:?}"
    );
}

#[test]
fn uppercase_text_beside_an_inline_box_keeps_its_case() {
    // An uppercase contents entry with a floated page number lost its case:
    // case transforms were skipped for any paragraph holding an inline box.
    let width = |body: &str| {
        let html = format!(
            r##"<html><head><style>p {{ margin: 0; text-indent: 0; }} p.u {{ text-transform: uppercase; }} span.pg {{ float: right; }}</style></head><body>{body}</body></html>"##
        );
        let probe = Probe::from_book_content(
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
            Some(html),
        )
        .unwrap();
        word_box(&probe, "harbour").width as i32
    };
    let upper = width(r##"<p class="u">harbour</p>"##);
    let lower = width(r##"<p>harbour</p>"##);
    assert!(upper > lower, "uppercase is wider: {upper} vs {lower}");
    let float = width(r##"<p class="u">harbour<span class="pg">7</span></p>"##);
    let picture =
        width(r##"<p class="u">harbour <img src="../images/shore.png" style="height:0.5em"/></p>"##);
    assert!((float - upper).abs() <= 2, "beside a float: {float} vs {upper}");
    assert!((picture - upper).abs() <= 2, "beside a picture: {picture} vs {upper}");
}

#[test]
fn a_vertical_align_length_raises_or_lowers_the_text() {
    // KOReader raises the box by the length (`lvrend.cpp`, em of its own font);
    // Reader dropped the declaration and kept the word on the baseline.
    let mut probe = render(
        r#"<html xmlns="http://www.w3.org/1999/xhtml"><head></head><body><p>xxx <span style="vertical-align: 0.5em">xxx</span> xxx <span style="vertical-align: -0.5em">xxx</span> xxx <span style="vertical-align: 50%">xxx</span> xxx</p></body></html>"#,
    );
    let frame = probe.capture(0).unwrap();
    let width = probe.settings.width as usize;
    // The top row of ink in each word: ink columns separated by blank gaps
    // wider than the space between letters.
    let column_tops: Vec<Option<usize>> = (0..width)
        .map(|x| (0..300).find(|&y| frame[y * width + x] < 128))
        .collect();
    let mut words: Vec<usize> = Vec::new();
    let mut gap = usize::MAX;
    for top in column_tops {
        match top {
            Some(y) if gap > 6 => {
                words.push(y);
                gap = 0;
            }
            Some(y) => {
                let last = words.last_mut().unwrap();
                *last = (*last).min(y);
                gap = 0;
            }
            None => gap = gap.saturating_add(1),
        }
    }
    assert!(words.len() >= 7, "{words:?}");
    let plain = words[0];
    // Half an em of the 34px font is 17px.
    assert!((plain as i32 - words[1] as i32 - 17).abs() <= 2, "{words:?}");
    assert!((words[3] as i32 - plain as i32 - 17).abs() <= 2, "{words:?}");
    assert!(plain as i32 - words[5] as i32 > 10, "{words:?}");
    assert_eq!(words[2], plain);
}

#[test]
fn a_padded_paragraph_keeps_its_margin_outside_the_padding() {
    // An indented verse line (`margin-left` with a hanging indent made of
    // padding and a negative `text-indent`) lost its margin: a text paragraph
    // with padding took only the padding. KOReader indents it.
    let css = "p { margin: 0; text-indent: 1.2em; } p.line { text-indent: -1.5em; padding-left: 1.5em; } p.line.i1 { margin-left: 1.5em; } p.pm { padding-left: 1.5em; margin-left: 1.5em; }";
    let probe = render(&format!(r#"<html xmlns="http://www.w3.org/1999/xhtml"><head><style>{css}</style></head><body><p class="line">alpha plain</p><p class="line i1">bravo indented</p><p class="pm">delta both</p></body></html>"#));
    let x = |word| word_box(&probe, word).x;
    // 1.5em of the 34px font is 51px; the first-line indent 1.2em is 41px.
    assert_eq!(x("alpha"), 35);
    assert!((x("bravo") - 86).abs() <= 1, "bravo {}", x("bravo"));
    assert!((x("delta") - 177).abs() <= 1, "delta {}", x("delta"));
}
