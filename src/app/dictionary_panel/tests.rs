use super::*;
use crate::app::selection_popup::SelectionAction;
use crate::app::tests::Fixture;
use crate::dictionary::tests::write_dictionary;

#[test]
fn dictionary_turkic_uppercase_popup_keeps_cross_reference_targeted() {
    let mut s = Simulation::new();
    let book = s.fixture.root.join("Reading passage.txt");
    std::fs::write(
        &book,
        "Before sunrise, a coastal reader checks the beacon from a sheltered path.\n\nThe tide has turned, and the marker now points toward the open channel.",
    )
    .unwrap();
    s.app.open_path(&book).unwrap();
    let html = "<p lang='tr' style='text-transform:uppercase'>i ı I İ i&#x307; \
        <a href='bword://child'>i child</a></p>";
    write_dictionary(
        &s.fixture.root.join("dictionaries"),
        "Turkish glossary",
        "sametypesequence=h\n",
        &[("term", html.as_bytes()), ("child", b"Linked definition.")],
    );

    s.app.look_up("term").unwrap();
    let frame = s.draw(Some("dictionary-turkic-uppercase.png"));
    assert!(frame.iter().any(|pixel| *pixel < 128));
    let entry = &s.app.definitions[0];
    assert_eq!(entry.text, "İ I I İ İ\u{0307} İ CHİLD");
    let link_index = entry
        .article
        .as_ref()
        .unwrap()
        .links
        .iter()
        .position(|link| &entry.text[link.range.clone()] == "İ CHİLD")
        .unwrap();

    let (popup, _, rows) = s.app.definition_layout();
    let view = &s.app.dictionary_navigation.view;
    let rect = body(popup);
    let (x, y) = view
        .layout
        .get()
        .unwrap()
        .iter()
        .skip(view.first_line(i32::try_from(rows).unwrap()))
        .take(rows)
        .enumerate()
        .filter_map(|(row, line)| {
            let (_, left, right) = line
                .links
                .get()?
                .iter()
                .find(|(index, _, _)| *index == link_index)?;
            Some((
                (line.bounds(rect).x + (right + left) / 2) as f32,
                (rect.y + row as i32 * LINE + LINE / 2) as f32,
            ))
        })
        .last()
        .expect("localized link should retain a visible hit target");
    assert_eq!(s.app.input(Input::Tap(x, y)), Change::Partial);
    assert_eq!(s.app.definition_word, "child");
    assert_eq!(s.app.definitions[0].text, "Linked definition.");
}

#[test]
fn dictionary_hidden_popup_filters_content_and_preserves_visible_link() {
    let mut s = Simulation::new();
    let book = s.fixture.root.join("Reading passage.txt");
    std::fs::write(
        &book,
        "At dusk the beacon marks the safe channel. A coastal reader follows the light toward the harbour entrance.",
    )
    .unwrap();
    s.app.open_path(&book).unwrap();
    let html = "<div>Before<br style='display:none'> <span class='hidden'>secret \
        <a href='bword://hidden'>secret link</a></span> after \
        <a href='bword://visible'>visible link</a>.</div>\
        <p style='display:none'>hidden block</p><span hidden>hidden attribute</span> \
        <span hidden style='display:inline'>attribute override</span> \
        <span class='hidden' style='display:block'>inline override</span> \
        <span class='locked' style='display:block'>important stylesheet wins</span> \
        <span style='display:none!important'>important inline hidden</span>";
    write_dictionary(
        &s.fixture.root.join("dictionaries"),
        "Visibility glossary",
        "sametypesequence=h\n",
        &[
            ("term", html.as_bytes()),
            ("visible", b"Visible child definition."),
        ],
    );
    std::fs::write(
        s.fixture.root.join("dictionaries/Visibility glossary.css"),
        ".hidden { display:none } .locked { display:none!important }",
    )
    .unwrap();

    s.app.look_up("term").unwrap();
    let pixels = s.draw(Some("dictionary-hidden-content.png"));
    let definition = &s.app.definitions[0];
    assert!(definition.text.contains("Before after visible link."));
    assert!(
        definition
            .text
            .contains("attribute override inline override")
    );
    for hidden in [
        "secret",
        "hidden block",
        "hidden attribute",
        "important stylesheet wins",
        "important inline hidden",
    ] {
        assert!(
            !definition.text.contains(hidden),
            "hidden text leaked: {hidden}"
        );
    }
    assert!(definition.article.as_ref().unwrap().images.is_empty());
    let links = &definition.article.as_ref().unwrap().links;
    assert_eq!(links.len(), 1);
    assert_eq!(&definition.text[links[0].range.clone()], "visible link");
    assert!(pixels.iter().any(|pixel| *pixel < 128));

    let (popup, _, rows) = s.app.definition_layout();
    let view = &s.app.dictionary_navigation.view;
    let rect = body(popup);
    let (x, y) = view
        .layout
        .get()
        .unwrap()
        .iter()
        .skip(view.first_line(i32::try_from(rows).unwrap()))
        .take(rows)
        .enumerate()
        .filter_map(|(row, line)| {
            let (_, left, right) = line.links.get()?.iter().find(|(index, _, _)| *index == 0)?;
            Some((
                (line.bounds(rect).x + (right + left) / 2) as f32,
                (rect.y + row as i32 * LINE + LINE / 2) as f32,
            ))
        })
        .last()
        .expect("visible cross-reference should keep its hit target after filtering");
    assert_eq!(s.app.input(Input::Tap(x, y)), Change::Partial);
    assert_eq!(s.app.definition_word, "visible");
    assert_eq!(s.app.definitions[0].text, "Visible child definition.");
}

#[test]
fn dictionary_inline_vertical_alignment_uses_the_wrapped_line_geometry() {
    use crate::dictionary::article::{BaselineShift, InlineVerticalAlignment};

    let shift = |alignment| BaselineShift {
        alignment: Some(alignment),
        parent_font_scale: 10_000,
        element_font_scale: 5_000,
        ..BaselineShift::default()
    };
    let pixels = |alignment| baseline_shift_pixels(20, 10_000, 25, 25, shift(alignment));

    assert_eq!(pixels(InlineVerticalAlignment::Top), 19);
    assert_eq!(pixels(InlineVerticalAlignment::Bottom), 0);
    assert_eq!(pixels(InlineVerticalAlignment::TextTop), 12);
    assert_eq!(pixels(InlineVerticalAlignment::TextBottom), 0);
    assert_eq!(pixels(InlineVerticalAlignment::Middle), 6);
}

#[test]
fn dictionary_sup_sub_and_css_vertical_align_reach_the_wrapped_line() {
    use crate::dictionary::article::InlineVerticalAlignment;

    // Wide enough to keep the sample on one line at the default 43 px text.
    const ARTICLE_WIDTH: i32 = 520;

    let mut s = Simulation::new();
    let html = "<p>H<sub>2</sub>O x<sup>2</sup> <span class='offset'>shift</span> <span class='text-top'>top</span> <span class='priority' style='vertical-align:bottom !important'>bottom</span></p>";
    write_dictionary(
        &s.fixture.root.join("dictionaries"),
        "Vertical alignment",
        "sametypesequence=h\n",
        &[("term", html.as_bytes())],
    );
    std::fs::write(
        s.fixture.root.join("dictionaries/Vertical alignment.css"),
        ".offset { vertical-align: calc(1em + 2px - 5%) } \
         .text-top { vertical-align: text-top } \
         .priority { vertical-align: top !important }",
    )
    .unwrap();
    s.app.look_up("term").unwrap();
    s.draw(Some("dictionary-vertical-align.png"));

    let definition = &s.app.definitions[0];
    assert_eq!(definition.text, "H2O x2 shift top bottom");
    let article = definition.article.as_ref().unwrap();
    let shift_at = |byte: usize| {
        article
            .text_baseline_shifts
            .iter()
            .find(|span| span.range.contains(&byte))
            .map(|span| span.shift)
    };
    let font_scale_at = |byte: usize| {
        article
            .text_font_scales
            .iter()
            .find(|span| span.range.contains(&byte))
            .map(|span| span.scale)
    };
    let sub = definition.text.find("H2").unwrap() + 1;
    let sup = definition.text.find("x2").unwrap() + 1;
    let offset = definition.text.find("shift").unwrap();
    let text_top = definition.text.find("top").unwrap();
    let important = definition.text.find("bottom").unwrap();

    assert_eq!(font_scale_at(sub), Some(7_000));
    assert_eq!(font_scale_at(sup), Some(7_000));
    assert_eq!(shift_at(sub).unwrap().font, -8_000);
    assert_eq!(shift_at(sup).unwrap().font, 2_500);
    let calc = shift_at(offset).unwrap();
    assert_eq!((calc.font, calc.pixels, calc.percent), (10_000, 200, -500));
    assert_eq!(
        shift_at(text_top).unwrap().alignment,
        Some(InlineVerticalAlignment::TextTop)
    );
    assert_eq!(
        shift_at(important).unwrap().alignment,
        Some(InlineVerticalAlignment::Bottom)
    );

    let rows = article_layout(
        &mut s.canvas,
        definition,
        ARTICLE_WIDTH,
        DefinitionTypography(font_size::DEFAULT),
    );
    assert_eq!(rows.len(), 1);
    let line = &rows[0];
    let inline_pixels_at = |byte: usize| {
        let local_byte = byte - line.range.start;
        line.inline_baseline_shifts
            .iter()
            .find(|(range, _)| range.contains(&local_byte))
            .map(|(_, pixels)| *pixels)
            .unwrap()
    };
    assert!(line.baseline_top > 0);
    assert!(line.baseline_bottom > 0);
    assert!(inline_pixels_at(sup) > 0);
    assert!(inline_pixels_at(sub) < 0);
}

#[test]
fn dictionary_inline_borders_wrap_reserve_logical_edges_and_paint() {
    const ARTICLE_WIDTH: i32 = 180;

    let mut s = Simulation::new();
    let fonts = [
        "fonts/NotoSans-Regular.ttf",
        "fonts/NotoSansArabic-Regular.ttf",
    ]
    .map(|font| crate::test_fixture(font).to_string_lossy().into_owned());
    s.canvas = Canvas::new(WIDTH, HEIGHT, &fonts).unwrap();
    let html = concat!(
        "<p>LTR before <span class='frame' style='border-left:4px solid #000 !important; padding-left:3px'>",
        "A framed phrase wraps over several visual lines and remains readable",
        "</span> after.</p>",
        "<p dir='rtl'><span dir='auto' class='frame rtl-frame'>",
        "هذا النص العربي الطويل يلتف عبر عدة أسطر ويبقى الإطار حوله",
        "</span></p>"
    );
    write_dictionary(
        &s.fixture.root.join("dictionaries"),
        "Inline borders",
        "sametypesequence=h\n",
        &[("term", html.as_bytes())],
    );
    std::fs::write(
        s.fixture.root.join("dictionaries/Inline borders.css"),
        ".frame { border-left:1px solid #000 !important; border-right:1px solid #000; border-top:2px solid #000; border-bottom:2px solid #000; padding:1px; } .rtl-frame { border-right:4px solid #000; }",
    )
    .unwrap();
    s.app.look_up("term").unwrap();
    let pixels = s.draw(Some("dictionary-inline-borders.png"));

    let definition = &s.app.definitions[0];
    let article = definition.article.as_ref().unwrap();
    assert_eq!(article.inline_borders.len(), 2);
    let ltr_span = article
        .inline_borders
        .iter()
        .find(|border| definition.text[border.range.clone()].starts_with("A framed"))
        .unwrap();
    let rtl_span = article
        .inline_borders
        .iter()
        .find(|border| definition.text[border.range.clone()].starts_with('ه'))
        .unwrap();
    let rows = article_layout(
        &mut s.canvas,
        definition,
        ARTICLE_WIDTH,
        DefinitionTypography(font_size::DEFAULT),
    );

    let fragments_for = |span: &crate::dictionary::article::InlineBorderSpan| {
        rows.iter()
            .filter_map(|line| {
                line.inline_borders
                    .iter()
                    .find(|fragment| {
                        let start = line.range.start + fragment.range.start;
                        let end = line.range.start + fragment.range.end;
                        start < span.range.end && span.range.start < end
                    })
                    .map(|fragment| (line, fragment))
            })
            .collect::<Vec<_>>()
    };
    let ltr = fragments_for(ltr_span);
    let rtl = fragments_for(rtl_span);
    assert!(
        ltr.len() >= 2,
        "LTR inline border should wrap into multiple rows"
    );
    assert!(
        rtl.len() >= 2,
        "RTL inline border should wrap into multiple rows"
    );

    let (first_ltr_line, first_ltr) = ltr.first().unwrap();
    let (_, last_ltr) = ltr.last().unwrap();
    assert!(first_ltr.start_advance > first_ltr.end_advance);
    assert!(first_ltr.start_advance > 0);
    assert_eq!(first_ltr.end_advance, 0);
    assert_eq!(last_ltr.start_advance, 0);
    assert!(last_ltr.end_advance > 0);
    assert!(first_ltr_line.inline_border_top > 0);
    assert!(first_ltr_line.inline_border_bottom > 0);

    let (_, first_rtl) = rtl.first().unwrap();
    let (_, last_rtl) = rtl.last().unwrap();
    assert_eq!(rtl_span.direction, Some(parley::BaseDirection::Auto));
    assert!(rtl.iter().all(|(line, _)| line.rtl == Some(true)));
    assert!(
        first_rtl.start_advance > last_rtl.end_advance,
        "RTL start {} should follow the wider right border than end {}",
        first_rtl.start_advance,
        last_rtl.end_advance
    );
    assert!(first_rtl.start_advance > 0);
    assert_eq!(first_rtl.end_advance, 0);
    assert_eq!(last_rtl.start_advance, 0);
    assert!(last_rtl.end_advance > 0);

    let popup = s.app.definition_layout().0;
    let body = body(popup);
    let screen_lines = s.app.dictionary_navigation.view.layout.get().unwrap();
    let mut row_y = body.y;
    let mut checked_space = false;
    for line in screen_lines {
        let row = Rect::new(body.x, row_y, body.w, line.height);
        row_y += line.height;
        let line_rect = line.bounds(row);
        let Some(placement) = line.placed.get() else {
            continue;
        };
        for fragment in &line.inline_borders {
            let start = line.range.start + fragment.range.start;
            let end = line.range.start + fragment.range.end;
            if start >= ltr_span.range.end || ltr_span.range.start >= end {
                continue;
            }
            let content = &definition.text[line.range.clone()].trim_end();
            let mut boxes = placement.range_boxes_with_direction(
                &mut s.canvas,
                content,
                line.range.start,
                std::slice::from_ref(&fragment.range),
            );
            boxes.sort_by_key(|(_, left, _, _)| *left);
            let Some((left_box, right_box)) = boxes
                .windows(2)
                .find_map(|pair| (pair[1].1 - pair[0].2 > 1).then_some((&pair[0], &pair[1])))
            else {
                continue;
            };
            let gap_x = line_rect.x + (left_box.2 + right_box.1) / 2;
            let bottom_width = fragment.edges[2].map_or(0, |edge| edge.width);
            assert!(bottom_width > 0);
            for y in row.bottom() - bottom_width..row.bottom() {
                assert!(
                    pixels[y as usize * WIDTH as usize + gap_x as usize] < 128,
                    "wrapped inline bottom border should stay continuous across word spaces"
                );
            }
            checked_space = true;
            break;
        }
        if checked_space {
            break;
        }
    }
    assert!(
        checked_space,
        "find a wrapped border fragment with a word space"
    );
}

#[test]
fn dictionary_nested_block_borders_render_cascade_and_span_child_paragraphs() {
    use crate::dictionary::article::BorderStyle;

    let mut s = Simulation::new();
    let book = s.fixture.root.join("Reading passage.txt");
    std::fs::write(
        &book,
        "At dusk the beacon marks the safe channel. A coastal reader follows the light toward the harbour entrance.",
    )
    .unwrap();
    s.app.open_path(&book).unwrap();
    let html = "<div class='outer'><p>First child.</p>\
        <div id='inner' class='inner' style='border-left:5px groove #777!important'>\
        <p>Inner child.</p></div></div>";
    write_dictionary(
        &s.fixture.root.join("dictionaries"),
        "Nested borders",
        "sametypesequence=h\n",
        &[("term", html.as_bytes())],
    );
    std::fs::write(
        s.fixture.root.join("dictionaries/Nested borders.css"),
        ".outer { border:2px dashed #666 } \
         .inner { border-width:1px 2px 3px 4px; \
                  border-style:solid dotted double ridge; \
                  border-color:#111 #222 #333 #444; \
                  border-left:1px solid #000!important } \
         #inner { border-top:4px groove #555!important }",
    )
    .unwrap();

    s.app.look_up("term").unwrap();
    let pixels = s.draw(Some("dictionary-nested-block-borders.png"));
    let definition = &s.app.definitions[0];
    let text = &definition.text;
    let article = definition.article.as_ref().unwrap();
    let inner_start = text.find("Inner child.").unwrap();
    let inner_end = inner_start + "Inner child.".len();
    let (popup, _, rows) = s.app.definition_layout();
    let view = &s.app.dictionary_navigation.view;
    let lines = view.layout.get().unwrap();
    let line_for = |word: &str| {
        let offset = text.find(word).unwrap();
        lines
            .iter()
            .find(|line| line.range.contains(&offset))
            .unwrap_or_else(|| panic!("no rendered line for {word:?}"))
    };
    let first = line_for("First child.");
    let inner = line_for("Inner child.");
    assert_eq!(first.block_borders.len(), 1);
    assert_eq!(inner.block_borders.len(), 2);
    let outer = first.block_borders[0];
    let nested_outer = inner.block_borders[0];
    assert_eq!(outer[0].unwrap().style, BorderStyle::Dashed);
    assert_eq!(outer[0].unwrap().width, 2);
    assert_eq!(outer[0].unwrap().gray, 102);
    assert_eq!(outer[3].unwrap().style, BorderStyle::Dashed);
    assert!(nested_outer[0].is_none());
    assert_eq!(nested_outer[1].unwrap().gray, 102);
    assert_eq!(nested_outer[3].unwrap().gray, 102);
    assert_eq!(inner.block_borders[0][2].unwrap().gray, 102);

    let nested = inner.block_borders[1];
    assert_eq!(nested[0].unwrap().style, BorderStyle::Groove);
    assert_eq!(nested[0].unwrap().width, 4);
    assert_eq!(nested[0].unwrap().gray, 85);
    assert_eq!(nested[1].unwrap().style, BorderStyle::Dotted);
    assert_eq!(nested[1].unwrap().width, 2);
    assert_eq!(nested[1].unwrap().gray, 34);
    assert_eq!(nested[2].unwrap().style, BorderStyle::Double);
    assert_eq!(nested[2].unwrap().width, 3);
    assert_eq!(nested[2].unwrap().gray, 51);
    assert_eq!(nested[3].unwrap().style, BorderStyle::Groove);
    assert_eq!(nested[3].unwrap().width, 5);
    assert_eq!(nested[3].unwrap().gray, 119);
    assert!(
        article
            .block_borders
            .iter()
            .any(|border| border.range == (inner_start..inner_end))
    );

    let count_gray = |gray: u8| pixels.iter().filter(|pixel| **pixel == gray).count();
    assert!(
        count_gray(102) > 12,
        "outer dashed border should be painted"
    );
    assert!(count_gray(34) > 4, "nested dotted edge should be painted");
    assert!(count_gray(51) > 10, "nested double edge should be painted");
    assert!(rows > 0);
    assert!(body(popup).w > 0);
}

