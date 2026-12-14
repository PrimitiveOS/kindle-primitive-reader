use super::*;
use crate::{Anchor, Engine, Probe, Renderer};

fn probe(markup: &str) -> Probe {
    Probe::from_book_content(
        Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap(),
        Engine::Parley,
        &[crate::test_fixture("fonts/NotoSans-Regular.ttf")],
        Settings {
            width: 650,
            height: 640,
            font_size: 40.,
            margin: 28,
            ..Settings::default()
        },
        0,
        Some(markup.into()),
    )
    .unwrap()
}

#[test]
fn inline_text_background_reaches_its_run_and_paints_behind_glyphs() {
    let styled_markup = r##"<html><body><p>Before <span id="painted" style="background-color:#ccc">word</span> after.</p></body></html>"##;
    let plain_markup = styled_markup.replace(" style=\"background-color:#ccc\"", "");
    let mut baseline = probe(&plain_markup);
    let mut styled = probe(styled_markup);
    let anchor = styled.fragment("painted").unwrap();
    let end = Anchor {
        raw_caret: None,
        offset: anchor.offset + "word".len(),
        ..anchor.clone()
    };
    let selection = styled.select_range(&anchor, &end).unwrap();
    let areas = styled.selection_rects(0, &selection);
    assert_eq!(areas.len(), 1);

    let Renderer::Parley(renderer) = &styled.renderer else {
        panic!("Expected horizontal text layout");
    };
    let paragraph = renderer
        .paragraphs
        .iter()
        .find(|paragraph| paragraph.key == anchor.block)
        .unwrap();
    let painted_run = paragraph
        .layout
        .lines()
        .flat_map(|line| line.items())
        .find_map(|item| {
            let PositionedLayoutItem::GlyphRun(run) = item else {
                return None;
            };
            run.run()
                .clusters()
                .any(|cluster| {
                    cluster.style_index() == run.style_index()
                        && cluster.text_range().contains(&anchor.offset)
                })
                .then_some(run)
        })
        .expect("The selected source character has a shaped run");
    assert_eq!(painted_run.style().brush.background, Some(204));

    let plain = baseline.capture(0).unwrap();
    let filled = styled.capture(0).unwrap();
    let width = 650;
    let area = areas[0];
    let background_pixels = (area.y..area.y + area.height)
        .flat_map(|y| {
            let start = y as usize * width + area.x as usize;
            filled[start..start + area.width as usize].iter().copied()
        })
        .filter(|&pixel| pixel == 204)
        .count();
    let baseline_background_pixels = (area.y..area.y + area.height)
        .flat_map(|y| {
            let start = y as usize * width + area.x as usize;
            plain[start..start + area.width as usize].iter().copied()
        })
        .filter(|&pixel| pixel == 204)
        .count();
    assert!(background_pixels > baseline_background_pixels);
}

#[test]
fn demoted_block_inherits_its_inline_wrapper_background_overlay() {
    let markup = r##"<html><head><style>p { display:inline }</style></head><body><div><span style="background-color:#ccc"><p id="painted">word</p><p>tail</p></span></div></body></html>"##;
    let probe = probe(markup);
    let anchor = probe.fragment("painted").unwrap();
    let Renderer::Parley(renderer) = &probe.renderer else {
        panic!("Expected horizontal text layout");
    };
    let paragraph = renderer
        .paragraphs
        .iter()
        .find(|paragraph| paragraph.key == anchor.block)
        .unwrap();
    let painted_run = paragraph
        .layout
        .lines()
        .flat_map(|line| line.items())
        .find_map(|item| {
            let PositionedLayoutItem::GlyphRun(run) = item else {
                return None;
            };
            run.run()
                .clusters()
                .any(|cluster| {
                    cluster.style_index() == run.style_index()
                        && cluster.text_range().contains(&anchor.offset)
                })
                .then_some(run)
        })
        .expect("The selected source character has a shaped run");
    assert_eq!(painted_run.style().brush.background, Some(204));
}
