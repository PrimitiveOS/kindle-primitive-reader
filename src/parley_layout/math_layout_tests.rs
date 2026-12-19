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