#[test]
fn dictionary_outer_css_padding_shapes_ltr_and_rtl_popup_rows() {
    let mut s = Simulation::new();
    let html = "<div class='box'><p>First child.</p><p dir='rtl'>Second child.</p></div>";
    write_dictionary(
        &s.fixture.root.join("dictionaries"),
        "Padded definition",
        "sametypesequence=h\n",
        &[("term", html.as_bytes())],
    );
    fs::write(
        s.fixture.root.join("dictionaries/Padded definition.css"),
        ".box { padding:2px 3px 4px 5px; background-color:#aaa }",
    )
    .unwrap();

    s.app.look_up("term").unwrap();
    let pixels = s.draw(Some("dictionary-block-padding.png"));

    let result = &s.app.definitions[0];
    let text = &result.text;
    let article = result.article.as_ref().unwrap();
    assert_eq!(article.block_paddings.len(), 1);
    assert_eq!(article.block_paddings[0].range, 0..text.len());
    let lines = s.app.dictionary_navigation.view.layout.get().unwrap();
    let first = lines
        .iter()
        .find(|line| text[line.range.clone()].contains("First child."))
        .unwrap();
    let second = lines
        .iter()
        .find(|line| text[line.range.clone()].contains("Second child."))
        .unwrap();
    assert_eq!((first.indent, first.end_inset), (5, 3));
    assert_eq!((first.padding_top, first.padding_bottom), (2, 0));
    assert_eq!((first.padding_right, first.padding_left), (3, 5));
    assert_eq!(first.background, Some(170));
    assert_eq!((second.indent, second.end_inset), (3, 5));
    assert_eq!((second.padding_top, second.padding_bottom), (0, 4));
    assert_eq!((second.padding_right, second.padding_left), (3, 5));
    assert_eq!(second.background, Some(170));
    let popup_body = body(s.app.definition_layout().0);
    let first_row = Rect::new(popup_body.x, popup_body.y, popup_body.w, first.height);
    let text_bounds = first.bounds(first_row);
    let background_bounds = first.background_bounds(first_row);
    assert!(background_bounds.x < text_bounds.x);
    assert!(background_bounds.y < text_bounds.y);
    assert!(background_bounds.w > text_bounds.w);
    let padded_pixel = usize::try_from(background_bounds.y + 1).unwrap() * WIDTH as usize
        + usize::try_from(background_bounds.x + 1).unwrap();
    assert_eq!(pixels[padded_pixel], 170);
}

#[test]
fn dictionary_html_list_marker_labels_cover_css2_ordered_and_bullet_styles() {
    use crate::dictionary::article::Marker;

    for (marker, expected) in [
        (Marker::LowerAlpha(1), "a."),
        (Marker::LowerAlpha(27), "aa."),
        (Marker::UpperAlpha(26), "Z."),
        (Marker::DecimalLeadingZero(0), "00."),
        (Marker::DecimalLeadingZero(7), "07."),
        (Marker::DecimalLeadingZero(12), "12."),
        (Marker::LowerRoman(14), "xiv."),
        (Marker::UpperRoman(3999), "MMMCMXCIX."),
        (Marker::UpperRoman(4000), "4000."),
        (Marker::LowerGreek(1), "α."),
        (Marker::LowerGreek(17), "ρ."),
        (Marker::LowerGreek(24), "ω."),
        (Marker::LowerGreek(25), "25."),
        (Marker::Armenian(1), "Ա."),
        (Marker::Armenian(9999), "ՔՋՂԹ."),
        (Marker::Armenian(10_000), "10000."),
        (Marker::Georgian(1), "ა."),
        (Marker::Georgian(60), "ჲ."),
        (Marker::Georgian(19_999), "ჵჰშჟთ."),
        (Marker::Georgian(20_000), "20000."),
        (Marker::Bullet, "•"),
        (Marker::Circle, "◦"),
        (Marker::Square, "▪"),
    ] {
        assert_eq!(super::marker_label(marker), expected);
    }
}

#[test]
fn dictionary_html_css2_armenian_and_georgian_markers_follow_the_cascade() {
    let mut simulation = Simulation::new();
    let html = concat!(
        "<ol style='list-style-type:armenian'><li>first</li>",
        "<li value='9999'>last Armenian value</li></ol>",
        "<ol style='list-style:georgian inside'><li>first Georgian value</li>",
        "<li value='19999'>last Georgian value</li>",
        "<li value='20000'>Georgian decimal fallback</li></ol>",
    );
    write_dictionary(
        &simulation.fixture.root.join("dictionaries"),
        "CSS2 Armenian and Georgian markers",
        "sametypesequence=h\n",
        &[("term", html.as_bytes())],
    );
    simulation.app.look_up("term").unwrap();

    let rows = article_layout(
        &mut simulation.canvas,
        &simulation.app.definitions[0],
        400,
        DefinitionTypography(font_size::DEFAULT),
    );
    let markers: Vec<_> = rows.iter().filter_map(|line| line.marker).collect();
    assert_eq!(
        markers,
        [
            dictionary::article::Marker::Armenian(1),
            dictionary::article::Marker::Armenian(9999),
            dictionary::article::Marker::Georgian(1),
            dictionary::article::Marker::Georgian(19999),
            dictionary::article::Marker::Georgian(20000),
        ]
    );
}

#[test]
fn dictionary_list_marker_images_stay_attached_to_list_lines() {
    let mut simulation = Simulation::new();
    let html = "<ol style=\"list-style: url('res/marker.png') square inside\"><li>picture marker</li></ol>";
    write_dictionary(
        &simulation.fixture.root.join("dictionaries"),
        "List marker image",
        "sametypesequence=h\n",
        &[("term", html.as_bytes())],
    );
    let resources = simulation.fixture.root.join("dictionaries/res");
    std::fs::create_dir_all(&resources).unwrap();
    image::GrayImage::from_raw(3, 2, vec![0, 64, 128, 192, 224, 255])
        .unwrap()
        .save(resources.join("marker.png"))
        .unwrap();
    simulation.app.look_up("term").unwrap();

    let definition = &simulation.app.definitions[0];
    let rows = article_layout(
        &mut simulation.canvas,
        definition,
        400,
        DefinitionTypography(font_size::DEFAULT),
    );
    assert_eq!(rows[0].marker, Some(dictionary::article::Marker::Square));
    assert_eq!(rows[0].marker_image, Some(0));
    assert!(rows.iter().all(|line| line.image.is_none()));
}

#[test]
fn dictionary_html_css2_ordered_markers_follow_parent_and_item_cascade() {
    let mut simulation = Simulation::new();
    let html = concat!(
        "<ol style='list-style-type:lower-greek'><li>alpha</li>",
        "<li value='24'>omega</li><li>decimal fallback</li>",
        "<li style='list-style:decimal-leading-zero' value='7'>zero padded</li></ol>",
    );
    write_dictionary(
        &simulation.fixture.root.join("dictionaries"),
        "CSS2 ordered markers",
        "sametypesequence=h\n",
        &[("term", html.as_bytes())],
    );
    simulation.app.look_up("term").unwrap();

    let rows = article_layout(
        &mut simulation.canvas,
        &simulation.app.definitions[0],
        400,
        DefinitionTypography(font_size::DEFAULT),
    );
    let markers: Vec<_> = rows.iter().filter_map(|line| line.marker).collect();
    assert_eq!(
        markers,
        [
            dictionary::article::Marker::LowerGreek(1),
            dictionary::article::Marker::LowerGreek(24),
            dictionary::article::Marker::LowerGreek(25),
            dictionary::article::Marker::DecimalLeadingZero(7),
        ]
    );
}

#[test]
fn dictionary_html_list_style_position_places_inside_marker_on_first_line() {
    let mut simulation = Simulation::new();
    let html = concat!(
        "<ul style='list-style: inside square'><li>",
        "A marker inside the list item should share its first line with this definition.",
        "</li></ul>",
    );
    write_dictionary(
        &simulation.fixture.root.join("dictionaries"),
        "Inside marker",
        "sametypesequence=h\n",
        &[("term", html.as_bytes())],
    );
    simulation.app.look_up("term").unwrap();

    let rows = article_layout(
        &mut simulation.canvas,
        &simulation.app.definitions[0],
        400,
        DefinitionTypography(font_size::DEFAULT),
    );
    let first = rows.iter().find(|line| !line.range.is_empty()).unwrap();
    assert!(first.marker.is_some());
    assert!(first.marker_inside);
    assert_eq!(first.indent, 0);
    assert_eq!(
        first.first_indent,
        DefinitionTypography(font_size::DEFAULT).scale(MARKER_GUTTER)
    );
    let continuation = rows
        .iter()
        .find(|line| line.range.start > first.range.start && !line.range.is_empty())
        .unwrap();
    assert_eq!(continuation.indent, 0);
    assert_eq!(continuation.first_indent, 0);
}

#[test]
fn dictionary_html_outside_marker_keeps_list_gutter_on_all_lines() {
    let mut simulation = Simulation::new();
    let html = concat!(
        "<ul style='list-style-position: outside'><li>",
        "A marker outside the list item retains its dedicated gutter.",
        "</li></ul>",
    );
    write_dictionary(
        &simulation.fixture.root.join("dictionaries"),
        "Outside marker",
        "sametypesequence=h\n",
        &[("term", html.as_bytes())],
    );
    simulation.app.look_up("term").unwrap();

    let rows = article_layout(
        &mut simulation.canvas,
        &simulation.app.definitions[0],
        400,
        DefinitionTypography(font_size::DEFAULT),
    );
    let first = rows.iter().find(|line| !line.range.is_empty()).unwrap();
    assert!(first.marker.is_some());
    assert!(!first.marker_inside);
    assert_eq!(first.first_indent, 0);
    assert!(first.indent >= DefinitionTypography(font_size::DEFAULT).scale(MARKER_GUTTER));
    let continuation = rows
        .iter()
        .find(|line| line.range.start > first.range.start && !line.range.is_empty())
        .unwrap();
    assert_eq!(continuation.indent, first.indent);
}

#[test]
fn dictionary_html_list_shorthand_resets_inherited_marker_position() {
    let mut simulation = Simulation::new();
    let html = concat!(
        "<ul style='list-style-position: inside'><li style='list-style: square'>",
        "A list shorthand resets inherited inside positioning.",
        "</li></ul>",
    );
    write_dictionary(
        &simulation.fixture.root.join("dictionaries"),
        "List shorthand reset",
        "sametypesequence=h\n",
        &[("term", html.as_bytes())],
    );
    simulation.app.look_up("term").unwrap();

    let rows = article_layout(
        &mut simulation.canvas,
        &simulation.app.definitions[0],
        400,
        DefinitionTypography(font_size::DEFAULT),
    );
    let first = rows.iter().find(|line| !line.range.is_empty()).unwrap();
    assert_eq!(first.marker, Some(dictionary::article::Marker::Square));
    assert!(!first.marker_inside);
}

#[test]
fn dictionary_preformatted_blank_lines_create_reading_spacer_rows() {
    let mut s = Simulation::new();
    let html = "<pre>first line\n\nsecond line</pre>";
    write_dictionary(
        &s.fixture.root.join("dictionaries"),
        "Preformatted",
        "sametypesequence=h\n",
        &[("term", html.as_bytes())],
    );
    s.app.look_up("term").unwrap();

    let result = &s.app.definitions[0];
    let blank_line = result.text.find("\n\n").unwrap() + 1;
    let rows = article_layout(
        &mut s.canvas,
        result,
        400,
        DefinitionTypography(font_size::DEFAULT),
    );
    let spacer = rows
        .iter()
        .find(|line| line.range.start == blank_line && line.range.is_empty())
        .unwrap();
    assert!(spacer.height > 0);
    assert!(spacer.image.is_none());
}

pub(super) struct Simulation {
    pub(super) fixture: Fixture,
    pub(super) app: Reader,
    pub(super) canvas: Canvas,
}

impl Simulation {
    pub(super) fn new() -> Self {
        let fixture = Fixture::new();
        let dictionaries = fixture.root.join("dictionaries");
        fs::create_dir(&dictionaries).unwrap();
        let long = [
            "A definite article identifies a particular person, place, or thing. A sailor might say the beacon when both speakers know which light marks the harbour.",
            "Before a name, it can distinguish the vessel from another boat. Before a place, it often points to a familiar landmark.",
            "In a field notebook the article directs attention to an object already observed. Compare a light on the water with the light on the water.",
            "When a new noun enters the account, an indefinite article often introduces it. Later occurrences usually use its definite counterpart.",
            "At the edge of the inlet, a pilot may record the entrance, the chain and the bell. Each has a particular position on the local chart.",
            "Some geographical names have a customary article. In other names the article belongs only to a longer description.",
            "In a narrow channel the local term for a mark may be shared between crews who have never met. Their charts establish the same reference.",
            "This use also appears in comparisons. The brighter of two lights can be picked out before either tower is visible on shore.",
            "At dusk the beacon gives three short flashes. The last flash is followed by a pause before the sequence repeats.",
        ].join("\n");
        write_dictionary(
            &dictionaries,
            "Coastal vocabulary",
            "sametypesequence=m\n",
            &[
                ("PDF", b"A page format that preserves a fixed layout."),
                ("The", b"A definite article in an English place name."),
                (
                    "beacon",
                    b"A fixed light or marker that helps a navigator find a route.",
                ),
            ],
        );
        write_dictionary(
            &dictionaries,
            "Field glossary",
            "sametypesequence=m\n",
            &[
                ("The", long.as_bytes()),
                ("The", b"Another use: part of a comparative expression."),
                ("beacon", b"A light built to be seen from the sea."),
            ],
        );
        let font = crate::test_fixture("fonts/NotoSans-Regular.ttf");
        let mut app = Reader::open(&fixture.root, &fixture.state, vec![font.clone()]).unwrap();
        app.controls.dictionary_on_single_word = Some(false);
        let canvas = Canvas::new(WIDTH, HEIGHT, &[font.to_string_lossy().into_owned()]).unwrap();
        Self {
            fixture,
            app,
            canvas,
        }
    }

    pub(super) fn draw(&mut self, name: Option<&str>) -> Vec<u8> {
        self.draw_in_theme(name, false)
    }

    fn draw_in_theme(&mut self, name: Option<&str>, dark: bool) -> Vec<u8> {
        let pixels = primitive_app::frame(&self.app, &mut self.canvas, dark);
        if let Some((dir, name)) = std::env::var_os("READER_DICTIONARY_CAPTURE_DIR").zip(name) {
            primitive_app::write_png(&Path::new(&dir).join(name), WIDTH, HEIGHT, &pixels).unwrap();
        }
        pixels
    }

    pub(super) fn tap(&mut self, rect: Rect) {
        assert_eq!(
            self.app.input(Input::Tap(
                (rect.x + rect.w / 2) as f32,
                (rect.y + rect.h / 2) as f32
            )),
            Change::Partial
        );
    }

    fn hold_definition_word(&mut self, word: &str) {
        let view = &self.app.dictionary_navigation.view;
        let (popup, _, rows) = self.app.definition_layout();
        let body = body(popup);
        let text = &self.app.definitions[self.app.list_page].text;
        let (row, left, right) = view
            .layout
            .get()
            .unwrap()
            .iter()
            .skip(view.line)
            .take(rows)
            .enumerate()
            .find_map(|(row, line)| {
                line.words
                    .get()
                    .into_iter()
                    .flatten()
                    .find(|(bytes, _, _)| &text[bytes.clone()] == word)
                    .map(|(_, left, right)| {
                        (row, left + line.bounds(body).x, right + line.bounds(body).x)
                    })
            })
            .unwrap();
        let line = self.app.definition_typography().line();
        assert_eq!(
            self.app.input(Input::LongTap(
                ((left + right) / 2) as f32,
                (body.y + row as i32 * line + line / 2) as f32
            )),
            Change::Partial
        );
        assert_eq!(self.app.definition_word, word);
    }

    fn tap_keyboard_key(&mut self, key: primitive_ui::Key, action: &str) {
        let rect = Layout::new(WIDTH, HEIGHT, 4, 5)
            .keyboard_keys_with(self.app.editor.layer, action)
            .into_iter()
            .find(|(candidate, _)| candidate.key == key)
            .unwrap()
            .1;
        self.tap(rect);
    }

    fn tap_keyboard_character(&mut self, character: char, action: &str) {
        let rect = Layout::new(WIDTH, HEIGHT, 4, 5)
            .keyboard_keys_with(self.app.editor.layer, action)
            .into_iter()
            .find(|(key, _)| key.label.eq_ignore_ascii_case(&character.to_string()))
            .unwrap()
            .1;
        self.tap(rect);
    }

    pub(super) fn open_epub_selection(&mut self) {
        self.app.open_path(&self.fixture.book).unwrap();
        let reading = &self.app.active.as_ref().unwrap().reading;
        self.app
            .follow(Book::resolve_link(&reading.probe.chapter, "dusk.xhtml#door").unwrap())
            .unwrap();
        let reading = &self.app.active.as_ref().unwrap().reading;
        let mut start = reading.probe.fragment("door").unwrap();
        start.offset += "At dusk ".len();
        let mut end = start.clone();
        end.offset += 3;
        let selected = reading.probe.select_range(&start, &end).unwrap();
        let point = reading.highlight_rects(&selected)[0];
        self.app.input(Input::LongTap(
            (point.x + point.width / 2) as f32,
            (point.y + point.height / 2) as f32,
        ));
        assert_eq!(self.app.selection.as_ref().unwrap().text, "the");
    }

    fn back(&mut self) {
        self.tap(self.app.definition_layout().1);
    }

    fn hold_back(&mut self) {
        assert_eq!(self.hold(self.app.definition_layout().1), Change::Partial);
    }

    fn hold(&mut self, rect: Rect) -> Change {
        self.app.input(Input::LongTap(
            (rect.x + rect.w / 2) as f32,
            (rect.y + rect.h / 2) as f32,
        ))
    }
}

#[test]
fn dictionary_header_separates_the_source_headword_and_result_count() {
    let mut s = Simulation::new();
    s.open_epub_selection();
    let origin = s.app.current_history_location();
    s.tap(s.app.selection_button(SelectionAction::Dictionary));
    assert_eq!(s.app.definitions.len(), 3);
    assert_ne!(s.app.definitions[0].source, s.app.definitions[1].source);
    assert_eq!(s.app.definitions[1].source, s.app.definitions[2].source);
    assert_eq!(s.app.definitions[1].word, s.app.definitions[2].word);

    let header = |pixels: &[u8], popup: Rect| {
        let metadata = definition_metadata_bounds(popup);
        let read = |left: i32, top: i32, width: i32, height: i32| -> Vec<u8> {
            (top..top + height)
                .flat_map(|y| {
                    let at = y as usize * WIDTH as usize + left as usize;
                    pixels[at..at + width as usize].iter().copied()
                })
                .collect()
        };
        (
            read(popup.x + 84, popup.y + 18, 312, 58),
            read(metadata.x, metadata.y, 240, metadata.h),
            read(metadata.right() - 82, metadata.y, 82, metadata.h),
        )
    };

    let first = header(&s.draw(None), s.app.definition_layout().0);
    s.tap(definition_actions(s.app.definition_layout().0)[2]);
    let second = header(
        &s.draw(Some("dictionary-result-header.png")),
        s.app.definition_layout().0,
    );
    assert_ne!(
        first.0, second.0,
        "changing the source updates its own title"
    );
    assert_ne!(first.2, second.2, "changing the result updates the count");
    assert!(
        second.1.iter().any(|&gray| gray < 96),
        "the headword is visible"
    );
    assert_eq!(s.app.finish_find("light"), Change::Partial);
    let finding = header(&s.draw(None), s.app.definition_layout().0);
    assert_eq!(
        second, finding,
        "the result heading survives definition Find"
    );
    s.back();
    assert_eq!(s.app.list_page, 1);
    assert!(s.app.dictionary_navigation.view.find.is_none());

    s.tap(definition_actions(s.app.definition_layout().0)[2]);
    let third = header(&s.draw(None), s.app.definition_layout().0);
    assert!(third.1.iter().any(|&gray| gray < 96));
    assert_ne!(
        second.2, third.2,
        "same-source senses have different result counts"
    );
    s.tap(definition_actions(s.app.definition_layout().0)[1]);
    assert!(s.app.definition_expanded);
    s.back();
    assert_eq!(s.app.screen, Screen::Book);
    assert_eq!(s.app.current_history_location(), origin);
}

#[test]
fn dictionary_popup_quick_delete_confirms_and_preserves_the_reading_location() {
    let mut s = Simulation::new();
    s.open_epub_selection();
    s.tap(s.app.selection_button(SelectionAction::Dictionary));
    let word = s.app.definition_word.clone();
    let position = s.app.current_history_location();
    let save = definition_vocabulary(s.app.definition_layout().0);

    s.tap(save);
    assert!(s.app.lookup_history.vocabulary.contains(&word));
    assert!(s.app.lookup_history.review.words.contains_key(&word));
    let added = s.draw(None);

    s.tap(save);
    let confirmation = s.draw(None);
    assert_ne!(
        added, confirmation,
        "the popup reflects the remove confirmation"
    );
    assert_eq!(
        s.app.vocabulary_dialog_input(Input::Tap(800.0, 980.0)),
        Some(Change::Partial)
    );
    assert!(!s.app.lookup_history.vocabulary.contains(&word));
    assert!(!s.app.lookup_history.review.words.contains_key(&word));
    assert_eq!(s.app.current_history_location(), position);
    assert_eq!(s.app.screen, Screen::Definition);
}

