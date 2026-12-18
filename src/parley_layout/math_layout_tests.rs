//! Formula placement, as seen beside the pinned KOReader runtime (2026-12-19).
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