#[test]
fn dictionary_result_holds_jump_to_the_edges_and_keep_the_armed_highlight() {
    use crate::app::selection_viewport_tests::{adopt, capture, press};
    use crate::session::ReadingViewport;

    let mut s = Simulation::new();
    s.open_epub_selection();
    let source = s.app.current_history_location();
    let selection = s.app.selection.clone();
    s.tap(s.app.selection_button(SelectionAction::Dictionary));
    assert_eq!(s.app.definitions.len(), 3);
    let popup = s.app.definition_layout().0;
    s.tap(action_row(popup)[4]);
    assert_eq!(s.hold(definition_actions(popup)[0]), Change::None);
    s.tap(definition_actions(popup)[2]);
    assert_eq!(s.app.list_page, 1);
    assert!(s.app.dictionary_navigation.view.save_highlight);
    s.draw(None);
    assert_eq!(s.app.scroll_definition(1, false), Change::Partial);
    assert!(s.app.dictionary_navigation.view.line > 0);

    let mut wide = adopt(&mut s.app, ReadingViewport::LANDSCAPE, 2);
    let popup = s.app.definition_layout().0;
    let [_, _, next] = definition_actions(popup);
    press(&s.app, &mut wide, next, false);
    assert_eq!(s.hold(next), Change::Partial);
    assert_eq!(s.app.list_page, 2);
    assert_eq!(s.app.dictionary_navigation.view.line, 0);
    assert!(s.app.dictionary_navigation.view.save_highlight);
    capture(
        &s.app,
        &mut wide,
        "landscape-dictionary-last-result.png",
        false,
    );
    let popup = s.app.definition_layout().0;
    let [previous, _, next] = definition_actions(popup);
    assert_eq!(s.hold(next), Change::None);
    assert_eq!(s.hold(previous), Change::Partial);
    assert_eq!(s.app.list_page, 0);

    let popup = s.app.definition_layout().0;
    s.tap(definition_results_button(popup));
    s.tap(definition_result_row(s.app.definition_layout().0, 1));
    primitive_app::frame(&s.app, &mut wide, false);
    assert_eq!(s.app.finish_find("light"), Change::Partial);
    let index = s
        .app
        .dictionary_navigation
        .view
        .find
        .as_ref()
        .unwrap()
        .index;
    assert_eq!(
        s.hold(definition_actions(s.app.definition_layout().0)[2]),
        Change::None
    );
    assert_eq!(s.app.list_page, 1);
    assert_eq!(
        s.app
            .dictionary_navigation
            .view
            .find
            .as_ref()
            .unwrap()
            .index,
        index
    );
    assert_eq!(s.app.current_history_location(), source);
    assert_eq!(s.app.selection, selection);

    s.back();
    assert_eq!(s.app.screen, Screen::Definition);
    assert_eq!(s.app.list_page, 1);
    assert!(s.app.dictionary_navigation.view.find.is_none());
    assert!(s.app.dictionary_navigation.view.save_highlight);
    s.back();
    let id = s.app.active.as_ref().unwrap().id;
    let highlights = &s.app.library.state(id).unwrap().highlights;
    assert_eq!(highlights.len(), 1);
    assert_eq!(highlights[0].selection.text, "the");
    assert_eq!(s.app.current_history_location(), source);
}

#[test]
fn dictionary_hold_close_returns_from_nested_epub_results_to_the_same_passage() {
    let mut s = Simulation::new();
    s.open_epub_selection();
    let original = s.app.selection.clone();
    let location = s.app.current_history_location();
    let passage = s.draw(None);
    s.tap(s.app.selection_button(SelectionAction::Dictionary));
    s.tap(definition_results_button(s.app.definition_layout().0));
    s.tap(definition_result_row(s.app.definition_layout().0, 1));
    s.draw(None);
    s.hold_definition_word("beacon");
    assert_eq!(s.app.dictionary_navigation.trail.len(), 1);
    s.back();
    assert_eq!(s.app.screen, Screen::Definition);
    assert_eq!(s.app.list_page, 1);
    assert_eq!(s.app.definition_word, "the");

    s.draw(None);
    s.hold_definition_word("beacon");
    s.draw(None);
    assert_eq!(s.app.finish_find("light"), Change::Partial);
    s.draw(Some("dictionary-close-stack.png"));
    s.tap(definition_results_button(s.app.definition_layout().0));
    assert!(s.app.dictionary_navigation.view.results.active.is_some());
    s.hold_back();
    assert_eq!(s.app.screen, Screen::Book);
    assert!(s.app.dictionary_navigation.trail.is_empty());
    assert!(s.app.dictionary_navigation.view.find.is_none());
    assert!(s.app.dictionary_navigation.view.results.active.is_none());
    assert_eq!(s.app.current_history_location(), location);
    assert_eq!(s.app.selection, original);
    assert_eq!(s.draw(None), passage);
}

#[test]
fn dictionary_hold_close_saves_the_armed_pdf_passage_once_across_nested_results() {
    let mut s = Simulation::new();
    let path = s.fixture.root.join("Nested definitions.pdf");
    fs::write(&path, crate::fixed::tests::document()).unwrap();
    s.app.open_path(&path).unwrap();
    let reading = &s.app.fixed.as_ref().unwrap().reading;
    let words = reading.page_text(0).unwrap();
    let (size, viewport) = reading.page_viewport().unwrap();
    let point = words.words[0]
        .bounds
        .in_viewport(size, viewport)
        .unwrap()
        .center();
    s.app.input(Input::LongTap(point.x as f32, point.y as f32));
    let selected = s.app.pdf_selection.as_ref().unwrap().highlight().clone();
    let book_id = s.app.fixed.as_ref().unwrap().id;
    let origin = s.app.current_history_location();
    s.tap(s.app.selection_button(SelectionAction::Dictionary));
    s.tap(action_row(s.app.definition_layout().0)[4]);
    s.draw(None);
    s.hold_definition_word("format");
    s.tap(action_row(s.app.definition_layout().0)[4]);
    assert!(s.app.dictionary_navigation.view.save_highlight);
    assert!(s.app.dictionary_navigation.trail[0].view.save_highlight);
    s.hold_back();
    assert_eq!(s.app.screen, Screen::Fixed);
    assert_eq!(s.app.current_history_location(), origin);
    assert!(s.app.pdf_selection.is_none());
    assert!(s.app.spelling_lookup.is_none());
    let saved = &s.app.library.state(book_id).unwrap().pdf_highlights;
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].text, selected.text);
    assert_eq!(saved[0].bounds, selected.bounds);
}

#[test]
fn dictionary_hold_close_returns_to_the_original_lookup_editor() {
    let mut s = Simulation::new();
    s.app.show(Screen::DictionaryEntry);
    s.app.editor.text = "The".chars().collect();
    s.app.editor.caret = 1;
    let editor = s.app.editor.clone();
    s.tap_keyboard_key(primitive_ui::Key::Go, "Look up");
    s.app.look_up("beacon").unwrap();
    s.hold_back();
    assert_eq!(s.app.screen, Screen::DictionaryEntry);
    assert_eq!(s.app.editor, editor);
}

#[test]
fn dictionary_popup_defaults_are_saved_and_restore_nested_large_windows() {
    let mut s = Simulation::new();
    fs::write(
        &s.app.dictionary_preference,
        br#"{"order":[],"disable_word_forms":false}"#,
    )
    .unwrap();
    let open = |s: &Simulation| {
        let font = crate::test_fixture("fonts/NotoSans-Regular.ttf");
        let mut reader = Reader::open(&s.fixture.root, &s.fixture.state, vec![font]).unwrap();
        reader.controls.dictionary_on_single_word = Some(false);
        reader
    };
    s.app = open(&s);
    assert!(!s.app.dictionary_settings.large_window);
    assert!(s.app.dictionary_settings.justify_text);

    s.open_epub_selection();
    let original = s.app.selection.clone();
    let location = s.app.current_history_location();
    s.tap(s.app.selection_button(SelectionAction::Dictionary));
    let compact = s.app.definition_layout().0;
    s.tap(definition_results_button(compact));
    s.tap(definition_result_row(s.app.definition_layout().0, 1));
    let compact = s.app.definition_layout().0;
    assert!(s.app.definition_over_book());
    assert_eq!(
        compact,
        definition_bounds(
            compact.h,
            s.app.selection_bounds(),
            s.app.reading_viewport()
        )
    );
    s.draw(Some("dictionary-justify-text.png"));
    let lines = s.app.dictionary_navigation.view.layout.get().unwrap();
    let first = lines[0].placed.get().unwrap();
    assert!(first.justified);
    let end = first.runs.last().unwrap();
    assert_eq!(end.x + end.width, body(compact).w);
    s.hold_definition_word("article");
    s.back();
    assert_eq!(s.app.list_page, 1);
    s.back();
    assert_eq!(s.app.current_history_location(), location);
    assert_eq!(s.app.selection, original);

    s.app.activate(Action::ShowDictionaries).unwrap();
    let rows = s.app.items();
    assert_eq!(rows[0].title, "Large window");
    assert_eq!(rows[0].detail.as_deref(), Some("Off"));
    assert_eq!(rows[1].title, "Justify text");
    assert_eq!(rows[1].detail.as_deref(), Some("On"));
    for row in 0..2 {
        s.tap(Rect::new(
            LIST_X,
            LIST_Y + row * ROW_HEIGHT,
            100,
            ROW_HEIGHT,
        ));
    }
    assert!(s.app.dictionary_settings.large_window);
    assert!(!s.app.dictionary_settings.justify_text);
    s.draw(Some("dictionary-popup-settings.png"));

    s.app = open(&s);
    assert!(s.app.dictionary_settings.large_window);
    assert!(!s.app.dictionary_settings.justify_text);
    s.open_epub_selection();
    let original = s.app.selection.clone();
    let initial = s.draw(None);
    s.tap(s.app.selection_button(SelectionAction::Dictionary));
    let large = s.app.definition_layout().0;
    assert!(!s.app.definition_over_book());
    assert_eq!(large.w, compact.w);
    assert!(large.h > compact.h * 2);
    s.tap(definition_results_button(large));
    s.tap(definition_result_row(s.app.definition_layout().0, 1));
    s.draw_in_theme(Some("dictionary-large-window.png"), true);
    let lines = s.app.dictionary_navigation.view.layout.get().unwrap();
    let first = lines[0].placed.get().unwrap();
    assert!(!first.justified);
    assert!(first.runs[0].width < body(large).w);
    s.hold_definition_word("beacon");
    assert!(s.app.definition_expanded);
    s.back();
    assert!(s.app.definition_expanded);
    assert_eq!(s.app.list_page, 1);
    s.back();
    assert_eq!(s.app.screen, Screen::Book);
    assert_eq!(s.app.current_history_location(), location);
    assert_eq!(s.app.selection, original);
    assert_eq!(s.draw(None), initial);
}

#[test]
fn dictionary_font_size_steps_and_persists_only_when_applied() {
    use crate::app::selection_viewport_tests::{adopt, capture, tap};
    use crate::app::tests::tap_contents_item;
    use crate::session::ReadingViewport;
    let mut s = Simulation::new();
    s.app.activate(Action::ShowDictionaries).unwrap();
    tap_contents_item(&mut s.app, "Dictionary font size");
    assert_eq!(s.app.dictionary_navigation.font_size_draft, Some(20));
    s.tap(font_size::INCREASE);
    assert_eq!(s.app.dictionary_navigation.font_size_draft, Some(21));
    assert_eq!(s.hold(font_size::INCREASE), Change::Partial);
    assert_eq!(s.app.dictionary_navigation.font_size_draft, Some(25));
    s.draw(Some("dictionary-font-size-editor.png"));
    assert_eq!(s.app.dictionary_settings.definition_font_size, 20);
    s.tap(font_size::CANCEL);
    assert!(s.app.dictionary_navigation.font_size_draft.is_none());
    assert_eq!(s.app.dictionary_settings.definition_font_size, 20);

    tap_contents_item(&mut s.app, "Dictionary font size");
    for _ in 0..3 {
        assert_eq!(s.hold(font_size::INCREASE), Change::Partial);
    }
    assert_eq!(s.hold(font_size::INCREASE), Change::None);
    assert_eq!(s.app.dictionary_navigation.font_size_draft, Some(32));
    let mut landscape = adopt(&mut s.app, ReadingViewport::LANDSCAPE, 1);
    capture(
        &s.app,
        &mut landscape,
        "landscape-dictionary-font-size-editor.png",
        true,
    );
    let at = s.app.navigation_layout().centered(font_size::APPLY);
    tap(&mut s.app, at);
    assert_eq!(s.app.dictionary_settings.definition_font_size, 32);
    let stored = fs::read(&s.app.dictionary_preference).unwrap();
    assert_eq!(
        SourcePreferences::backup_value(&stored).unwrap()["definition_font_size"],
        32
    );

    let font = crate::test_fixture("fonts/NotoSans-Regular.ttf");
    s.app = Reader::open(&s.fixture.root, &s.fixture.state, vec![font]).unwrap();
    assert_eq!(s.app.dictionary_settings.definition_font_size, 32);
    s.app.activate(Action::ShowDictionaries).unwrap();
    tap_contents_item(&mut s.app, "Dictionary font size");
    s.tap(font_size::RESET);
    assert_eq!(s.app.dictionary_navigation.font_size_draft, Some(20));
    assert_eq!(s.app.input(Input::PageBack), Change::Partial);
    assert_eq!(s.app.dictionary_settings.definition_font_size, 32);
    tap_contents_item(&mut s.app, "Dictionary font size");
    s.tap(font_size::RESET);
    s.tap(font_size::APPLY);
    assert_eq!(s.app.dictionary_settings.definition_font_size, 20);
    let value =
        SourcePreferences::backup_value(&fs::read(&s.app.dictionary_preference).unwrap()).unwrap();
    assert!(value.get("definition_font_size").is_none());
    assert!(SourcePreferences::backup_value(br#"{"definition_font_size":33}"#).is_err());
}

#[test]
fn dictionary_font_size_keeps_wrapped_lookup_targets_and_source_passage() {
    use crate::app::tests::tap_contents_item;
    let mut s = Simulation::new();
    let open_long_definition = |s: &mut Simulation| {
        s.open_epub_selection();
        let saved = (s.app.current_history_location(), s.app.selection.clone());
        s.tap(s.app.selection_button(SelectionAction::Dictionary));
        s.tap(definition_results_button(s.app.definition_layout().0));
        s.tap(definition_result_row(s.app.definition_layout().0, 1));
        saved
    };
    let counts = |s: &Simulation| {
        let layout = s.app.dictionary_navigation.view.layout.get().unwrap();
        let font = layout[0].placed.get().unwrap().font;
        (layout.len(), font)
    };
    let saved = open_long_definition(&mut s);
    s.draw(None);
    let (default_lines, default_size) = counts(&s);
    // KOReader's default dictionary size 20, scaled for the Oasis short edge.
    assert_eq!(default_size, 43);
    s.back();

    s.app.activate(Action::ShowDictionaries).unwrap();
    tap_contents_item(&mut s.app, "Dictionary font size");
    for _ in 0..3 {
        assert_eq!(s.hold(font_size::INCREASE), Change::Partial);
    }
    s.tap(font_size::APPLY);
    assert_eq!(open_long_definition(&mut s), saved);
    let frame = s.draw(Some("dictionary-font-size-large.png"));
    let (large_lines, large_size) = counts(&s);
    assert!(large_lines > default_lines);
    // Size 32 scales the 43 px default: (43 * 32 + 10) / 20.
    assert_eq!(large_size, 69);
    s.hold_definition_word("beacon");
    s.back();
    assert_eq!(s.draw(None), frame);
    s.back();
    assert_eq!(s.app.current_history_location(), saved.0);
    assert_eq!(s.app.selection, saved.1);

    s.app.activate(Action::ShowDictionaries).unwrap();
    tap_contents_item(&mut s.app, "Dictionary font size");
    for _ in 0..6 {
        assert_eq!(s.hold(font_size::DECREASE), Change::Partial);
    }
    assert_eq!(s.hold(font_size::DECREASE), Change::None);
    s.tap(font_size::APPLY);
    assert_eq!(open_long_definition(&mut s), saved);
    s.draw(Some("dictionary-font-size-small.png"));
    let (small_lines, small_size) = counts(&s);
    assert!(small_lines < default_lines);
    // Size 8: (43 * 8 + 10) / 20.
    assert_eq!(small_size, 17);
    s.back();
    assert_eq!(s.app.selection, saved.1);
}

#[test]
fn dictionary_font_size_reserves_space_for_four_digit_senses() {
    let mut s = Simulation::new();
    write_dictionary(
        &s.fixture.root.join("dictionaries"),
        "Numbered senses",
        "sametypesequence=h\n",
        &[(
            "bell",
            b"<ol start='9999'><li>A bronze signal.</li></ol><ol dir='rtl' start='9999'><li>Example.</li></ol>",
        )],
    );
    for value in [8, 20, 32] {
        s.app.dictionary_settings.definition_font_size = value;
        s.app.look_up("bell").unwrap();
        s.draw(None);
        let typography = s.app.definition_typography();
        let lines = s.app.dictionary_navigation.view.layout.get().unwrap();
        let mut markers = 0;
        for line in lines {
            if matches!(line.marker, Some(dictionary::article::Marker::Number(9999))) {
                let width = line.indent.min(typography.scale(MARKER_GUTTER)) - typography.scale(14);
                let marker_size =
                    marker_font_size(&mut s.canvas, "9999.", width, typography.font());
                assert!(s.canvas.measure("9999.", marker_size) <= width);
                markers += 1;
            }
        }
        assert_eq!(markers, 2);
        s.back();
    }
}

#[test]
fn dictionary_justification_respects_paragraphs_and_maps_mixed_direction_words() {
    let mut s = Simulation::new();
    let text = "A harbour has sheltered water.\nOne more line.\n\nFinally.";
    let lines = layout(
        &mut s.canvas,
        text,
        390,
        DefinitionTypography(font_size::DEFAULT),
    );
    assert!(lines[0].soft_wrap);
    assert!(lines[1..].iter().any(|line| !line.soft_wrap));
    for line in &lines {
        if text[line.range.clone()].ends_with('\n') || line.range.end == text.len() {
            assert!(!line.soft_wrap);
        }
    }

    let text = "Coast في الميناء now";
    let result = PlacedLine::new(&mut s.canvas, text, 480, true, None, FONT_SIZE);
    assert!(result.justified);
    let hits: Vec<_> = crate::selection::word_ranges(text).collect();
    let boxes = result.range_boxes(&mut s.canvas, text, 0, &hits);
    let visual: Vec<_> = boxes
        .iter()
        .map(|(bytes, _, _)| &text[bytes.clone()])
        .collect();
    assert_eq!(visual, ["Coast", "الميناء", "في", "now"]);
    assert!(boxes.windows(2).all(|pair| pair[0].2 < pair[1].1));
    assert_eq!(boxes.last().unwrap().2, 480);
    assert!(
        !PlacedLine::new(&mut s.canvas, "one\u{00a0}unit", 480, true, None, FONT_SIZE).justified
    );
    assert!(
        !PlacedLine::new(&mut s.canvas, "  Indented text", 480, true, None, FONT_SIZE).justified
    );
    assert!(!PlacedLine::new(&mut s.canvas, text, 40, true, None, FONT_SIZE).justified);
}

#[test]
fn dictionary_text_align_last_matches_crengine_single_and_wrapped_line_rules() {
    use dictionary::article::Alignment;

    const ARTICLE_WIDTH: i32 = 240;

    fn place_line(canvas: &mut Canvas, text: &str, line: &TextLine, width: i32) -> PlacedLine {
        let content = text[line.range.clone()].trim_end();
        let width = width - line.indent - line.end_inset;
        let justify = line.alignment == Some(dictionary::article::Alignment::Justify);
        let mut placed = PlacedLine::with_inline_styles(
            canvas,
            content,
            width,
            justify,
            line.rtl,
            line.font_size,
            line.bold,
            &line.inline_weights,
            line.italic,
            &line.inline_italics,
            &line.inline_font_scales,
            line.css_font_scale,
            &line.inline_borders,
        );
        if let Some(alignment) = line.alignment {
            placed.align(width, alignment);
        }
        placed
    }

    fn assert_alignment(placed: &PlacedLine, width: i32, alignment: Alignment, text: &str) {
        let left = placed.runs.iter().map(|run| run.x).min().unwrap();
        let right = placed
            .runs
            .iter()
            .map(|run| run.x + run.width)
            .max()
            .unwrap();
        match alignment {
            Alignment::Left => assert!(left.abs() <= 2),
            Alignment::Right => assert!((right - width).abs() <= 2),
            Alignment::Center => assert!((left - (width - right)).abs() <= 2),
            Alignment::Justify if text.split_whitespace().count() > 1 => {
                assert!(placed.justified, "line was not justified: {text:?}")
            }
            Alignment::Justify => assert!(
                left.abs() <= 2,
                "single-word justified line should stay at the inline start: {text:?}"
            ),
            Alignment::Start | Alignment::End => unreachable!("logical alignment is resolved"),
        }
    }

    let mut s = Simulation::new();
    let flow = "A harbour beacon guides vessels safely through the narrow inlet while the tide changes and the coastal chart describes every marker along the channel. At port.";
    let html = format!(
        "<p style='text-align:center;text-align-last:-cr-left-if-not-first'>{flow}</p>\
         <p style='text-align:center;text-align-last:-cr-right-if-not-first'>{flow}</p>\
         <p style='text-align:left;text-align-last:-cr-center-if-not-first'>{flow}</p>\
         <p style='text-align:left;text-align-last:-cr-justify-if-not-first'>{flow}</p>\
         <p dir='rtl' style='text-align:center;text-align-last:-cr-start-if-not-first'>{flow}</p>\
         <p dir='rtl' style='text-align:center;text-align-last:-cr-end-if-not-first'>{flow}</p>\
         <p style='text-align:center;text-align-last:-cr-right-if-not-first'>One line.</p>\
         <p style='text-align:left;text-align-last:right'>Standard.</p>\
         <p style='text-align:justify;text-align-last:auto'>Auto.</p>\
         <p style='text-align:justify;text-align-last:-cr-right-if-not-first'>Single line.</p>\
         <p style='text-align:left;text-align-last:justify'>Two words.</p>"
    );
    write_dictionary(
        &s.fixture.root.join("dictionaries"),
        "Text align last layout",
        "sametypesequence=h\n",
        &[("term", html.as_bytes())],
    );
    s.app.look_up("term").unwrap();
    s.draw(Some("dictionary-text-align-last.png"));

    let definition = &s.app.definitions[0];
    let article = definition.article.as_ref().unwrap();
    assert_eq!(article.paragraphs.len(), 11);
    let rows = article_layout(
        &mut s.canvas,
        definition,
        ARTICLE_WIDTH,
        DefinitionTypography(font_size::DEFAULT),
    );

    for (paragraph, (first, last)) in article.paragraphs.iter().zip([
        (Alignment::Center, Alignment::Left),
        (Alignment::Center, Alignment::Right),
        (Alignment::Left, Alignment::Center),
        (Alignment::Left, Alignment::Justify),
        (Alignment::Center, Alignment::Right),
        (Alignment::Center, Alignment::Left),
    ]) {
        let paragraph_rows = rows
            .iter()
            .filter(|line| {
                line.range.start >= paragraph.range.start && line.range.start < paragraph.range.end
            })
            .collect::<Vec<_>>();
        assert!(paragraph_rows.len() > 1);
        assert_eq!(paragraph_rows.first().unwrap().alignment, Some(first));
        let last_row = paragraph_rows.last().unwrap();
        assert_eq!(last_row.alignment, Some(last));
        let content_width = ARTICLE_WIDTH - last_row.indent - last_row.end_inset;
        let placed = place_line(&mut s.canvas, &definition.text, last_row, ARTICLE_WIDTH);
        assert_alignment(
            &placed,
            content_width,
            last,
            &definition.text[last_row.range.clone()],
        );
    }

    for (paragraph, expected) in article.paragraphs.iter().skip(6).zip([
        Alignment::Center,
        Alignment::Right,
        Alignment::Left,
        Alignment::Justify,
        Alignment::Justify,
    ]) {
        let paragraph_rows = rows
            .iter()
            .filter(|line| {
                line.range.start >= paragraph.range.start && line.range.start < paragraph.range.end
            })
            .collect::<Vec<_>>();
        assert_eq!(
            paragraph_rows.len(),
            1,
            "paragraph {:?} mapped to rows {:?}",
            &definition.text[paragraph.range.clone()],
            paragraph_rows
                .iter()
                .map(|line| (
                    line.range.clone(),
                    definition.text[line.range.clone()].to_owned()
                ))
                .collect::<Vec<_>>()
        );
        assert_eq!(paragraph_rows[0].alignment, Some(expected));
        let line = paragraph_rows[0];
        let content_width = ARTICLE_WIDTH - line.indent - line.end_inset;
        let placed = place_line(&mut s.canvas, &definition.text, line, ARTICLE_WIDTH);
        assert_alignment(
            &placed,
            content_width,
            expected,
            &definition.text[line.range.clone()],
        );
    }
}

#[test]
fn dictionary_css_text_indent_only_moves_a_block_first_visual_line() {
    let mut s = Simulation::new();
    let article = "<div><p class='indented'>A long nautical definition follows the pilot from the outer harbour past the beacon and toward the channel entrance, describing each marker in enough detail to wrap onto a second visual row.<br>The next explicit line belongs to the same paragraph and must return to the normal text edge.</p></div>";
    write_dictionary(
        &s.fixture.root.join("dictionaries"),
        "Indented definition",
        "sametypesequence=h\n",
        &[("The", article.as_bytes())],
    );
    std::fs::write(
        s.fixture.root.join("dictionaries/Indented definition.css"),
        ".indented { text-indent: 1em }",
    )
    .unwrap();

    s.open_epub_selection();
    s.tap(s.app.selection_button(SelectionAction::Dictionary));
    let index = s
        .app
        .definitions
        .iter()
        .position(|entry| entry.dictionary == "Indented definition")
        .unwrap();
    s.tap(definition_results_button(s.app.definition_layout().0));
    s.tap(definition_result_row(s.app.definition_layout().0, index));
    s.draw(None);

    let result = &s.app.definitions[index];
    let article = result.article.as_ref().unwrap();
    assert!(article.paragraphs.len() >= 2);
    assert_eq!(
        article.paragraphs[0].text_indent,
        Some(dictionary::article::TextIndent::Em(100))
    );
    assert_eq!(article.paragraphs[1].text_indent, None);

    let lines = s.app.dictionary_navigation.view.layout.get().unwrap();
    let first = lines
        .iter()
        .find(|line| line.range.start == article.paragraphs[0].range.start)
        .unwrap();
    assert!(first.first_indent > 0);
    let wrapped = lines
        .iter()
        .find(|line| line.range.start == first.range.end)
        .unwrap();
    assert_eq!(wrapped.first_indent, 0);
}

#[test]
fn dictionary_css_bold_blocks_wrap_and_draw_with_the_bold_face() {
    let mut s = Simulation::new();
    let article = "<p class='weight'>A bold dictionary passage with enough text to wrap across several visual rows and keep the heavier face on every row.</p><p>The regular passage keeps the ordinary face.</p>";
    write_dictionary(
        &s.fixture.root.join("dictionaries"),
        "Bold definition",
        "sametypesequence=h\n",
        &[("term", article.as_bytes())],
    );
    fs::write(
        s.fixture.root.join("dictionaries/Bold definition.css"),
        ".weight { font-weight: 700 }",
    )
    .unwrap();

    s.app.look_up("term").unwrap();
    s.draw(None);

    let result = &s.app.definitions[0];
    let article = result.article.as_ref().unwrap();
    assert!(article.paragraphs[0].bold);
    let lines = s.app.dictionary_navigation.view.layout.get().unwrap();
    let bold_rows = lines
        .iter()
        .filter(|line| {
            line.range.start >= article.paragraphs[0].range.start
                && line.range.start < article.paragraphs[0].range.end
        })
        .collect::<Vec<_>>();
    assert!(bold_rows.len() > 1);
    assert!(
        bold_rows
            .iter()
            .all(|line| { line.bold && line.placed.get().is_some_and(|placement| placement.bold) })
    );

    let regular_start = result.text.find("The regular passage").unwrap();
    let regular = lines
        .iter()
        .find(|line| line.range.start == regular_start)
        .unwrap();
    assert!(!regular.bold);
    assert!(!regular.placed.get().unwrap().bold);
}

#[test]
fn dictionary_inline_font_weights_fit_and_draw_each_visible_span() {
    let mut s = Simulation::new();
    let article = "<p class='heavy'>A bold dictionary block with enough words to wrap across multiple lines <span style='font-weight:normal!important'>this inner phrase returns to the regular face while its neighbors remain bold</span> and bold text resumes after the phrase.</p>\
        <p>A regular introduction <strong>semantic bold text with enough words to wrap across multiple lines</strong> and a regular closing phrase.</p>";
    write_dictionary(
        &s.fixture.root.join("dictionaries"),
        "Inline weights",
        "sametypesequence=h\n",
        &[("term", article.as_bytes())],
    );
    fs::write(
        s.fixture.root.join("dictionaries/Inline weights.css"),
        ".heavy { font-weight: bold }",
    )
    .unwrap();

    s.app.look_up("term").unwrap();
    s.draw(None);

    let result = &s.app.definitions[0];
    let article = result.article.as_ref().unwrap();
    assert!(article.text_weights.iter().any(|span| span.bold));
    assert!(article.text_weights.iter().any(|span| !span.bold));
    let popup = s.app.definition_layout().0;
    let bounds = body(popup);
    let lines = s.app.dictionary_navigation.view.layout.get().unwrap();
    let mut wrapped_emphasis = 0;
    for line in lines {
        if line.inline_weights.is_empty() {
            continue;
        }
        wrapped_emphasis += 1;
        let content = result.text[line.range.clone()].trim_end();
        let measured = measure_weighted_range(
            &mut s.canvas,
            content,
            0..content.len(),
            line.font_size,
            line.bold,
            &line.inline_weights,
        );
        assert!(measured <= line.bounds(bounds).w);
        assert!(
            line.placed
                .get()
                .is_some_and(|placement| { placement.inline_weights == line.inline_weights })
        );
    }
    assert!(wrapped_emphasis > 1);
}

#[test]
fn dictionary_inline_font_scales_preserve_wrapped_rtl_link_geometry() {
    let mut s = Simulation::new();
    let article = "<p class='indented' dir='rtl'>Opening words before \
        <span style='font-size:150%'>  enlarged phrase <a href='bword://child'>the coastal reference remains attached across several wrapped visual rows while its enlarged letters keep their own hit geometry</a> after it</span> \
        <span style='font-size:75%'>smaller supporting text</span> closing words.</p>";
    write_dictionary(
        &s.fixture.root.join("dictionaries"),
        "Inline font scales",
        "sametypesequence=h\n",
        &[
            ("term", article.as_bytes()),
            ("child", b"The linked definition."),
        ],
    );
    fs::write(
        s.fixture.root.join("dictionaries/Inline font scales.css"),
        ".indented { text-indent: 1em }",
    )
    .unwrap();

    s.app.look_up("term").unwrap();
    s.draw(Some("dictionary-inline-font-scales.png"));

    let result = &s.app.definitions[0];
    let text = &result.text;
    let article = result.article.as_ref().unwrap();
    let link_index = article
        .links
        .iter()
        .position(|link| link.target.as_deref() == Some("child"))
        .unwrap();
    let link = &article.links[link_index];
    assert_eq!(
        &text[link.range.clone()],
        "the coastal reference remains attached across several wrapped visual rows while its enlarged letters keep their own hit geometry"
    );
    let scale_at = |offset: usize| {
        article
            .text_font_scales
            .iter()
            .find(|span| span.range.contains(&offset))
            .map(|span| span.scale)
    };
    assert_eq!(scale_at(link.range.start), Some(15_000));
    assert_eq!(scale_at(link.range.end - 1), Some(15_000));
    let smaller = text.find("smaller supporting text").unwrap();
    assert_eq!(scale_at(smaller), Some(7_500));

    let lines = s.app.dictionary_navigation.view.layout.get().unwrap();
    let first = lines
        .iter()
        .find(|line| line.range.start == article.paragraphs[0].range.start)
        .unwrap();
    assert!(first.first_indent > 0);
    let linked_rows = lines
        .iter()
        .filter(|line| line.range.start < link.range.end && link.range.start < line.range.end)
        .collect::<Vec<_>>();
    assert!(linked_rows.len() > 1, "the linked phrase should wrap");
    assert!(
        linked_rows.iter().all(|line| line.rtl == Some(true)),
        "inline font sizing should preserve the paragraph's RTL direction"
    );
    assert!(
        linked_rows.iter().all(|line| {
            line.inline_font_scales.iter().any(|(range, scale)| {
                *scale == 15_000 && range.start < line.range.len() && !range.is_empty()
            })
        }),
        "font-scale ranges should survive each wrapped row after the first-line indent"
    );
    assert!(
        linked_rows
            .iter()
            .all(|line| { line.height > DefinitionTypography(font_size::DEFAULT).line() })
    );
    let drawn_rows = linked_rows
        .iter()
        .filter(|line| line.placed.get().is_some())
        .collect::<Vec<_>>();
    assert!(!drawn_rows.is_empty());
    assert!(drawn_rows.iter().all(|line| {
        line.placed.get().is_some_and(|placement| {
            placement.inline_font_scales == line.inline_font_scales && placement.rtl == Some(true)
        })
    }));

    let (popup, _, _) = s.app.definition_layout();
    let rect = body(popup);
    let view = &s.app.dictionary_navigation.view;
    let first_visible = view.first_line(rect.h);
    let visible = view.visible_lines_from(first_visible, rect.h);
    let mut y = rect.y;
    let mut tap = None;
    for line in lines.iter().skip(first_visible).take(visible) {
        if let Some((_, left, right)) = line
            .links
            .get()
            .and_then(|links| links.iter().find(|(index, _, _)| *index == link_index))
        {
            tap = Some((
                (rect.x + (left + right) / 2) as f32,
                (y + line.height / 2) as f32,
            ));
            break;
        }
        y += line.height;
    }
    let (x, y) = tap.expect("a visible wrapped link fragment should remain tappable");
    assert_eq!(s.app.input(Input::Tap(x, y)), Change::Partial);
    assert_eq!(s.app.definition_word, "child");
    assert_eq!(s.app.definitions[0].text, "The linked definition.");
}

#[test]
fn dictionary_inline_italics_fit_and_draw_each_visible_span() {
    let mut s = Simulation::new();
    let article = "<p class='italic'>An italic dictionary block with enough words to wrap across multiple visual lines <span style='font-style:normal!important'>this upright phrase returns to normal while the italic style resumes on both sides</span> and continues in italics.</p>\
        <p>A normal introduction <em>semantic emphasis long enough to wrap across more than one visual line</em> and a normal closing phrase.</p>";
    write_dictionary(
        &s.fixture.root.join("dictionaries"),
        "Inline italics",
        "sametypesequence=h\n",
        &[("term", article.as_bytes())],
    );
    fs::write(
        s.fixture.root.join("dictionaries/Inline italics.css"),
        ".italic { font-style: italic }",
    )
    .unwrap();

    s.app.look_up("term").unwrap();
    s.draw(None);

    let result = &s.app.definitions[0];
    let article = result.article.as_ref().unwrap();
    assert!(article.text_italics.iter().any(|span| span.italic));
    assert!(article.text_italics.iter().any(|span| !span.italic));
    let popup = s.app.definition_layout().0;
    let bounds = body(popup);
    let lines = s.app.dictionary_navigation.view.layout.get().unwrap();
    let mut styled_rows = 0;
    for line in lines {
        if line.inline_italics.is_empty() {
            continue;
        }
        styled_rows += 1;
        let content = result.text[line.range.clone()].trim_end();
        let measured = measure_styled_range(
            &mut s.canvas,
            content,
            0..content.len(),
            line.font_size,
            line.bold,
            line.italic,
            &line.inline_weights,
            &line.inline_italics,
        );
        assert!(measured <= line.bounds(bounds).w);
        assert!(line.placed.get().is_some_and(|placement| {
            placement.italic == line.italic && placement.inline_italics == line.inline_italics
        }));
    }
    assert!(styled_rows > 1);
}

#[test]
fn dictionary_inline_font_size_changes_wrapping_and_scroll_row_height() {
    let fixture = Fixture::new();
    let dictionaries = fixture.root.join("dictionaries");
    fs::create_dir_all(&dictionaries).unwrap();
    let article = "<p style='font-size:150%'>A dictionary example with enough text to wrap across multiple visual rows at the larger size, while keeping each row tall enough for its glyphs.</p><p>Normal size.</p>";
    write_dictionary(
        &dictionaries,
        "Scaled definition",
        "sametypesequence=h\n",
        &[("The", article.as_bytes())],
    );
    let font = crate::test_fixture("fonts/NotoSans-Regular.ttf");
    let mut app = Reader::open(&fixture.root, &fixture.state, vec![font.clone()]).unwrap();
    app.controls.dictionary_on_single_word = Some(false);
    let canvas = Canvas::new(WIDTH, HEIGHT, &[font.to_string_lossy().into_owned()]).unwrap();
    let mut s = Simulation {
        fixture,
        app,
        canvas,
    };
    let source_entry = s
        .app
        .lookup_sources("The")
        .unwrap()
        .into_iter()
        .find(|entry| entry.dictionary == "Scaled definition")
        .unwrap();
    assert!(
        source_entry.article.is_some(),
        "dictionary source omitted its styled article: {source_entry:?}"
    );

    s.app.look_up("The").unwrap();
    s.draw(None);
    s.draw(Some("dictionary-inline-font-size.png"));
    let index = s
        .app
        .definitions
        .iter()
        .position(|entry| entry.dictionary == "Scaled definition")
        .unwrap();

    let entry = &s.app.definitions[index];
    let article = entry.article.as_ref().unwrap();
    let scaled_paragraph = &article.paragraphs[0];
    assert_eq!(scaled_paragraph.font_scale, 15_000);
    let lines = s.app.dictionary_navigation.view.layout.get().unwrap();
    let scaled_rows = lines
        .iter()
        .filter(|line| {
            line.range.start >= scaled_paragraph.range.start
                && line.range.start < scaled_paragraph.range.end
        })
        .collect::<Vec<_>>();
    assert!(scaled_rows.len() > 1);
    assert!(scaled_rows.iter().all(|line| {
        line.css_font_scale == 15_000
            && line.height > DefinitionTypography(font_size::DEFAULT).line()
            && line.font_size > DefinitionTypography(font_size::DEFAULT).font()
    }));

    let normal_start = entry.text.find("Normal size.").unwrap();
    let normal = lines
        .iter()
        .find(|line| line.range.start == normal_start)
        .unwrap();
    assert_eq!(normal.css_font_scale, 10_000);
    assert_eq!(
        normal.height,
        DefinitionTypography(font_size::DEFAULT).line()
    );

    let popup = s.app.definition_layout().0;
    let height = s.app.definition_body(popup).h;
    let first_line = s.app.dictionary_navigation.view.first_line(height);
    assert_eq!(s.app.input(Input::PageForward), Change::Partial);
    assert!(s.app.dictionary_navigation.view.first_line(height) > first_line);
    s.draw(Some("dictionary-inline-font-size-scrolled.png"));
}

#[test]
fn dictionary_smaller_inline_font_run_reclaims_next_base_row() {
    let mut s = Simulation::new();
    let text = "A harbor beacon guides the quiet coastal boat toward safe water.";
    let smaller_start = text.find("quiet coastal boat").unwrap();
    let smaller = smaller_start..text.len();
    let font_scales = [(smaller.clone(), 5_000)];
    let typography = DefinitionTypography(font_size::DEFAULT);
    let font = typography.font();
    let line_height = typography.line();
    let base_width = measure_styled_range(
        &mut s.canvas,
        text,
        0..text.len(),
        font,
        false,
        false,
        &[],
        &[],
    );
    let reduced_width = measure_styled_range_with_font_scales(
        &mut s.canvas,
        text,
        0..text.len(),
        font,
        false,
        false,
        &[],
        &[],
        &font_scales,
        10_000,
    );
    assert!(reduced_width < base_width);

    let reflow = ((reduced_width - 8).max(1)..base_width).find_map(|width| {
        let base_rows = weighted_line_ranges(
            &mut s.canvas,
            text,
            width,
            line_height,
            font,
            false,
            false,
            &[],
            &[],
            &[],
            10_000,
            &[],
        );
        let scaled_rows = weighted_line_ranges(
            &mut s.canvas,
            text,
            width,
            line_height,
            font,
            false,
            false,
            &[],
            &[],
            &font_scales,
            10_000,
            &[],
        );
        (base_rows.len() > 1
            && base_rows[0].end < smaller.end
            && scaled_rows[0].end > smaller.start
            && scaled_rows[0].end > base_rows[0].end)
            .then_some((width, base_rows, scaled_rows))
    });
    let (width, base_rows, scaled_rows) =
        reflow.expect("a smaller inline run should reclaim words from the next base row");
    assert!(base_rows[0].end < smaller.end);
    assert!(scaled_rows[0].end > smaller.start);
    assert!(scaled_rows[0].end > base_rows[0].end);
    assert!(
        measure_styled_range_with_font_scales(
            &mut s.canvas,
            text,
            scaled_rows[0].clone(),
            font,
            false,
            false,
            &[],
            &[],
            &font_scales,
            10_000,
        ) <= width
    );
}

#[test]
fn dictionary_css_line_height_changes_row_spacing_without_clipping_glyphs() {
    let mut s = Simulation::new();
    let article = "<p class='roomy'>A dictionary definition with enough words to wrap across rows while preserving its wider line spacing.</p>\
        <p class='compact'>A compact definition row.</p><p>Normal spacing.</p>";
    write_dictionary(
        &s.fixture.root.join("dictionaries"),
        "Line height",
        "sametypesequence=h\n",
        &[("The", article.as_bytes())],
    );
    std::fs::write(
        s.fixture.root.join("dictionaries/Line height.css"),
        ".roomy { line-height: 2 } .compact { line-height: 1em }",
    )
    .unwrap();

    s.open_epub_selection();
    s.tap(s.app.selection_button(SelectionAction::Dictionary));
    let index = s
        .app
        .definitions
        .iter()
        .position(|entry| entry.dictionary == "Line height")
        .unwrap();
    s.tap(definition_results_button(s.app.definition_layout().0));
    s.tap(definition_result_row(s.app.definition_layout().0, index));
    s.draw(None);

    let entry = &s.app.definitions[index];
    let paragraphs = &entry.article.as_ref().unwrap().paragraphs;
    assert_eq!(
        paragraphs[0].line_height,
        Some(dictionary::article::LineHeight::Factor(20_000))
    );
    assert_eq!(
        paragraphs[1].line_height,
        Some(dictionary::article::LineHeight::Length(10_000))
    );
    let lines = s.app.dictionary_navigation.view.layout.get().unwrap();
    let first = lines
        .iter()
        .find(|line| line.range.start == paragraphs[0].range.start)
        .unwrap();
    let compact = lines
        .iter()
        .find(|line| line.range.start == paragraphs[1].range.start)
        .unwrap();
    let normal_start = entry.text.find("Normal spacing.").unwrap();
    let normal = lines
        .iter()
        .find(|line| line.range.start == normal_start)
        .unwrap();
    let typography = DefinitionTypography(font_size::DEFAULT);
    assert_eq!(first.height, typography.font() * 2);
    assert_eq!(compact.height, typography.font());
    assert_eq!(normal.height, typography.line());
    assert!(first.height > normal.height);
    assert!(compact.height < normal.height);
}

#[test]
fn dictionary_text_indent_units_are_scaled_and_bounded() {
    let typography = DefinitionTypography(font_size::DEFAULT);
    use dictionary::article::TextIndent;

    assert_eq!(
        text_indent_pixels(TextIndent::Em(100), 800, typography),
        FONT_SIZE
    );
    assert_eq!(
        text_indent_pixels(TextIndent::Percent(1250), 800, typography),
        100
    );
    assert_eq!(
        text_indent_pixels(TextIndent::Pixels(-700), 800, typography),
        -7
    );
    assert_eq!(
        text_indent_pixels(TextIndent::Pixels(100_000), 800, typography),
        400
    );
}

#[test]
fn dictionary_rich_html_displays_senses_and_preserves_find_and_nested_lookup() {
    use dictionary::article::Marker;

    let mut s = Simulation::new();
    if let Some(fallback) = std::env::var_os("READER_DICTIONARY_ARTICLE_FALLBACK") {
        let regular = crate::test_fixture("fonts/NotoSans-Regular.ttf");
        let bold = crate::test_fixture("fonts/NotoSans-Bold.ttf");
        let fonts =
            [regular, bold, fallback.into()].map(|path| path.to_string_lossy().into_owned());
        s.canvas = Canvas::new(WIDTH, HEIGHT, &fonts).unwrap();
    }
    let article = "<div class='entry' lang='en' dir='ltr'>\
        <ol><li>A definite article introducing a known place or thing.\
        <blockquote><p>The pilot watched the harbour light.</p>\
        <img class='scaled' src='res/harbour.png'>\
        <p id='logical-start' lang='ar' dir='rtl'>بداية من اليمين</p>\
        <p id='logical-end' lang='ar' dir='rtl'>نهاية إلى اليسار</p>\
        <dl><dd lang='ar' dir='rtl'>عند المساء يشاهد البحار ضوء الميناء الهادئ قبل أن يقترب من الساحل. ثم يعود إلى القارب.</dd></dl>\
        </blockquote></li><li>Used before a comparative form to connect two changes.\
        <blockquote>The sooner we leave, the better.</blockquote></li></ol></div>";
    write_dictionary(
        &s.fixture.root.join("dictionaries"),
        "Bilingual examples",
        "sametypesequence=h\nlang=eng-ara\n",
        &[
            ("The", article.as_bytes()),
            ("الميناء", "<p lang='en'>A harbour.</p>".as_bytes()),
        ],
    );
    std::fs::write(
        s.fixture.root.join("dictionaries/Bilingual examples.css"),
        "div.entry blockquote > p { text-align: center; } \
         #logical-start { text-align: start; } #logical-end { text-align: end; } \
         img.scaled { width: 50%; height: 12px; }",
    )
    .unwrap();
    let resources = s.fixture.root.join("dictionaries/res");
    std::fs::create_dir_all(&resources).unwrap();
    image::GrayImage::from_raw(24, 12, (0..288).map(|index| (index % 256) as u8).collect())
        .unwrap()
        .save(resources.join("harbour.png"))
        .unwrap();
    s.open_epub_selection();
    let selection = s.app.selection.clone();
    s.tap(s.app.selection_button(SelectionAction::Dictionary));
    let index = s
        .app
        .definitions
        .iter()
        .position(|entry| entry.dictionary == "Bilingual examples")
        .unwrap();
    s.tap(definition_results_button(s.app.definition_layout().0));
    s.tap(definition_result_row(s.app.definition_layout().0, index));
    s.draw(Some("dictionary-structured-article.png"));
    let popup = s.app.definition_layout().0;
    s.tap(definition_actions(popup)[1]);
    assert!(s.app.definition_expanded);
    s.draw(None);
    let parent_text = s.app.definitions[index].text.clone();
    s.draw(Some("dictionary-structured-article-expanded.png"));
    let rows = s.app.dictionary_navigation.view.layout.get().unwrap();
    assert_eq!(rows.iter().filter(|line| line.image.is_some()).count(), 1);
    let styled_image = &s.app.definitions[index].article.as_ref().unwrap().images[0];
    assert_eq!(
        styled_image.width,
        Some(dictionary::article::ImageDimension::Percent(50))
    );
    assert_eq!(
        styled_image.height,
        Some(dictionary::article::ImageDimension::Pixels(12))
    );
    let image_bounds = dictionary_image_bounds(Rect::new(20, 30, 200, 40), styled_image);
    assert_eq!(
        (
            image_bounds.x,
            image_bounds.y,
            image_bounds.w,
            image_bounds.h
        ),
        (70, 44, 100, 12)
    );
    let markers: Vec<_> = rows.iter().filter_map(|line| line.marker).collect();
    assert_eq!(markers, [Marker::Number(1), Marker::Number(2)]);
    let rtl_rows: Vec<_> = rows.iter().filter(|line| line.rtl == Some(true)).collect();
    assert!(rtl_rows.len() >= 2);
    assert!(rows[0].indent < rtl_rows[0].indent);
    let logical_start = rows
        .iter()
        .find(|line| parent_text[line.range.clone()].contains("بداية من اليمين"))
        .unwrap();
    assert_eq!(logical_start.indent, MARKER_GUTTER + EXAMPLE_INSET);
    assert_eq!(logical_start.end_inset, EXAMPLE_INSET);
    let nested_definition = rows
        .iter()
        .find(|line| parent_text[line.range.clone()].contains("عند المساء"))
        .unwrap();
    assert_eq!(nested_definition.indent, MARKER_GUTTER + 2 * EXAMPLE_INSET);
    assert_eq!(nested_definition.end_inset, 2 * EXAMPLE_INSET);
    assert!(rows.iter().any(|line| {
        parent_text[line.range.clone()].contains("بداية من اليمين")
            && line.alignment == Some(dictionary::article::Alignment::Right)
    }));
    assert!(rows.iter().any(|line| {
        parent_text[line.range.clone()].contains("نهاية إلى اليسار")
            && line.alignment == Some(dictionary::article::Alignment::Left)
    }));
    let centered = rows
        .iter()
        .find(|line| {
            line.alignment == Some(dictionary::article::Alignment::Center)
                && parent_text[line.range.clone()].contains("pilot")
        })
        .expect("sibling dictionary CSS should center the selected paragraph");
    let placed = centered.placed.get().expect("visible line is laid out");
    assert_eq!(
        placed.alignment,
        Some(dictionary::article::Alignment::Center)
    );
    let left = placed.runs.iter().map(|run| run.x).min().unwrap();
    let right = placed
        .runs
        .iter()
        .map(|run| run.x + run.width)
        .max()
        .unwrap();
    let content_width = body(popup).w - centered.indent - centered.end_inset;
    assert!((left - (content_width - right)).abs() <= 2);
    assert!(
        rows.iter()
            .any(|line| line.placed.get().is_some_and(|layout| layout.justified))
    );
    let popup = s.app.definition_layout().0;
    let image_line = rows.iter().position(|line| line.image.is_some()).unwrap();
    let (_, _, visible_rows) = s.app.definition_layout();
    let first_line = s
        .app
        .dictionary_navigation
        .view
        .first_line(i32::try_from(visible_rows).unwrap());
    let visible_image_row = image_line.checked_sub(first_line).unwrap();
    assert!(visible_image_row < visible_rows);
    let body_rect = body(popup);
    let line_height = s.app.definition_typography().line();
    let image_x = (body_rect.x + body_rect.w / 2) as f32;
    let image_y = (body_rect.y + visible_image_row as i32 * line_height + line_height / 2) as f32;
    assert_eq!(s.app.definition_image_at(popup, image_x, image_y), Some(0));
    assert_eq!(s.app.input(Input::Tap(image_x, image_y)), Change::Partial);
    assert_eq!(s.app.dictionary_navigation.view.image_preview, Some(0));
    s.draw(Some("dictionary-article-image-preview.png"));
    let bounds = s.canvas.bounds();
    let dialog = bounds;
    let inset = (dialog.w.min(dialog.h) / 18).clamp(16, 40);
    let button_height = 72.min(dialog.h / 5);
    let button_width = 220.min(dialog.w - 2 * inset);
    s.tap(Rect::new(
        dialog.x + (dialog.w - button_width) / 2,
        dialog.bottom() - inset - button_height,
        button_width,
        button_height,
    ));
    assert_eq!(s.app.dictionary_navigation.view.image_preview, None);
    s.draw(None);
    assert_eq!(s.app.input(Input::Tap(image_x, image_y)), Change::Partial);
    assert_eq!(s.app.dictionary_navigation.view.image_preview, Some(0));
    assert_eq!(s.app.input(Input::PageForward), Change::Partial);
    assert_eq!(s.app.dictionary_navigation.view.image_preview, None);
    s.draw(None);
    assert!(!parent_text.contains("1."));
    assert_eq!(s.app.finish_find("الميناء"), Change::Partial);
    let find = s.app.dictionary_navigation.view.find.as_ref().unwrap();
    assert_eq!(&parent_text[find.hits[find.index].clone()], "الميناء");
    let frame_with_find = s.draw(None);
    s.hold_definition_word("الميناء");
    assert!(s.app.definition_expanded);
    assert_eq!(s.app.definitions[0].text, "A harbour.");
    s.back();
    assert_eq!(s.app.list_page, index);
    assert!(s.app.dictionary_navigation.view.find.is_some());
    assert_eq!(s.draw(None), frame_with_find);
    s.back();
    assert!(s.app.dictionary_navigation.view.find.is_none());
    assert!(s.app.definition_expanded);
    s.tap(definition_actions(s.app.definition_layout().0)[1]);
    assert!(s.app.definition_over_book());
    s.back();
    assert_eq!(s.app.screen, Screen::Book);
    assert_eq!(s.app.selection, selection);

    s.app.dictionary_settings.large_window = true;
    s.app.dictionary_settings.justify_text = false;
    s.tap(s.app.selection_button(SelectionAction::Dictionary));
    assert!(s.app.definition_expanded);
    s.tap(definition_results_button(s.app.definition_layout().0));
    s.tap(definition_result_row(s.app.definition_layout().0, index));
    s.draw(None);
    let rows = s.app.dictionary_navigation.view.layout.get().unwrap();
    assert!(
        rows.iter()
            .all(|line| line.placed.get().is_none_or(|layout| !layout.justified))
    );
    s.back();
    assert_eq!(s.app.screen, Screen::Book);
    assert_eq!(s.app.selection, selection);
}

#[test]
fn dictionary_block_margins_resolve_to_bounded_layout_space() {
    let mut s = Simulation::new();
    let typography = DefinitionTypography(font_size::DEFAULT);
    assert_eq!(
        block_spacing_pixels(
            dictionary::article::BlockSpacing::Pixels(275),
            400,
            typography
        ),
        3
    );
    assert_eq!(
        block_spacing_pixels(
            dictionary::article::BlockSpacing::Pixels(-275),
            400,
            typography
        ),
        -3
    );
    assert_eq!(
        block_spacing_pixels(dictionary::article::BlockSpacing::Em(100), 400, typography),
        typography.font()
    );
    assert_eq!(
        block_spacing_pixels(dictionary::article::BlockSpacing::Em(50), 400, typography),
        (typography.font() + 1) / 2
    );
    assert_eq!(
        block_spacing_pixels(
            dictionary::article::BlockSpacing::Percent(500),
            400,
            typography
        ),
        20
    );
    assert_eq!(
        block_spacing_pixels(
            dictionary::article::BlockSpacing::Percent(5_000_000),
            400,
            typography
        ),
        typography.line() * 4
    );
    assert_eq!(
        block_spacing_pixels(
            dictionary::article::BlockSpacing::Percent(-5_000_000),
            400,
            typography
        ),
        -typography.line() * 4
    );

    let mut line = layout(&mut s.canvas, "definition", 400, typography)
        .into_iter()
        .next()
        .unwrap();
    let content_height = line.height;
    line.top_spacing = 5;
    line.bottom_spacing = 7;
    line.height += line.top_spacing + line.bottom_spacing;
    let row = Rect::new(0, 10, 400, line.height);
    let content = line.bounds(row);
    assert_eq!(content.y, 15);
    assert_eq!(content.h, content_height);

    line.set_block_spacing(-1000, -1000, 0, 0);
    let overlapped = line.bounds(Rect::new(0, 10, 400, line.height));
    assert_eq!(line.height, 1);
    assert_eq!(line.top_spacing, -1000);
    assert_eq!(line.bottom_spacing, -1000);
    assert_eq!(overlapped.h, content_height);
}

#[test]
fn dictionary_adjacent_signed_margins_collapse_using_css_rules() {
    let mut s = Simulation::new();
    let typography = DefinitionTypography(10_000);
    for (previous, next, expected) in [(8, 12, 12), (-8, -12, -12), (12, -8, 4)] {
        let mut row = layout(&mut s.canvas, "definition", 400, typography)
            .into_iter()
            .next()
            .unwrap();
        row.bottom_spacing = previous;
        row.height = row.height.saturating_add(previous);
        let height_without_bottom_margin = row.height.saturating_sub(previous);
        let mut rows = vec![row];
        assert_eq!(collapse_adjacent_block_margins(&mut rows, next), expected);
        assert_eq!(rows[0].bottom_spacing, 0);
        assert_eq!(rows[0].height, height_without_bottom_margin);
    }
}

#[test]
fn dictionary_margins_apply_once_across_explicit_line_breaks_and_follow_rtl() {
    let mut s = Simulation::new();
    let typography = DefinitionTypography(font_size::DEFAULT);
    let paragraph = |range| dictionary::article::Paragraph {
        range,
        block_scope: 1,
        preserve_whitespace: false,
        indent: 0,
        list_item: false,
        marker: None,
        marker_image: None,
        marker_position: dictionary::article::ListMarkerPosition::Outside,
        direction: None,
        text_decoration: dictionary::article::TextDecoration::default(),
        background: None,
        color: None,
        bold: false,
        italic: false,
        language: None,
        alignment: None,
        alignment_last: None,
        baseline_shift: dictionary::article::BaselineShift::default(),
        text_indent: None,
        margin_top: Some(dictionary::article::BlockSpacing::Pixels(500)),
        margin_right: Some(dictionary::article::BlockSpacing::Pixels(900)),
        margin_bottom: Some(dictionary::article::BlockSpacing::Pixels(700)),
        margin_left: Some(dictionary::article::BlockSpacing::Pixels(300)),
        font_scale: 10_000,
        line_height: None,
    };
    let result = dictionary::LookupEntry {
        definition: dictionary::Definition {
            dictionary: "Test dictionary".into(),
            word: "term".into(),
            text: "First\nSecond".into(),
        },
        article: Some(dictionary::article::Article {
            paragraphs: vec![paragraph(0..5), paragraph(6..12)],
            ..dictionary::article::Article::default()
        }),
        source: std::path::PathBuf::new(),
    };

    let rows = article_layout(&mut s.canvas, &result, 400, typography);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].top_spacing, 5);
    assert_eq!(rows[0].bottom_spacing, 0);
    assert_eq!(rows[0].indent, 3);
    assert_eq!(rows[0].end_inset, 9);
    assert_eq!(rows[1].top_spacing, 0);
    assert_eq!(rows[1].bottom_spacing, 7);

    let mut rtl_paragraph = paragraph(0..6);
    rtl_paragraph.block_scope = 2;
    rtl_paragraph.direction = Some(parley::BaseDirection::Rtl);
    let rtl_result = dictionary::LookupEntry {
        definition: dictionary::Definition {
            dictionary: "Test dictionary".into(),
            word: "term".into(),
            text: "بحر".into(),
        },
        article: Some(dictionary::article::Article {
            paragraphs: vec![rtl_paragraph],
            ..dictionary::article::Article::default()
        }),
        source: std::path::PathBuf::new(),
    };
    let rtl_rows = article_layout(&mut s.canvas, &rtl_result, 400, typography);
    assert_eq!(rtl_rows[0].indent, 9);
    assert_eq!(rtl_rows[0].end_inset, 3);
}

#[test]
fn dictionary_outer_block_padding_spans_child_rows_and_shapes_the_box() {
    let mut s = Simulation::new();
    let first = dictionary::article::Paragraph {
        range: 0..6,
        block_scope: 1,
        preserve_whitespace: false,
        indent: 0,
        list_item: false,
        marker: None,
        marker_image: None,
        marker_position: dictionary::article::ListMarkerPosition::Outside,
        direction: None,
        text_decoration: dictionary::article::TextDecoration::default(),
        background: Some(220),
        color: None,
        bold: false,
        italic: false,
        language: None,
        alignment: None,
        alignment_last: None,
        baseline_shift: dictionary::article::BaselineShift::default(),
        text_indent: None,
        margin_top: None,
        margin_right: None,
        margin_bottom: Some(dictionary::article::BlockSpacing::Pixels(500)),
        margin_left: None,
        font_scale: 10_000,
        line_height: None,
    };
    let mut second = first.clone();
    second.range = 7..14;
    second.block_scope = 2;
    second.background = Some(220);
    second.margin_bottom = None;
    second.margin_top = Some(dictionary::article::BlockSpacing::Pixels(600));
    second.direction = Some(parley::BaseDirection::Rtl);
    let result = dictionary::LookupEntry {
        definition: dictionary::Definition {
            dictionary: "Test dictionary".into(),
            word: "term".into(),
            text: "First.\nSecond.".into(),
        },
        article: Some(dictionary::article::Article {
            paragraphs: vec![first, second],
            block_paddings: vec![dictionary::article::BlockPadding {
                range: 0..14,
                top: Some(dictionary::article::BlockSpacing::Pixels(200)),
                right: Some(dictionary::article::BlockSpacing::Pixels(300)),
                bottom: Some(dictionary::article::BlockSpacing::Pixels(400)),
                left: Some(dictionary::article::BlockSpacing::Pixels(500)),
            }],
            ..dictionary::article::Article::default()
        }),
        source: std::path::PathBuf::new(),
    };

    let rows = article_layout(
        &mut s.canvas,
        &result,
        300,
        DefinitionTypography(font_size::DEFAULT),
    );
    assert_eq!(rows.len(), 2);
    let first_rect = Rect::new(0, 0, 300, rows[0].height);
    let text = rows[0].bounds(first_rect);
    let background = rows[0].background_bounds(first_rect);
    assert_eq!((text.x, text.y, text.w), (5, 2, 292));
    assert_eq!((background.x, background.y, background.w), (0, 0, 300));
    assert_eq!(background.h, rows[0].content_height + 2);
    assert_eq!(rows[0].bottom_spacing, 0);
    assert_eq!(rows[1].top_spacing, 6);
    assert_eq!(rows[1].padding_bottom, 4);
    assert_eq!((rows[1].indent, rows[1].end_inset), (3, 5));
    let second_rect = Rect::new(0, 0, 300, rows[1].height);
    let second_background = rows[1].background_bounds(second_rect);
    assert_eq!(second_background.h, rows[1].content_height + 4);
}

#[test]
fn dictionary_html_uses_locale_for_neutral_paragraphs_and_explicit_direction_first() {
    let mut paragraph = dictionary::article::Paragraph {
        range: 0..4,
        block_scope: 0,
        preserve_whitespace: false,
        indent: 0,
        list_item: false,
        marker: None,
        marker_image: None,
        marker_position: dictionary::article::ListMarkerPosition::Outside,
        direction: None,
        text_decoration: dictionary::article::TextDecoration::default(),
        background: None,
        color: None,
        bold: false,
        italic: false,
        language: parley::Language::parse("ar").ok(),
        alignment: None,
        alignment_last: None,
        baseline_shift: dictionary::article::BaselineShift::default(),
        text_indent: None,
        margin_top: None,
        margin_right: None,
        margin_bottom: None,
        margin_left: None,
        font_scale: 10_000,
        line_height: None,
    };
    assert!(paragraph_rtl("2026", &paragraph));
    assert!(!paragraph_rtl("A 2026", &paragraph));
    paragraph.direction = Some(parley::BaseDirection::Ltr);
    assert!(!paragraph_rtl("بحر", &paragraph));
    paragraph.direction = Some(parley::BaseDirection::Rtl);
    assert!(paragraph_rtl("A 2026", &paragraph));
    paragraph.direction = Some(parley::BaseDirection::Auto);
    assert!(!paragraph_rtl("2026", &paragraph));
}

#[test]
fn dictionary_cross_reference_opens_the_originating_source_and_restores_the_passage() {
    let mut s = Simulation::new();
    let root = s.fixture.root.join("dictionaries");
    let article = b"<p>See <a href='bword://Harbour%20Light'>the harbour<br>reference</a> for the closest meaning.</p>\
        <p><a href='bword://elsewhere'>Unlisted sense</a>, <a href='https://example.invalid'>Web article</a>, \
        and <a href='elsewhere'>Bare target</a>.</p>";
    write_dictionary(
        &root,
        "Reference glossary",
        "sametypesequence=h\n",
        &[
            (
                "harbour light",
                b"<p>A light marking the entry to the harbour.</p>",
            ),
            ("The", article),
        ],
    );
    write_dictionary(
        &root,
        "Other glossary",
        "sametypesequence=m\n",
        &[
            ("elsewhere", b"Only available from the other source."),
            (
                "harbour light",
                b"Different meaning from a dictionary with the same display name.",
            ),
        ],
    );
    let duplicate = root.join("Other glossary.ifo");
    let metadata = fs::read_to_string(&duplicate)
        .unwrap()
        .replace("bookname=Other glossary", "bookname=Reference glossary");
    fs::write(&duplicate, metadata).unwrap();

    s.open_epub_selection();
    let selection = s.app.selection.clone();
    let location = s.app.current_history_location();
    let passage = s.draw(None);
    s.tap(s.app.selection_button(SelectionAction::Dictionary));
    let index = s
        .app
        .definitions
        .iter()
        .position(|entry| entry.source == Path::new("Reference glossary.ifo"))
        .unwrap();
    s.tap(definition_results_button(s.app.definition_layout().0));
    s.tap(definition_result_row(s.app.definition_layout().0, index));
    s.draw(Some("dictionary-cross-reference.png"));
    let link_point = |s: &Simulation, label: &str| {
        let entry = &s.app.definitions[s.app.list_page];
        let link = entry
            .article
            .as_ref()
            .unwrap()
            .links
            .iter()
            .position(|link| &entry.text[link.range.clone()] == label)
            .unwrap();
        let (popup, _, rows) = s.app.definition_layout();
        let view = &s.app.dictionary_navigation.view;
        let rect = body(popup);
        view.layout
            .get()
            .unwrap()
            .iter()
            .skip(view.first_line(i32::try_from(rows).unwrap()))
            .take(rows)
            .enumerate()
            .filter_map(|(row, line)| {
                let (_, left, right) = line
                    .links
                    .get()?
                    .iter()
                    .find(|(index, _, _)| *index == link)?;
                let x = line.bounds(rect).x + (right + left) / 2;
                let y = rect.y + row as i32 * LINE + LINE / 2;
                Some((x as f32, y as f32))
            })
            .last()
            .unwrap()
    };
    let before = s.app.lookup_history.dictionary.clone();
    let (x, y) = link_point(&s, "Web article");
    assert_eq!(s.app.input(Input::Tap(x, y)), Change::None);
    for label in ["Unlisted sense", "Bare target"] {
        let (x, y) = link_point(&s, label);
        assert_eq!(s.app.input(Input::Tap(x, y)), Change::Partial);
        assert_eq!(
            s.app.notice.as_deref(),
            Some("Reference not found in this dictionary")
        );
    }
    assert_eq!(s.app.list_page, index);
    assert_eq!(s.app.lookup_history.dictionary, before);
    assert!(s.app.spelling_lookup.is_none());
    assert_eq!(s.app.finish_find("closest"), Change::Partial);
    let previous = s.draw(None);
    let (x, y) = link_point(&s, "the harbour\nreference");
    assert_eq!(s.app.input(Input::Tap(x, y)), Change::Partial);
    assert_eq!(s.app.definition_word, "Harbour Light");
    assert_eq!(s.app.definitions.len(), 1);
    assert_eq!(
        s.app.definitions[0].text,
        "A light marking the entry to the harbour."
    );
    assert_eq!(
        s.app.definitions[0].source,
        Path::new("Reference glossary.ifo")
    );
    assert!(s.app.spelling_lookup.is_none());
    s.back();
    assert_eq!(s.app.list_page, index);
    assert_eq!(s.draw(None), previous);
    s.back();
    assert!(s.app.dictionary_navigation.view.find.is_none());
    s.back();
    assert_eq!(s.app.current_history_location(), location);
    assert_eq!(s.app.selection, selection);
    assert_eq!(s.draw(None), passage);
}

#[test]
fn dictionary_navigation_restores_each_result_and_the_epub_selection() {
    let mut s = Simulation::new();
    s.open_epub_selection();
    let first = s.app.selection.clone().unwrap();
    let initial = position(&s.app.active.as_ref().unwrap().reading);
    let selected_frame = s.draw(None);
    s.tap(s.app.selection_button(SelectionAction::Dictionary));
    assert_eq!(s.app.definitions.len(), 3);
    assert_eq!(s.app.definitions[0].dictionary, "Coastal vocabulary");
    assert_eq!(s.app.definitions[1].dictionary, "Field glossary");
    assert_eq!(s.app.list_page, 0);
    s.tap(definition_results_button(s.app.definition_layout().0));
    s.draw(Some("dictionary-sources.png"));
    s.tap(definition_result_row(s.app.definition_layout().0, 1));
    assert_eq!(s.app.list_page, 1);
    s.draw(Some("dictionary.png"));
    let popup = s.app.definition_layout().0;
    s.tap(definition_actions(popup)[2]);
    assert_eq!(s.app.list_page, 2);
    assert_eq!(
        s.app.swipe(
            Input::Swipe {
                dx: 180.0,
                dy: 1.0,
                start_y: popup.y as f32 + 130.0
            },
            500.0
        ),
        Change::Partial
    );
    assert_eq!(s.app.list_page, 1);
    s.draw(None);
    assert_eq!(
        s.app.swipe(
            Input::Swipe {
                dx: 0.0,
                dy: -160.0,
                start_y: popup.y as f32 + 300.0
            },
            500.0
        ),
        Change::Partial
    );
    assert!(s.app.dictionary_navigation.view.line > 0);
    s.app.input(Input::PageBack);
    assert_eq!(s.app.dictionary_navigation.view.line, 0);

    s.tap(action_row(popup)[1]);
    let keyboard = Layout::new(WIDTH, HEIGHT, 4, 5);
    for character in "beacon".chars() {
        let key = keyboard
            .keyboard_keys_with(s.app.editor.layer, "Find")
            .into_iter()
            .find(|(key, _)| key.label.to_lowercase() == character.to_string())
            .unwrap()
            .1;
        s.tap(key);
    }
    let go = keyboard
        .keyboard_keys_with(s.app.editor.layer, "Find")
        .into_iter()
        .find(|(key, _)| key.key == primitive_ui::Key::Go)
        .unwrap()
        .1;
    s.tap(go);
    assert_eq!(
        s.app
            .dictionary_navigation
            .view
            .find
            .as_ref()
            .unwrap()
            .hits
            .len(),
        2
    );
    assert_eq!(s.app.input(Input::PageForward), Change::Partial);
    let parent_line = s.app.dictionary_navigation.view.line;
    assert!(parent_line > 0);
    let frame = s.draw(Some("dictionary-find.png"));
    s.hold_definition_word("beacon");
    assert_eq!(s.app.definitions.len(), 2);
    s.draw(Some("dictionary-nested.png"));
    s.hold_definition_word("navigator");
    assert!(s.app.definitions.is_empty());
    s.back();
    assert_eq!(s.app.definition_word, "beacon");
    s.back();
    assert_eq!(s.app.list_page, 1);
    assert_eq!(s.app.dictionary_navigation.view.line, parent_line);
    assert_eq!(s.draw(None), frame);
    s.tap(action_row(popup)[2]);
    let online = s.app.online.as_ref().unwrap();
    assert_eq!(online.request.text, "The");
    assert!(online.job.is_none());
    assert_eq!(s.app.input(Input::Tap(1.0, 1.0)), Change::Partial);
    assert_eq!(s.app.screen, Screen::Definition);
    assert_eq!(s.draw(None), frame);
    s.back();
    assert!(s.app.dictionary_navigation.view.find.is_none());
    s.back();
    assert_eq!(s.app.screen, Screen::Book);
    assert_eq!(s.app.selection.as_ref(), Some(&first));
    assert_eq!(position(&s.app.active.as_ref().unwrap().reading), initial);
    assert_eq!(s.draw(None), selected_frame);
}

#[test]
fn dictionary_search_book_uses_the_original_epub_selection_and_keeps_its_position() {
    let mut s = Simulation::new();
    s.open_epub_selection();
    let initial = position(&s.app.active.as_ref().unwrap().reading);
    s.tap(s.app.selection_button(SelectionAction::Dictionary));
    let popup = s.app.definition_layout().0;
    s.tap(action_row(popup)[3]);
    assert_eq!(s.app.screen, Screen::Matches);
    assert_eq!(s.app.editor.string(), "the");
    assert!(s.app.selection.is_none());
    assert_eq!(position(&s.app.active.as_ref().unwrap().reading), initial);
    let deadline = Instant::now() + Duration::from_secs(2);
    while s.app.nearby.searching_all() && s.app.hits.is_empty() && Instant::now() < deadline {
        s.app.poll_nearby(Instant::now()).unwrap();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(
        !s.app.hits.is_empty(),
        "Search book should find the selection"
    );
}

#[test]
fn dictionary_search_book_uses_the_original_pdf_selection() {
    let mut s = Simulation::new();
    let path = s.fixture.root.join("Search selection.pdf");
    fs::write(&path, crate::fixed::tests::document()).unwrap();
    s.app.open_path(&path).unwrap();
    let reading = &s.app.fixed.as_ref().unwrap().reading;
    let words = reading.page_text(0).unwrap();
    let (size, viewport) = reading.page_viewport().unwrap();
    let point = words.words[0]
        .bounds
        .in_viewport(size, viewport)
        .unwrap()
        .center();
    s.app.input(Input::LongTap(point.x as f32, point.y as f32));
    assert_eq!(s.app.pdf_selection.as_ref().unwrap().text(), "PDF");
    s.tap(s.app.selection_button(SelectionAction::Dictionary));
    let popup = s.app.definition_layout().0;
    s.tap(action_row(popup)[3]);
    assert_eq!(s.app.screen, Screen::Matches);
    assert_eq!(s.app.editor.string(), "PDF");
    assert!(s.app.pdf_selection.is_none());
    assert_eq!(s.app.fixed.as_ref().unwrap().reading.page(), 0);
    while let Some(deadline) = s.app.search_at {
        s.app.step_pdf_search(deadline).unwrap();
    }
    assert!(
        !s.app.pdf_hits.is_empty(),
        "Search book should find the PDF text"
    );
}

#[test]
fn dictionary_highlight_toggle_saves_the_epub_selection_when_lookup_closes() {
    let mut s = Simulation::new();
    s.open_epub_selection();
    let selected = s.app.selection.clone().unwrap();
    let book_id = s.app.active.as_ref().unwrap().id;
    s.tap(s.app.selection_button(SelectionAction::Dictionary));
    let popup = s.app.definition_layout().0;
    let highlight = action_row(popup)[4];
    s.tap(highlight);
    assert!(s.app.dictionary_navigation.view.save_highlight);
    s.draw(Some("dictionary-highlight.png"));
    s.tap(highlight);
    assert!(!s.app.dictionary_navigation.view.save_highlight);
    s.tap(highlight);
    assert!(s.app.dictionary_navigation.view.save_highlight);
    s.back();
    assert_eq!(s.app.screen, Screen::Book);
    assert!(s.app.selection.is_none());
    assert_eq!(
        s.app.library.state(book_id).unwrap().highlights[0].selection,
        selected
    );
    s.app.save().unwrap();
    let mut reopened = Reader::open(
        &s.fixture.root,
        &s.fixture.state,
        vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")],
    )
    .unwrap();
    reopened.open_path(&s.fixture.book).unwrap();
    let reopened_id = reopened.active.as_ref().unwrap().id;
    assert_eq!(
        reopened.library.state(reopened_id).unwrap().highlights[0].selection,
        selected
    );
}

#[test]
fn dictionary_highlight_toggle_saves_the_pdf_selection_when_lookup_closes() {
    let mut s = Simulation::new();
    let path = s.fixture.root.join("Dictionary highlight.pdf");
    fs::write(&path, crate::fixed::tests::document()).unwrap();
    s.app.open_path(&path).unwrap();
    let reading = &s.app.fixed.as_ref().unwrap().reading;
    let words = reading.page_text(0).unwrap();
    let (size, viewport) = reading.page_viewport().unwrap();
    let point = words.words[0]
        .bounds
        .in_viewport(size, viewport)
        .unwrap()
        .center();
    s.app.input(Input::LongTap(point.x as f32, point.y as f32));
    let selected = s.app.pdf_selection.as_ref().unwrap().text().to_owned();
    let book_id = s.app.fixed.as_ref().unwrap().id;
    s.tap(s.app.selection_button(SelectionAction::Dictionary));
    let popup = s.app.definition_layout().0;
    s.tap(action_row(popup)[4]);
    assert!(s.app.dictionary_navigation.view.save_highlight);
    s.back();
    assert_eq!(s.app.screen, Screen::Fixed);
    assert!(s.app.pdf_selection.is_none());
    assert_eq!(
        s.app.library.state(book_id).unwrap().pdf_highlights[0].text,
        selected
    );
    s.app.save().unwrap();
    let mut reopened = Reader::open(
        &s.fixture.root,
        &s.fixture.state,
        vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")],
    )
    .unwrap();
    reopened.open_path(&path).unwrap();
    let reopened_id = reopened.fixed.as_ref().unwrap().id;
    assert_eq!(
        reopened.library.state(reopened_id).unwrap().pdf_highlights[0].text,
        selected
    );
}

#[test]
fn dictionary_unhighlight_cancels_saving_and_keeps_the_epub_selection() {
    let mut s = Simulation::new();
    s.open_epub_selection();
    let selected = s.app.selection.clone().unwrap();
    let book_id = s.app.active.as_ref().unwrap().id;
    s.tap(s.app.selection_button(SelectionAction::Dictionary));
    let popup = s.app.definition_layout().0;
    let highlight = action_row(popup)[4];
    s.tap(highlight);
    s.tap(highlight);
    s.back();
    assert_eq!(s.app.selection.as_ref(), Some(&selected));
    assert!(s.app.library.state(book_id).unwrap().highlights.is_empty());
}

#[test]
fn dictionary_edit_query_relooks_up_and_returns_through_the_parent_entry() {
    let mut s = Simulation::new();
    s.open_epub_selection();
    let selection = s.app.selection.clone().unwrap();
    s.tap(s.app.selection_button(SelectionAction::Dictionary));
    assert_eq!(s.app.definition_word, "the");
    let popup = s.app.definition_layout().0;
    let edit = definition_edit_button(popup, s.app.definitions.len() > 1);
    s.tap(edit);
    assert_eq!(
        s.app.dictionary_navigation.view.query_editing,
        Some(QueryEdit::Word)
    );
    assert_eq!(s.app.screen, Screen::Definition);
    assert!(s.app.definition_over_book());
    assert_eq!(s.app.editor.string(), "the");
    s.draw(Some("dictionary-edit-query.png"));
    for _ in 0..3 {
        s.tap_keyboard_key(primitive_ui::Key::Delete, "Look up");
    }
    for character in "beacon".chars() {
        s.tap_keyboard_character(character, "Look up");
    }
    s.tap_keyboard_key(primitive_ui::Key::Go, "Look up");
    assert_eq!(s.app.screen, Screen::Definition);
    assert_eq!(s.app.definition_word, "beacon");
    assert_eq!(s.app.dictionary_navigation.trail.len(), 1);
    s.back();
    assert_eq!(s.app.definition_word, "the");
    assert!(s.app.dictionary_navigation.view.query_editing.is_none());
    s.back();
    assert_eq!(s.app.screen, Screen::Book);
    assert_eq!(s.app.selection.as_ref(), Some(&selection));
}

#[test]
fn long_press_dictionary_edit_uses_the_current_result_headword() {
    let mut s = Simulation::new();
    s.open_epub_selection();
    s.tap(s.app.selection_button(SelectionAction::Dictionary));
    let popup = s.app.definition_layout().0;
    let edit = definition_edit_button(popup, s.app.definitions.len() > 1);
    assert_eq!(
        s.app.input(Input::LongTap(
            (edit.x + edit.w / 2) as f32,
            (edit.y + edit.h / 2) as f32
        )),
        Change::Partial
    );
    assert_eq!(
        s.app.dictionary_navigation.view.query_editing,
        Some(QueryEdit::Word)
    );
    assert_eq!(s.app.editor.string(), "The");
    s.app.input(Input::PageBack);
    assert_eq!(s.app.screen, Screen::Definition);
    assert!(s.app.dictionary_navigation.view.query_editing.is_none());
}

#[test]
fn dictionary_navigation_restores_fixed_page_selection_geometry() {
    let mut s = Simulation::new();
    let path = s.fixture.root.join("Coast.pdf");
    fs::write(&path, crate::fixed::tests::document()).unwrap();
    s.app.open_path(&path).unwrap();
    let reading = &s.app.fixed.as_ref().unwrap().reading;
    let words = reading.page_text(0).unwrap();
    let (size, viewport) = reading.page_viewport().unwrap();
    let point = words.words[0]
        .bounds
        .in_viewport(size, viewport)
        .unwrap()
        .center();
    s.app.input(Input::LongTap(point.x as f32, point.y as f32));
    let original = s.app.pdf_selection.as_ref().unwrap();
    assert_eq!(original.text(), "PDF");
    let saved = (original.page(), original.bounds().collect::<Vec<_>>());
    let before = s.draw(None);
    for (large, font_size) in [(false, 20), (true, 32)] {
        s.app.dictionary_settings.large_window = large;
        s.app.dictionary_settings.definition_font_size = font_size;
        s.tap(s.app.selection_button(SelectionAction::Dictionary));
        assert_eq!(s.app.definition_expanded, large);
        s.draw(None);
        s.hold_definition_word("format");
        s.back();
        s.back();
        assert_eq!(s.app.screen, Screen::Fixed);
        let restored = s.app.pdf_selection.as_ref().unwrap();
        assert_eq!(
            (restored.page(), restored.bounds().collect::<Vec<_>>()),
            saved
        );
        assert_eq!(s.draw(None), before);
    }
}

#[test]
fn dictionary_navigation_wraps_through_results_and_restores_the_typed_query() {
    let mut s = Simulation::new();
    s.app.show(Screen::DictionaryEntry);
    s.app.editor.text = "the".chars().collect();
    s.app.editor.caret = 2;
    let saved = s.app.editor.clone();
    let go = Layout::new(WIDTH, HEIGHT, 4, 5)
        .keyboard_keys_with(s.app.editor.layer, "Look up")
        .into_iter()
        .find(|(key, _)| key.key == primitive_ui::Key::Go)
        .unwrap()
        .1;
    s.tap(go);
    s.draw(None);
    assert_eq!(s.app.input(Input::PageBack), Change::Partial);
    assert_eq!(s.app.list_page, 2);
    s.draw(None);
    assert_eq!(s.app.input(Input::PageBack), Change::Partial);
    s.draw(None);
    assert_eq!(s.app.list_page, 1);
    let popup = s.app.definition_layout().0;
    let height = s.app.definition_body(popup).h;
    let view = &s.app.dictionary_navigation.view;
    let first_line = view.first_line(height);
    assert!(first_line > 0);
    assert_eq!(
        first_line + view.visible_lines_from(first_line, height),
        view.layout.get().unwrap().len()
    );
    s.tap(definition_results_button(s.app.definition_layout().0));
    s.tap(definition_result_row(s.app.definition_layout().0, 2));
    assert_eq!(s.app.list_page, 2);
    s.back();
    assert_eq!(s.app.screen, Screen::DictionaryEntry);
    assert_eq!(s.app.editor, saved);
}

#[test]
fn fuzzy_retry_edits_a_selected_term_in_landscape_and_keeps_the_original_position() {
    use crate::app::selection_viewport_tests::{adopt, capture, key, tap};
    use crate::session::ReadingViewport;
    use primitive_ui::Key;

    let mut s = Simulation::new();
    s.app
        .change_source(SourceAction::DefaultFuzzySearch)
        .unwrap();
    let source = s.fixture.root.join("Harbour field notes.xhtml");
    fs::write(&source, r#"<html xmlns="http://www.w3.org/1999/xhtml"><head><title>Harbour field notes</title></head><body>
        <h1>Harbour field notes</h1><p>The boat turned toward the lighthouse as rain ran down the glass.</p>
        <p>In the keeper's notebook, the hand-lettered marker read beacnox at dusk. Three flashes lit the water.</p>
        </body></html>"#).unwrap();
    s.app.open_path(&source).unwrap();
    let original = s.app.current_history_location();
    let reading = &s.app.active.as_ref().unwrap().reading;
    let block = reading
        .probe
        .source
        .blocks
        .iter()
        .find(|block| block.text.contains("beacnox"))
        .unwrap();
    let offset = block.text.find("beacnox").unwrap();
    let selection = reading
        .probe
        .select_range(
            &reading.probe.anchor(block.key, offset),
            &reading.probe.anchor(block.key, offset + "beacnox".len()),
        )
        .unwrap();
    let bounds = reading.highlight_rects(&selection)[0];
    s.app.input(Input::LongTap(
        (bounds.x + bounds.width / 2) as f32,
        (bounds.y + bounds.height / 2) as f32,
    ));
    let selected = s.app.selection.clone();
    assert_eq!(selected.as_ref().unwrap().text, "beacnox");
    s.tap(s.app.selection_button(SelectionAction::Dictionary));
    assert_eq!(
        s.app.dictionary_navigation.view.query_editing,
        Some(QueryEdit::FuzzyRetry)
    );
    assert_eq!(s.app.editor.string(), "beacnox");
    assert!(s.app.spelling_lookup.is_none());
    s.draw(Some("dictionary-fuzzy-retry-portrait.png"));
    let mut landscape = adopt(&mut s.app, ReadingViewport::LANDSCAPE, 3);
    let (panel, cancel) = s.app.fuzzy_retry_layout();
    let keyboard = Layout::new(1680, 1264, 4, 5).keyboard_area();
    assert!(panel.bottom() < keyboard.y && cancel.right() > WIDTH as i32);
    assert_eq!(s.app.selection, selected);
    capture(
        &s.app,
        &mut landscape,
        "landscape-dictionary-fuzzy-retry.png",
        false,
    );
    let go = key(&s.app, Key::Go, "Fuzzy search");
    let pixels = primitive_app::frame(&s.app, &mut landscape, false);
    let button_ink = go.inset(12);
    assert!(
        (button_ink.y..button_ink.bottom()).any(|y| {
            let row = (y * 1680) as usize;
            pixels[row + button_ink.x as usize..row + button_ink.right() as usize]
                .iter()
                .any(|&ink| ink < 48)
        }),
        "the document bitmap covered the fuzzy search key"
    );
    let delete = key(&s.app, Key::Delete, "Fuzzy search");
    tap(&mut s.app, delete);
    tap(&mut s.app, go);
    assert!(s.app.spelling_lookup.is_some());
    assert_eq!(s.app.definition_word, "beacno");
    assert!(!s.app.fuzzy_search_enabled());
    finish_fuzzy_retry(&mut s.app);
    assert_eq!(s.app.definitions[0].word, "beacon");
    assert!(s.app.dictionary_navigation.trail.is_empty());
    s.back();
    assert_eq!(s.app.screen, Screen::Book);
    assert_eq!(s.app.current_history_location(), original);
    assert_eq!(s.app.selection, selected);

    s.app.look_up_selection().unwrap();
    assert_eq!(
        s.app.dictionary_navigation.view.query_editing,
        Some(QueryEdit::FuzzyRetry)
    );
    s.tap(s.app.fuzzy_retry_layout().1);
    assert_eq!(s.app.current_history_location(), original);
    assert_eq!(s.app.selection, selected);
}

#[test]
fn fuzzy_retry_exhaustion_and_cancel_restore_the_typed_editor() {
    use primitive_ui::Key;

    let mut s = Simulation::new();
    s.app
        .change_source(SourceAction::DefaultFuzzySearch)
        .unwrap();
    s.app.show(Screen::DictionaryEntry);
    s.app.editor.text = "zzzzzzzzzzzz".chars().collect();
    s.app.editor.caret = 2;
    let original = s.app.editor.clone();
    s.tap_keyboard_key(Key::Go, "Look up");
    assert_eq!(
        s.app.dictionary_navigation.view.query_editing,
        Some(QueryEdit::FuzzyRetry)
    );
    assert_eq!(s.app.editor.string(), original.string());
    s.tap_keyboard_key(Key::Go, "Fuzzy search");
    finish_fuzzy_retry(&mut s.app);
    assert!(s.app.definitions.is_empty());
    assert!(s.app.dictionary_navigation.view.query_editing.is_none());
    assert!(s.app.dictionary_navigation.trail.is_empty());
    s.back();
    assert_eq!(s.app.screen, Screen::DictionaryEntry);
    assert_eq!(s.app.editor, original);
    assert_eq!(s.app.lookup_history.dictionary.len(), 1);
    assert_eq!(s.app.lookup_history.dictionary[0].word(), original.string());

    s.tap_keyboard_key(Key::Go, "Look up");
    assert_eq!(s.app.input(Input::PageBack), Change::Partial);
    assert_eq!(s.app.screen, Screen::DictionaryEntry);
    assert_eq!(s.app.editor, original);
    s.app.look_up("読めなかった").unwrap();
    assert!(s.app.dictionary_navigation.view.query_editing.is_none());
    assert!(s.app.spelling_lookup.is_none());
    s.back();

    s.app.open_sources().unwrap();
    for index in 0..s.app.installed_dictionaries.len() {
        s.app.change_source(SourceAction::Open(index)).unwrap();
        s.app.change_source(SourceAction::Toggle).unwrap();
    }
    s.app.show(Screen::DictionaryEntry);
    s.app.look_up("beacno").unwrap();
    assert!(s.app.dictionary_navigation.view.query_editing.is_none());
    assert!(s.app.spelling_lookup.is_none());
    assert!(s.app.definitions.is_empty());
}

fn finish_fuzzy_retry(app: &mut Reader) {
    assert!(app.spelling_lookup.is_some());
    let deadline = Instant::now() + Duration::from_secs(10);
    while app.spelling_lookup.is_some() && Instant::now() < deadline {
        app.tick(Instant::now());
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(app.spelling_lookup.is_none(), "the spelling retry stalled");
}

#[test]
fn selection_viewport_epub_dictionary_uses_real_lookup_edit_and_held_return() {
    use crate::app::selection_viewport_tests::{adopt, capture, key, press, tap};
    use crate::session::ReadingViewport;
    use primitive_ui::Key;

    let mut s = Simulation::new();
    s.open_epub_selection();
    let original = s.app.current_history_location();
    let selected = s.app.selection.clone();
    let portrait = s.draw(None);
    let mut landscape = adopt(&mut s.app, ReadingViewport::LANDSCAPE, 3);
    let action = s.app.selection_button(SelectionAction::Dictionary);
    press(&s.app, &mut landscape, action, false);
    capture(
        &s.app,
        &mut landscape,
        "landscape-selection-actions.png",
        false,
    );
    tap(&mut s.app, action);
    assert_eq!(s.app.screen, Screen::Definition);
    assert_eq!(s.app.definition_word, "the");
    assert!(!s.app.definitions.is_empty());
    let (popup, close, _) = s.app.definition_layout();
    assert!(popup.bottom() < 1264 && close.right() > WIDTH as i32);
    let original_night_pages = s.app.controls.night_pages;
    s.app.controls.night_pages = true;
    press(&s.app, &mut landscape, close, true);
    capture(
        &s.app,
        &mut landscape,
        "landscape-dictionary-dark.png",
        true,
    );
    s.app.controls.night_pages = original_night_pages;

    let edit = definition_edit_button(popup, s.app.definitions.len() > 1);
    for dark in [false, true] {
        press(&s.app, &mut landscape, edit, dark);
        press(
            &s.app,
            &mut landscape,
            definition_title_area(popup, edit),
            dark,
        );
        press(
            &s.app,
            &mut landscape,
            definition_results_button(popup),
            dark,
        );
    }
    tap(&mut s.app, edit);
    assert!(s.app.dictionary_editor_fullscreen());
    let delete = key(&s.app, Key::Delete, "Look up");
    press(&s.app, &mut landscape, delete, false);
    tap(&mut s.app, delete);
    let back = s.app.reading_editor_back();
    assert!(back.x > WIDTH as i32);
    tap(&mut s.app, back);
    assert!(!s.app.dictionary_editor_fullscreen());

    s.hold_back();
    assert_eq!(s.app.screen, Screen::Book);
    assert_eq!(s.app.selection, selected);
    assert_eq!(s.app.current_history_location(), original);
    let mut restored = adopt(&mut s.app, ReadingViewport::PORTRAIT, 4);
    assert!(primitive_app::frame(&s.app, &mut restored, false) == portrait);
}

#[test]
fn one_query_preset_typed_landscape_keeps_defaults_and_nested_result_scope() {
    use crate::app::selection_viewport_tests::{adopt, capture, key};
    use crate::session::ReadingViewport;
    use primitive_ui::Key;

    let mut s = Simulation::new();
    s.open_epub_selection();
    s.app.refresh_installed_dictionaries().unwrap();
    let coastal = s.app.installed_dictionaries[0].path.clone();
    let field = s.app.installed_dictionaries[1].path.clone();
    let mut settings = s.app.dictionary_settings.clone();
    settings.disabled = vec![field.clone()];
    settings.presets = serde_json::from_value(serde_json::json!({
        "Coastal vocabulary": [coastal],
        "English usage": [coastal, field],
        "Field glossary": [field],
        "Harbour reading": [field],
        "Navigation history": [coastal],
        "Shore notes": [field],
    }))
    .unwrap();
    s.app.save_source_preferences(settings).unwrap();
    let stored = fs::read(&s.app.dictionary_preference).unwrap();
    let origin = s.app.current_history_location();
    let selection = s.app.selection.clone();
    s.app.show(Screen::DictionaryEntry);
    let mut landscape = adopt(&mut s.app, ReadingViewport::LANDSCAPE, 1);
    s.app.editor.text = "the".chars().collect();
    s.app.editor.caret = 1;
    let typed = s.app.editor.clone();

    s.tap(s.app.lookup_preset_button().unwrap());
    capture(
        &s.app,
        &mut landscape,
        "landscape-one-query-dictionary-preset.png",
        false,
    );
    capture(
        &s.app,
        &mut landscape,
        "landscape-one-query-dictionary-preset-dark.png",
        true,
    );
    s.tap(s.app.preset_picker_layout(0).close());
    assert_eq!(s.app.screen, Screen::DictionaryEntry);
    assert_eq!(s.app.editor, typed);
    assert_eq!(s.app.lookup_sources("the").unwrap()[0].source, coastal);
    s.tap(s.app.lookup_preset_button().unwrap());
    assert_eq!(s.app.input(Input::PageForward), Change::Partial);
    s.tap(s.app.preset_picker_layout(1).row(0));
    assert_eq!(s.app.screen, Screen::Definition);
    assert_eq!(s.app.definitions.len(), 2);
    assert!(s.app.definitions.iter().all(|entry| entry.source == field));
    s.tap(definition_results_button(s.app.definition_layout().0));
    s.tap(definition_result_row(s.app.definition_layout().0, 1));
    let popup = s.app.definition_layout().0;
    s.tap(definition_edit_button(popup, true));
    s.app.editor.text = "beacon".chars().collect();
    s.tap(key(&s.app, Key::Go, "Look up"));
    assert_eq!(s.app.definitions.len(), 1);
    assert_eq!(s.app.definitions[0].source, field);
    s.back();
    assert_eq!(s.app.list_page, 1);
    s.back();
    assert_eq!(s.app.screen, Screen::DictionaryEntry);
    assert_eq!(s.app.editor, typed);
    assert_eq!(s.app.current_history_location(), origin);
    assert_eq!(s.app.selection, selection);
    assert_eq!(fs::read(&s.app.dictionary_preference).unwrap(), stored);
    s.tap(key(&s.app, Key::Go, "Look up"));
    assert_eq!(s.app.definitions.len(), 1);
    assert_eq!(s.app.definitions[0].source, coastal);
}

#[test]
fn one_query_preset_pdf_retry_filters_worker_and_preserves_book_choices() {
    use crate::library::DictionaryFuzzySearch;
    use primitive_ui::Key;

    let mut s = Simulation::new();
    let path = s.fixture.root.join("Coast.pdf");
    fs::write(&path, crate::fixed::tests::document()).unwrap();
    s.app.open_path(&path).unwrap();
    s.app.refresh_installed_dictionaries().unwrap();
    let coastal = s.app.installed_dictionaries[0].path.clone();
    let field = s.app.installed_dictionaries[1].path.clone();
    let mut settings = s.app.dictionary_settings.clone();
    settings.disabled = vec![coastal.clone()];
    settings.presets = serde_json::from_value(serde_json::json!({
        "Coastal only": [coastal, "missing.ifo"],
        "Field only": [field],
    }))
    .unwrap();
    s.app.save_source_preferences(settings).unwrap();
    s.app.change_source(SourceAction::BookFuzzySearch).unwrap();
    assert!(!s.app.fuzzy_search_enabled());
    let stored = fs::read(&s.app.dictionary_preference).unwrap();
    let origin = s.app.current_history_location();
    let reading = &s.app.fixed.as_ref().unwrap().reading;
    let words = reading.page_text(0).unwrap();
    let (size, viewport) = reading.page_viewport().unwrap();
    let point = words.words[0]
        .bounds
        .in_viewport(size, viewport)
        .unwrap()
        .center();
    s.app.input(Input::LongTap(point.x as f32, point.y as f32));
    let original = s.app.pdf_selection.as_ref().unwrap();
    assert_eq!(original.text(), "PDF");
    let saved = (original.page(), original.bounds().collect::<Vec<_>>());

    s.tap(s.app.selection_button(SelectionAction::Dictionary));
    assert_eq!(
        s.app.dictionary_navigation.view.query_editing,
        Some(QueryEdit::FuzzyRetry)
    );
    s.tap(s.app.lookup_preset_button().unwrap());
    s.tap(s.app.preset_picker_layout(0).row(0));
    assert_eq!(s.app.definitions[0].source, coastal);
    s.back();
    assert_eq!(s.app.screen, Screen::Fixed);
    let restored = s.app.pdf_selection.as_ref().unwrap();
    assert_eq!(
        (restored.page(), restored.bounds().collect::<Vec<_>>()),
        saved
    );
    assert_eq!(s.app.current_history_location(), origin);

    s.app.show(Screen::DictionaryEntry);
    s.app.editor.text = "beacno".chars().collect();
    s.tap(s.app.lookup_preset_button().unwrap());
    s.tap(s.app.preset_picker_layout(0).row(0));
    assert_eq!(
        s.app.dictionary_navigation.view.query_editing,
        Some(QueryEdit::FuzzyRetry)
    );
    s.tap_keyboard_key(Key::Go, "Fuzzy search");
    finish_fuzzy_retry(&mut s.app);
    assert_eq!(s.app.definitions.len(), 1);
    assert_eq!(s.app.definitions[0].source, coastal);
    s.back();

    s.tap(s.app.lookup_preset_button().unwrap());
    s.tap(s.app.preset_picker_layout(0).row(0));
    s.tap_keyboard_key(Key::Go, "Fuzzy search");
    assert!(s.app.spelling_lookup.is_some());
    s.back();
    assert!(s.app.spelling_lookup.is_none());
    s.app.editor.text = "beacon".chars().collect();
    s.tap_keyboard_key(Key::Go, "Look up");
    assert_eq!(s.app.definitions[0].source, field);
    assert_eq!(
        s.app
            .poll_spelling_lookup(Instant::now() + Duration::from_secs(1)),
        None
    );
    assert_eq!(s.app.definitions[0].source, field);
    assert_eq!(fs::read(&s.app.dictionary_preference).unwrap(), stored);
    let book = s.app.library.state(s.app.open_book_id().unwrap()).unwrap();
    assert_eq!(
        book.dictionary_fuzzy_search,
        DictionaryFuzzySearch::Disabled
    );
}

#[test]
fn dictionary_grouped_results_keep_separate_pages_and_nested_epub_position() {
    let mut s = Simulation::new();
    let dictionaries = s.fixture.root.join("dictionaries");
    fs::remove_dir_all(&dictionaries).unwrap();
    fs::create_dir(&dictionaries).unwrap();
    write_dictionary(
        &dictionaries,
        "Coastal glossary",
        "sametypesequence=m\n",
        &[
            (
                "The",
                b"A definite article used for an identified landmark.",
            ),
            ("The", b"Used before the established name of a vessel."),
            ("The", b"Used to distinguish one point on a chart."),
            ("The", b"Used in references to a known place or thing."),
            ("The", b"Used with some names of rivers and seas."),
            ("The", b"Used in a comparison to specify a measurement."),
        ],
    );
    for name in [
        "Field notes",
        "Harbour glossary",
        "Island terms",
        "Marine handbook",
        "Pilot's glossary",
        "Seafarer's guide",
    ] {
        write_dictionary(
            &dictionaries,
            name,
            "sametypesequence=m\n",
            &[("The", b"A word identifying a known object.")],
        );
    }
    s.app = Reader::open(
        &s.fixture.root,
        &s.fixture.state,
        vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")],
    )
    .unwrap();
    s.app.controls.dictionary_on_single_word = Some(false);

    s.open_epub_selection();
    let location = s.app.current_history_location();
    let selection = s.app.selection.clone();
    let passage = s.draw(None);
    s.tap(s.app.selection_button(SelectionAction::Dictionary));
    assert_eq!(s.app.definitions.len(), 12);

    s.tap(definition_results_button(s.app.definition_layout().0));
    assert_eq!(
        s.app.dictionary_navigation.view.results.active,
        Some(Menu::Flat)
    );
    assert_eq!(s.app.input(Input::PageForward), Change::Partial);
    s.tap(definition_actions(s.app.definition_layout().0)[1]);
    assert_eq!(
        s.app.dictionary_navigation.view.results.active,
        Some(Menu::Sources)
    );
    s.draw(Some("dictionary-grouped-sources.png"));

    assert_eq!(s.app.input(Input::PageForward), Change::Partial);
    assert_eq!(
        s.app.dictionary_navigation.view.results.page(Menu::Sources),
        Some(1)
    );
    let last = definition_result_row(s.app.definition_layout().0, 1);
    s.tap(result_menus::detail_button(last));
    assert_eq!(
        s.app.definitions[s.app.list_page].dictionary,
        "Seafarer's guide"
    );
    assert_eq!(s.app.dictionary_navigation.view.results.active, None);

    let choose = definition_results_button(s.app.definition_layout().0);
    let x = (choose.x + choose.w / 2) as f32;
    let y = (choose.y + choose.h / 2) as f32;
    assert_eq!(s.app.input(Input::HoldStart(x, y)), Change::None);
    assert_eq!(
        s.app.input(Input::HoldRelease {
            start_x: x,
            start_y: y,
            x,
            y,
            held_ms: 800
        }),
        Change::Partial
    );
    assert_eq!(
        s.app.dictionary_navigation.view.results.page(Menu::Sources),
        Some(1)
    );
    assert_eq!(s.app.input(Input::PageBack), Change::Partial);
    s.tap(result_menus::detail_button(definition_result_row(
        s.app.definition_layout().0,
        0,
    )));
    let source = Menu::Source(0);
    assert_eq!(
        s.app.dictionary_navigation.view.results.active,
        Some(source)
    );
    assert_eq!(s.app.input(Input::PageForward), Change::Partial);
    let child_frame = s.draw(Some("dictionary-grouped-senses.png"));

    assert_eq!(
        s.hold(definition_result_row(s.app.definition_layout().0, 0)),
        Change::Partial
    );
    assert_eq!(s.app.definition_word, "The");
    assert_eq!(s.app.dictionary_navigation.trail.len(), 1);
    assert_eq!(s.app.dictionary_navigation.view.results.active, None);
    s.draw(Some("dictionary-grouped-nested-lookup.png"));
    s.back();
    assert_eq!(
        s.app.dictionary_navigation.view.results.active,
        Some(source)
    );
    assert_eq!(
        s.app.dictionary_navigation.view.results.page(source),
        Some(1)
    );
    assert_eq!(s.draw(None), child_frame);
    assert_eq!(s.app.current_history_location(), location);
    assert_eq!(s.app.selection, selection);

    s.back();
    assert_eq!(
        s.app.dictionary_navigation.view.results.active,
        Some(Menu::Sources)
    );
    s.tap(definition_actions(s.app.definition_layout().0)[1]);
    assert_eq!(
        s.app.dictionary_navigation.view.results.page(Menu::Flat),
        Some(1)
    );
    s.tap(definition_actions(s.app.definition_layout().0)[1]);
    s.tap(result_menus::detail_button(definition_result_row(
        s.app.definition_layout().0,
        0,
    )));
    assert_eq!(
        s.app.dictionary_navigation.view.results.page(source),
        Some(1)
    );

    s.tap(definition_result_row(s.app.definition_layout().0, 0));
    assert_eq!(s.app.list_page, 5);
    assert_eq!(s.app.dictionary_navigation.view.results.active, None);
    assert_eq!(
        s.app.definitions[s.app.list_page].text,
        "Used in a comparison to specify a measurement."
    );

    assert_eq!(
        s.hold(definition_results_button(s.app.definition_layout().0)),
        Change::Partial
    );
    s.tap(definition_result_row(s.app.definition_layout().0, 0));
    assert_eq!(s.app.list_page, 0);
    s.back();
    assert_eq!(s.app.screen, Screen::Book);
    assert_eq!(s.app.current_history_location(), location);
    assert_eq!(s.app.selection, selection);
    assert_eq!(s.draw(None), passage);
}

#[test]
fn dictionary_grouped_results_visible_lookup_and_outside_back_keep_pdf_selection() {
    let mut s = Simulation::new();
    write_dictionary(
        &s.fixture.root.join("dictionaries"),
        "Technical glossary",
        "sametypesequence=m\n",
        &[
            ("PDF", b"A format for distributing fixed-layout pages."),
            ("PDF", b"A portable document container."),
        ],
    );
    s.app = Reader::open(
        &s.fixture.root,
        &s.fixture.state,
        vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")],
    )
    .unwrap();
    s.app.controls.dictionary_on_single_word = Some(false);
    let path = s.fixture.root.join("Fixed layout terms.pdf");
    fs::write(&path, crate::fixed::tests::document()).unwrap();
    s.app.open_path(&path).unwrap();
    let reading = &s.app.fixed.as_ref().unwrap().reading;
    let words = reading.page_text(0).unwrap();
    let (size, viewport) = reading.page_viewport().unwrap();
    let point = words.words[0]
        .bounds
        .in_viewport(size, viewport)
        .unwrap()
        .center();
    s.app.input(Input::LongTap(point.x as f32, point.y as f32));
    let selection = s.app.pdf_selection.as_ref().unwrap().highlight().clone();
    let location = s.app.current_history_location();

    s.tap(s.app.selection_button(SelectionAction::Dictionary));
    assert_eq!(
        s.hold(definition_results_button(s.app.definition_layout().0)),
        Change::Partial
    );
    s.tap(result_menus::detail_button(definition_result_row(
        s.app.definition_layout().0,
        1,
    )));
    assert_eq!(
        s.app.dictionary_navigation.view.results.active,
        Some(Menu::Source(1))
    );
    s.draw_in_theme(Some("pdf-dictionary-grouped-results-dark.png"), true);
    s.tap(result_menus::lookup_button(definition_result_row(
        s.app.definition_layout().0,
        0,
    )));
    assert_eq!(s.app.definition_word, "PDF");
    assert_eq!(s.app.dictionary_navigation.trail.len(), 1);
    s.back();
    assert_eq!(
        s.app.dictionary_navigation.view.results.active,
        Some(Menu::Source(1))
    );
    assert_eq!(s.app.input(Input::Tap(4.0, 4.0)), Change::Partial);
    assert_eq!(
        s.app.dictionary_navigation.view.results.active,
        Some(Menu::Sources)
    );
    assert_eq!(s.app.input(Input::Tap(4.0, 4.0)), Change::Partial);
    assert_eq!(s.app.dictionary_navigation.view.results.active, None);
    s.back();
    assert_eq!(s.app.screen, Screen::Fixed);
    assert_eq!(s.app.current_history_location(), location);
    assert_eq!(
        s.app.pdf_selection.as_ref().unwrap().highlight(),
        &selection
    );
}

#[test]
fn dictionary_grouped_results_opens_a_wider_row_for_a_clipped_single_headword() {
    let mut s = Simulation::new();
    let root = s.fixture.root.join("dictionaries/Unabridged edition");
    fs::create_dir(&root).unwrap();
    write_dictionary(
        &root,
        "Coastal vocabulary",
        "sametypesequence=m\n",
        &[(
            "Portable Document Format reference manual",
            b"A specification of the page format.",
        )],
    );
    crate::dictionary::tests::write_synonyms(&root, "Coastal vocabulary", &[("PDF", 0)]);
    s.app = Reader::open(
        &s.fixture.root,
        &s.fixture.state,
        vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")],
    )
    .unwrap();
    s.app.look_up("PDF").unwrap();
    assert_eq!(s.app.definitions.len(), 2);
    assert_eq!(
        s.app.definitions[0].dictionary,
        s.app.definitions[1].dictionary
    );
    assert_ne!(s.app.definitions[0].source, s.app.definitions[1].source);
    let unabridged = s
        .app
        .definitions
        .iter()
        .position(|result| result.source.starts_with("Unabridged edition"))
        .unwrap();
    assert_eq!(
        s.hold(definition_results_button(s.app.definition_layout().0)),
        Change::Partial
    );
    s.draw(None);
    s.tap(result_menus::detail_button(definition_result_row(
        s.app.definition_layout().0,
        unabridged,
    )));
    assert_eq!(
        s.app.dictionary_navigation.view.results.active,
        Some(Menu::Source(unabridged))
    );
    s.draw(None);
    s.tap(definition_result_row(s.app.definition_layout().0, 0));
    assert_eq!(s.app.list_page, unabridged);
    assert_eq!(
        s.app.definitions[unabridged].word,
        "Portable Document Format reference manual"
    );
}

#[test]
fn html_dictionary_with_stylesheet_list_quote_and_image_matches_the_pinned_popup() {
    // The same entry was looked up in the pinned KOReader runtime (2026-12-19):
    // lower-roman markers from the dictionary's .css, an italic quote, a grey
    // italic part of speech and a res/ image.
    let mut simulation = Simulation::new();
    let root = simulation.fixture.root.join("dictionaries");
    let html = concat!(
        "<p><b>harbour</b> <span class=\"pos\">noun</span></p>",
        "<ol><li>A sheltered stretch of water where ships can stay.</li>",
        "<li>A place of <i>refuge</i> or safety.</li></ol>",
        "<blockquote class=\"ex\">The boats waited in the harbour until the storm passed.</blockquote>",
        "<p><img src=\"tide.png\"/></p>",
        "<p class=\"note\">See also: <a href=\"bword://haven\">haven</a>.</p>",
    );
    write_dictionary(
        &root,
        "Tidal glossary",
        "sametypesequence=h\n",
        &[
            ("harbour", html.as_bytes()),
            ("haven", b"<p>A safe place.</p>"),
        ],
    );
    std::fs::write(
        root.join("Tidal glossary.css"),
        ".pos { font-style: italic; color: #666666; }\nol { list-style-type: lower-roman; }\n.ex { font-style: italic; }\n.note { text-align: right; }\n",
    )
    .unwrap();
    std::fs::create_dir_all(root.join("res")).unwrap();
    let mut picture = image::GrayImage::from_pixel(240, 90, image::Luma([255]));
    for x in 0..240 {
        for y in [0, 1, 88, 89] {
            picture.put_pixel(x, y, image::Luma([0]));
        }
    }
    for y in 0..90 {
        for x in [0, 1, 238, 239] {
            picture.put_pixel(x, y, image::Luma([0]));
        }
    }
    picture.save(root.join("res/tide.png")).unwrap();

    simulation.app.look_up("harbour").unwrap();
    simulation.draw(Some("dictionary-html-stylesheet-image.png"));
    let rows = article_layout(
        &mut simulation.canvas,
        &simulation.app.definitions[0],
        400,
        DefinitionTypography(font_size::DEFAULT),
    );
    let markers: Vec<_> = rows.iter().filter_map(|line| line.marker).collect();
    assert_eq!(
        markers,
        [
            dictionary::article::Marker::LowerRoman(1),
            dictionary::article::Marker::LowerRoman(2),
        ]
    );
    assert!(rows.iter().any(|line| line.image.is_some()));
    // The test canvas has one regular face, so check the styles on the rows.
    let italic = |line: &TextLine| line.italic || line.inline_italics.iter().any(|(_, on)| *on);
    let bold = |line: &TextLine| line.bold || line.inline_weights.iter().any(|(_, on)| *on);
    assert!(rows.iter().filter(|line| italic(line)).count() >= 3);
    assert!(bold(&rows[0]));
}

#[test]
fn tapping_the_popup_title_toggles_this_books_preferred_dictionary_like_koreader() {
    let mut s = Simulation::new();
    let book = s.fixture.root.join("Reading passage.txt");
    std::fs::write(&book, "The beacon marks the channel.\n").unwrap();
    s.app.open_path(&book).unwrap();
    write_dictionary(
        &s.fixture.root.join("dictionaries"),
        "Harbour glossary",
        "sametypesequence=m\n",
        &[("beacon", b"A signal light.")],
    );
    s.app.look_up("beacon").unwrap();
    let id = s.app.open_book_id().unwrap();
    let (popup, _, _) = s.app.definition_layout();
    let edit = definition_edit_button(popup, s.app.definitions.len() > 1);
    let title = definition_title_area(popup, edit);
    let (x, y) = ((title.x + 40) as f32, (title.y + title.h / 2) as f32);

    let shown = s.app.definitions[s.app.list_page].dictionary.clone();
    s.app.input(Input::Tap(x, y));
    let path = s
        .app
        .dictionaries
        .installed()
        .unwrap()
        .into_iter()
        .find(|dictionary| dictionary.title == shown)
        .unwrap()
        .path;
    assert_eq!(
        s.app.library.state(id).unwrap().preferred_dictionaries,
        [path]
    );
    assert_eq!(
        s.app.notice.as_deref(),
        Some(format!("{shown} is now the preferred dictionary for this document.").as_str())
    );
    s.app.input(Input::Tap(x, y));
    assert!(
        s.app
            .library
            .state(id)
            .unwrap()
            .preferred_dictionaries
            .is_empty()
    );
    assert_eq!(
        s.app.notice.as_deref(),
        Some(format!("{shown} is no longer a preferred dictionary for this document.").as_str())
    );
}

#[test]
fn dictionary_popup_offers_follow_link_for_a_linked_word_like_koreader() {
    let fixture = Fixture::new();
    let fonts = vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")];
    let mut app = Reader::open(&fixture.root, &fixture.state, fonts).unwrap();
    app.open_path(&fixture.book).unwrap();
    let (plain, linked) = {
        let reading = &app.active.as_ref().unwrap().reading;
        let start = reading.probe.fragment("tide-a").unwrap();
        let mut end = start.clone();
        end.offset += "The tide".len();
        let plain = reading.probe.select_range(&start, &end).unwrap();
        let (block, link) = reading
            .probe
            .source
            .blocks
            .iter()
            .find_map(|block| {
                block
                    .links
                    .iter()
                    .find(|link| link.href.contains("dusk.xhtml#door"))
                    .map(|link| (block, link))
            })
            .expect("fixture contains an in-book link to the next chapter");
        let start = reading.probe.anchor(block.key, link.bytes.start);
        let end = reading.probe.anchor(block.key, link.bytes.end);
        (plain, reading.probe.select_range(&start, &end).unwrap())
    };
    let word = crate::dictionary::clean_selection(&linked.text);
    std::fs::create_dir_all(fixture.root.join("dictionaries")).unwrap();
    write_dictionary(
        &fixture.root.join("dictionaries"),
        "Glossary",
        "sametypesequence=m\n",
        &[
            (word.as_str(), b"A linked definition."),
            ("The tide", b"Water."),
        ],
    );

    app.selection = Some(plain);
    app.look_up_selection().unwrap();
    let (popup, _, _) = app.definition_layout();
    assert!(
        app.definition_button_grid(popup)
            .items
            .iter()
            .all(|(button, _)| *button != Button::FollowLink)
    );
    app.return_from_definition(true);

    app.selection = Some(linked);
    app.look_up_selection().unwrap();
    assert_eq!(app.screen, Screen::Definition);
    let (popup, _, _) = app.definition_layout();
    let grid = app.definition_button_grid(popup);
    let (_, link) = *grid
        .items
        .iter()
        .find(|(button, _)| *button == Button::FollowLink)
        .expect("a linked word adds the Follow link row");
    assert!(
        grid.items
            .iter()
            .all(|(button, rect)| *button == Button::FollowLink || rect.bottom() <= link.y),
        "KOReader appends the link row below the configured rows"
    );
    assert!(link.bottom() <= popup.bottom());
    assert_ne!(
        app.input(Input::Tap(
            (link.x + link.w / 2) as f32,
            (link.y + link.h / 2) as f32
        )),
        Change::None
    );
    assert_eq!(app.screen, Screen::Book);
    assert_eq!(app.active.as_ref().unwrap().reading.chapter, 1);
    assert!(app.selection.is_none());
}

#[test]
fn dictionary_popup_moves_when_dragged_by_its_title_like_koreader() {
    let fixture = Fixture::new();
    let fonts = vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")];
    let mut app = Reader::open(&fixture.root, &fixture.state, fonts).unwrap();
    app.open_path(&fixture.book).unwrap();
    std::fs::create_dir_all(fixture.root.join("dictionaries")).unwrap();
    write_dictionary(
        &fixture.root.join("dictionaries"),
        "Glossary",
        "sametypesequence=m\n",
        &[
            ("tide", b"The rise and fall of the sea."),
            ("sea", b"Salt water."),
        ],
    );
    app.look_up("tide").unwrap();
    let (before, _, _) = app.definition_layout();
    // A swipe in the body turns results; one on the title moves the popup.
    let title_y = (before.y + DEFINITION_TOP / 2) as f32;
    assert_eq!(
        app.input(Input::Swipe {
            dx: 0.0,
            dy: -120.0,
            start_y: title_y
        }),
        Change::Full
    );
    let (moved, _, _) = app.definition_layout();
    assert_eq!(moved.y, (before.y - 120).max(0));
    assert_eq!((moved.w, moved.h), (before.w, before.h));
    // It stays on screen however far it is dragged.
    app.input(Input::Swipe {
        dx: 0.0,
        dy: -5000.0,
        start_y: (moved.y + 10) as f32,
    });
    assert_eq!(app.definition_layout().0.y, 0);
    // A nested lookup keeps the place; a new lookup from the page starts fresh.
    app.look_up("sea").unwrap();
    assert_eq!(app.definition_layout().0.y, 0);
    app.return_from_definition(true);
    app.look_up("tide").unwrap();
    assert_eq!(app.definition_layout().0, before);
}

#[test]
fn holding_and_dragging_across_definition_words_looks_up_the_phrase_like_koreader() {
    let mut s = Simulation::new();
    write_dictionary(
        &s.fixture.root.join("dictionaries"),
        "Phrases",
        "sametypesequence=m\n",
        &[("light or marker", b"A phrase from the definition.")],
    );
    s.app.look_up("beacon").unwrap();
    let index = s
        .app
        .definitions
        .iter()
        .position(|result| result.text.contains("light or marker"))
        .unwrap();
    s.app.list_page = index;
    s.draw(None);
    let (popup, _, rows) = s.app.definition_layout();
    let text = s.app.definitions[index].text.clone();
    let rect = body(popup);
    let point = |app: &Reader, word: &str| {
        let view = &app.dictionary_navigation.view;
        view.layout
            .get()
            .unwrap()
            .iter()
            .skip(view.first_line(i32::try_from(rows).unwrap()))
            .take(rows)
            .enumerate()
            .find_map(|(row, line)| {
                let (_, left, right) = line
                    .words
                    .get()?
                    .iter()
                    .find(|(bytes, _, _)| &text[bytes.clone()] == word)?;
                Some((
                    (line.bounds(rect).x + (left + right) / 2) as f32,
                    (rect.y + row as i32 * LINE + LINE / 2) as f32,
                ))
            })
            .unwrap_or_else(|| panic!("{word} is shown"))
    };
    let (start_x, start_y) = point(&s.app, "light");
    let (x, y) = point(&s.app, "marker");
    s.app.input(Input::HoldRelease {
        start_x,
        start_y,
        x,
        y,
        held_ms: 900,
    });
    assert_eq!(s.app.screen, Screen::Definition);
    assert_eq!(s.app.definition_word, "light or marker");
    assert!(
        s.app.definitions[0]
            .text
            .contains("A phrase from the definition.")
    );
}

#[test]
fn a_due_vocabulary_word_can_be_reviewed_from_its_definition_like_koreader() {
    let mut s = Simulation::new();
    let at = crate::app::vocabulary::now();
    s.app
        .update_lookup_history(|h| {
            h.review
                .remember("beacon", Default::default(), at.saturating_sub(600));
        })
        .unwrap();
    s.app.show(Screen::Vocabulary);
    s.app
        .vocabulary_command(crate::app::vocabulary::Command::LookUpListed(
            "beacon".into(),
        ))
        .unwrap();
    assert_eq!(s.app.screen, Screen::Definition);
    let (popup, _, _) = s.app.definition_layout();
    let grid = s.app.definition_button_grid(popup);
    let got = grid
        .items
        .iter()
        .find(|(button, _)| *button == Button::ReviewGotIt)
        .map(|(_, rect)| *rect)
        .expect("a due word offers Got it");
    assert!(
        grid.items
            .iter()
            .any(|(button, _)| *button == Button::ReviewForgot)
    );
    s.tap(got);
    assert_eq!(s.app.screen, Screen::Vocabulary);
    let entry = &s.app.lookup_history.review.words["beacon"];
    assert_eq!(entry.streak, 1);
    assert!(entry.due_at.unwrap() > at);
    // Not due any more: a new lookup from the list has no review row.
    s.app
        .vocabulary_command(crate::app::vocabulary::Command::LookUpListed(
            "beacon".into(),
        ))
        .unwrap();
    let (popup, _, _) = s.app.definition_layout();
    assert!(
        s.app
            .definition_button_grid(popup)
            .items
            .iter()
            .all(|(button, _)| *button != Button::ReviewGotIt)
    );
}
