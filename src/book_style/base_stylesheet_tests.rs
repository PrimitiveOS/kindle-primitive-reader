use super::*;
use std::collections::BTreeSet;

fn styled(markup: &str, selection: crate::BaseStylesheet) -> (Source, Vec<Style>) {
    let source = Source::parse(markup).unwrap();
    let mut book = Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
    let chapter = book.chapters[0].href.clone();
    let mut fonts =
        crate::font_context(&[crate::test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap();
    let styles = BookStyle::load_with_base(
        &mut book,
        &chapter,
        &source,
        &mut fonts,
        crate::Settings {
            base_stylesheet: selection,
            ..Default::default()
        },
    )
    .compute(&source.elements);
    (source, styles)
}

fn styled_without_publisher(
    markup: &str,
    selection: crate::BaseStylesheet,
) -> (Source, Vec<Style>) {
    let source = Source::parse(markup).unwrap();
    let mut book = Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
    let chapter = book.chapters[0].href.clone();
    let mut fonts =
        crate::font_context(&[crate::test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap();
    let styles = BookStyle::load_with_base(
        &mut book,
        &chapter,
        &source,
        &mut fonts,
        crate::Settings {
            publisher_styles: false,
            base_stylesheet: selection,
            ..Default::default()
        },
    )
    .compute(&source.elements);
    (source, styles)
}

fn element<'a>(source: &Source, styles: &'a [Style], id: &str) -> &'a Style {
    &styles[source
        .elements
        .iter()
        .position(|element| element.id.as_deref() == Some(id))
        .unwrap()]
}

#[test]
fn auto_uses_epub_traditional_style_and_none_adds_no_selected_stylesheet_rules() {
    let markup = "<html><body><p id='prose'>A paragraph.</p></body></html>";
    let (source, auto) = styled(markup, crate::BaseStylesheet::Auto);
    let (none_source, none) = styled(markup, crate::BaseStylesheet::None);
    assert_eq!(
        element(&source, &auto, "prose").alignment,
        Some(Alignment::Justify)
    );
    assert_eq!(
        element(&source, &auto, "prose")
            .text_indent
            .pixels(500, 20.0),
        24.0
    );
    assert_eq!(element(&none_source, &none, "prose").alignment, None);
    assert_eq!(
        element(&none_source, &none, "prose")
            .text_indent
            .pixels(500, 20.0),
        0.0
    );
}

#[test]
fn auto_epub_headings_match_pinned_nested_scales_and_vertical_margins() {
    let markup = r#"<html><body><h1 id="root">Chapter title</h1><section><h1 id="one">Section one</h1><section><h1 id="two">Section two</h1><section><h1 id="three">Section three</h1><section><h1 id="four">Section four</h1><section><h1 id="five">Section five</h1></section></section></section></section></section><p id="prose">A paragraph.</p></body></html>"#;
    let (source, styles) = styled(markup, crate::BaseStylesheet::Auto);

    for (id, size_scale) in [
        ("root", 1.5),
        ("one", 1.4),
        ("two", 1.3),
        ("three", 1.2),
        ("four", 1.1),
        ("five", 1.0),
    ] {
        let heading = element(&source, &styles, id);
        assert_eq!(heading.size_scale, size_scale, "{id}");
        // The pinned epub.css sets no heading alignment: headings follow the
        // body (start-aligned, as the pinned runtime shows them).
        assert_ne!(
            heading.alignment,
            Some(parley::Alignment::Center),
            "{id} alignment"
        );
        assert_eq!(
            heading
                .vertical_margin
                .map(|margin| margin.pixels(500, 20.0)),
            [0.7 * size_scale * 20.0, 0.5 * size_scale * 20.0],
            "{id} margins"
        );
    }
    assert_eq!(
        element(&source, &styles, "prose")
            .vertical_margin
            .map(|margin| margin.pixels(500, 20.0)),
        [0.0, 0.0]
    );
}

#[test]
fn traditional_epub_quote_and_list_insets_follow_the_reading_direction() {
    let markup = r#"<html><body>
        <blockquote id="quote-ltr"><p>Left to right.</p></blockquote>
        <ul id="list-ltr"><li>Left to right.</li></ul>
        <blockquote id="quote-rtl" dir="rtl"><p>يمين إلى يسار.</p></blockquote>
        <ul id="list-rtl" dir="rtl"><li>يمين إلى يسار.</li></ul>
    </body></html>"#;

    for selection in [
        crate::BaseStylesheet::Auto,
        crate::BaseStylesheet::Traditional,
    ] {
        let (source, styles) = styled(markup, selection);
        let margin = |id: &str| {
            element(&source, &styles, id)
                .horizontal_margin
                .map(|edge| edge.length().pixels(500, 20.0))
        };
        assert_eq!(margin("quote-ltr"), [40.0, 20.0]);
        assert_eq!(margin("quote-rtl"), [20.0, 40.0]);
        assert_eq!(margin("list-ltr"), [20.0, 0.0]);
        assert_eq!(margin("list-rtl"), [0.0, 20.0]);
        assert_eq!(
            element(&source, &styles, "quote-ltr")
                .vertical_margin
                .map(|edge| edge.pixels(500, 20.0)),
            [10.0, 10.0]
        );
    }

    let (source, styles) = styled(markup, crate::BaseStylesheet::None);
    for id in ["quote-ltr", "quote-rtl", "list-ltr", "list-rtl"] {
        assert_eq!(
            element(&source, &styles, id)
                .horizontal_margin
                .map(|edge| edge.length().pixels(500, 20.0)),
            [0.0, 0.0],
            "None must not add a directional inset to {id}"
        );
    }
}

#[test]
fn traditional_epub_definition_lists_match_bold_terms_and_directional_insets() {
    let markup = r#"<html><body>
        <dl>
          <dt id="term">Term</dt>
          <dd id="definition-ltr">A left-to-right definition.</dd>
          <dd id="definition-rtl" dir="rtl">تعريف من اليمين إلى اليسار.</dd>
        </dl>
    </body></html>"#;

    for selection in [
        crate::BaseStylesheet::Auto,
        crate::BaseStylesheet::Traditional,
    ] {
        let (source, styles) = styled(markup, selection);
        let term = element(&source, &styles, "term");
        assert_eq!(term.font_weight.value(), 700.0);
        assert_eq!(term.vertical_margin[0].pixels(500, 20.0), 6.0);
        let inset = |id: &str| {
            element(&source, &styles, id)
                .horizontal_margin
                .map(|edge| edge.length().pixels(500, 20.0))
        };
        assert_eq!(inset("definition-ltr"), [26.0, 0.0]);
        assert_eq!(inset("definition-rtl"), [0.0, 26.0]);
    }

    let (source, styles) = styled(markup, crate::BaseStylesheet::None);
    assert_ne!(element(&source, &styles, "term").font_weight.value(), 700.0);
    assert_eq!(
        element(&source, &styles, "definition-ltr").horizontal_margin[0]
            .length()
            .pixels(500, 20.0),
        0.0
    );
}

#[test]
fn traditional_ua_horizontal_margins_remain_when_publisher_margins_are_ignored() {
    let markup = r#"<html><body>
        <blockquote id="quote">Quoted text.</blockquote>
        <ul id="list"><li>One item.</li></ul>
        <dl><dd id="definition">A definition.</dd></dl>
    </body></html>"#;
    let (source, styles) = styled(markup, crate::BaseStylesheet::Traditional);
    let pixels = |id: &str| {
        element(&source, &styles, id)
            .horizontal_margin
            .map(|edge| edge.length().pixels(500, 20.0))
    };

    assert_eq!(pixels("quote"), [40.0, 20.0]);
    assert_eq!(pixels("list"), [20.0, 0.0]);
    assert_eq!(pixels("definition"), [26.0, 0.0]);
    assert!(
        element(&source, &styles, "quote")
            .base_horizontal_margin
            .iter()
            .any(|active| *active)
    );
}

#[test]
fn auto_epub_links_use_pinned_navy_and_allow_publisher_color() {
    let markup = r##"<html><body><p><a id="link" href="#target">A link.</a></p></body></html>"##;
    let (source, styles) = styled(markup, crate::BaseStylesheet::Auto);
    assert_eq!(element(&source, &styles, "link").text_ink, Some(15));

    let publisher_color = r##"<html><head><style>a { color: #ffffff; }</style></head><body><p><a id="link" href="#target">A link.</a></p></body></html>"##;
    let (source, styles) = styled(publisher_color, crate::BaseStylesheet::Auto);
    assert_eq!(element(&source, &styles, "link").text_ink, Some(255));

    let (source, unstyled) = styled(markup, crate::BaseStylesheet::None);
    assert_eq!(element(&source, &unstyled, "link").text_ink, None);
}

#[test]
fn traditional_epub_preformatted_blocks_keep_the_pinned_vertical_space() {
    let markup = r#"<html><body><pre id="pre">first line
second line</pre><xmp id="xmp">legacy sample</xmp></body></html>"#;

    for selection in [
        crate::BaseStylesheet::Auto,
        crate::BaseStylesheet::Traditional,
    ] {
        let (source, styles) = styled(markup, selection);
        for id in ["pre", "xmp"] {
            let block = element(&source, &styles, id);
            assert_eq!(block.alignment, Some(Alignment::Left), "{id}");
            assert_eq!(
                block.vertical_margin.map(|edge| edge.pixels(500, 20.0)),
                [10.0, 10.0],
                "{id} vertical spacing"
            );
        }
    }

    let (source, styles) = styled(markup, crate::BaseStylesheet::None);
    for id in ["pre", "xmp"] {
        let block = element(&source, &styles, id);
        assert_eq!(block.alignment, None, "{id}");
        assert_eq!(
            block.vertical_margin.map(|edge| edge.pixels(500, 20.0)),
            [0.0, 0.0],
            "None must not add spacing to {id}"
        );
    }
}

#[test]
fn horizontal_rule_defaults_match_selected_html_styles_and_none_stays_unstyled() {
    let markup = "<html><body><hr id='rule'/></body></html>";
    let (source, styles) = styled(markup, crate::BaseStylesheet::Traditional);
    let rule = element(&source, &styles, "rule");
    assert_eq!(rule.image_height, None);
    assert_eq!(rule.background, None);
    let borders = rule.borders.as_ref().expect("Traditional hr uses a border");
    assert!(borders.iter().all(|edge| {
        edge.pattern == borders::Pattern::Solid && edge.width.box_pixels(500, 20.0) == 1.0
    }));
    assert_eq!(
        rule.vertical_margin.map(|margin| margin.pixels(500, 20.0)),
        [10.0, 10.0]
    );

    let (source, styles) = styled(markup, crate::BaseStylesheet::HtmlStandard);
    let rule = element(&source, &styles, "rule");
    assert_eq!(rule.image_height, None);
    assert_eq!(rule.background, None);
    let borders = rule.borders.as_ref().expect("HTML hr uses an inset border");
    assert!(borders.iter().all(|edge| {
        edge.pattern == borders::Pattern::Inset && edge.width.box_pixels(500, 20.0) == 1.0
    }));
    assert_eq!(
        rule.vertical_margin.map(|margin| margin.pixels(500, 20.0)),
        [10.0, 10.0]
    );

    let (source, styles) = styled(markup, crate::BaseStylesheet::None);
    let rule = element(&source, &styles, "rule");
    assert_eq!(rule.image_height, None);
    assert_eq!(rule.background, None);
    assert!(rule.borders.is_none());
    assert_eq!(
        rule.vertical_margin.map(|margin| margin.pixels(500, 20.0)),
        [0.0, 0.0]
    );
}

#[test]
fn txt_auto_indent_is_a_reader_default_when_publisher_styles_are_off() {
    let source = Source::parse_with_typography_and_ruby_and_text_layout(
        "<html><body><p>First row.<br/>Indented paragraph.</p></body></html>",
        None,
        true,
        &BTreeSet::new(),
        true,
        true,
        &BTreeSet::from([0]),
    )
    .unwrap();
    let mut book = Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
    let chapter = book.chapters[0].href.clone();
    let mut fonts =
        crate::font_context(&[crate::test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap();
    let styles = BookStyle::load_with_base(
        &mut book,
        &chapter,
        &source,
        &mut fonts,
        crate::Settings {
            publisher_styles: false,
            base_stylesheet: crate::BaseStylesheet::None,
            ..Default::default()
        },
    )
    .compute(&source.elements);
    let paragraph = &styles[source
        .elements
        .iter()
        .position(|element| element.tag == "p")
        .unwrap()];
    assert_eq!(paragraph.text_indent.pixels(500, 20.0), 24.0);
}

#[test]
fn txt_auto_hides_cre_end_of_line_hyphens_as_a_reader_default() {
    let source = Source::parse_with_typography_and_ruby_and_text_layout(
        "<html><body><p id='prose'>north<span id='hyphen' class='reader-txt-eol-hyphen'>-</span><br/>facing</p></body></html>",
        None,
        true,
        &BTreeSet::new(),
        true,
        true,
        &BTreeSet::new(),
    )
    .unwrap();
    assert!(source.blocks[0].text.contains("north- facing"));

    let mut book = Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
    let chapter = book.chapters[0].href.clone();
    let mut fonts =
        crate::font_context(&[crate::test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap();
    let styles = BookStyle::load_with_base(
        &mut book,
        &chapter,
        &source,
        &mut fonts,
        crate::Settings {
            publisher_styles: false,
            base_stylesheet: crate::BaseStylesheet::None,
            ..Default::default()
        },
    )
    .compute(&source.elements);

    assert_eq!(element(&source, &styles, "hyphen").display, Display::None);
}

#[test]
fn html_standard_uses_browser_paragraph_spacing_without_book_indentation() {
    let (source, styles) = styled(
        "<html><body><p id='prose'>A paragraph.</p></body></html>",
        crate::BaseStylesheet::HtmlStandard,
    );
    let paragraph = element(&source, &styles, "prose");
    assert_eq!(paragraph.alignment, None);
    assert_eq!(paragraph.text_indent.pixels(500, 20.0), 0.0);
    assert_eq!(
        paragraph.vertical_margin.map(|edge| edge.pixels(500, 20.0)),
        [20.0, 20.0]
    );
    assert_eq!(paragraph.vertical_padding, [CssLength::Pixels(0.0); 2]);
    assert_eq!(paragraph.size_scale, 1.0);
}

#[test]
fn html_standard_heading_defaults_match_pinned_sizes_spacing_and_pagination() {
    let markup = r#"<html><body>
        <h1 id="h1">Main</h1>
        <section><h1 id="h1-depth-1">Section one</h1>
          <section><h1 id="h1-depth-2">Section two</h1>
            <section><h1 id="h1-depth-3">Section three</h1>
              <section><h1 id="h1-depth-4">Section four</h1>
                <section><h1 id="h1-depth-5">Section five</h1></section>
              </section>
            </section>
          </section>
        </section>
        <h2 id="h2">Two</h2><h3 id="h3">Three</h3>
        <h4 id="h4">Four</h4><h5 id="h5">Five</h5><h6 id="h6">Six</h6>
    </body></html>"#;
    let (source, styles) = styled(markup, crate::BaseStylesheet::HtmlStandard);

    for (id, size) in [
        ("h1", 2.0),
        ("h1-depth-1", 1.5),
        ("h1-depth-2", 1.17),
        ("h1-depth-3", 1.0),
        ("h1-depth-4", 0.83),
        ("h1-depth-5", 0.67),
        ("h2", 1.5),
        ("h3", 1.17),
        ("h4", 1.0),
        ("h5", 0.83),
        ("h6", 0.67),
    ] {
        let heading = element(&source, &styles, id);
        assert_eq!(heading.size_scale, size, "{id} scale");
        assert_eq!(heading.font_weight.value(), 700.0, "{id} weight");
        assert_eq!(
            heading
                .vertical_margin
                .map(|margin| margin.pixels(500, 20.0)),
            [size * heading_margin_em(id) * 20.0; 2],
            "{id} spacing"
        );
        assert!(heading.page_breaks.keep_together);
        assert!(matches!(
            heading.page_breaks.after,
            crate::publisher_breaks::Edge::Avoid
        ));
    }
}

#[test]
fn html_standard_blockquote_and_figure_margins_match_the_pinned_geometry() {
    let markup = r#"<html><body>
        <blockquote id="quote">Quoted text.</blockquote>
        <figure id="figure">Figure text.</figure>
    </body></html>"#;
    let (source, styles) =
        styled_with_horizontal_margins(markup, crate::BaseStylesheet::HtmlStandard);
    for id in ["quote", "figure"] {
        let block = element(&source, &styles, id);
        assert_eq!(
            block.vertical_margin.map(|edge| edge.pixels(500, 20.0)),
            [20.0, 20.0],
            "{id} vertical margins"
        );
        assert_eq!(
            block
                .horizontal_margin
                .map(|edge| edge.length().pixels(500, 20.0)),
            [40.0, 40.0],
            "{id} horizontal margins"
        );
        assert_eq!(block.padding, [CssLength::Pixels(0.0); 2], "{id}");
    }

    let (source, styles) = styled_with_horizontal_margins(markup, crate::BaseStylesheet::None);
    assert_eq!(
        element(&source, &styles, "quote")
            .horizontal_margin
            .map(|edge| edge.length().pixels(500, 20.0)),
        [0.0, 0.0],
        "None adds no selected margin rules"
    );
}

fn heading_margin_em(id: &str) -> f32 {
    match id {
        "h1" => 0.67,
        "h1-depth-1" | "h2" => 0.83,
        "h1-depth-2" | "h3" => 1.0,
        "h1-depth-3" | "h4" => 1.33,
        "h1-depth-4" | "h5" => 1.67,
        "h1-depth-5" | "h6" => 2.33,
        _ => unreachable!(),
    }
}

#[test]
fn html_standard_and_native_defaults_preserve_preformatted_tags() {
    let markup = r#"<html><body><pre id="wrapped" wrap="wrap">first    line
second line</pre><pre id="fixed">fixed    line
second line</pre><listing id="listing">fixed    line
second line</listing><plaintext id="plain">fixed    line
second line</plaintext><textarea id="textarea">fixed    line
second line</textarea><xmp id="xmp">fixed    line
second line</xmp></body></html>"#;
    let (source, styles) = styled(markup, crate::BaseStylesheet::HtmlStandard);

    let wrapped = element(&source, &styles, "wrapped");
    assert_eq!(wrapped.white_space, WhiteSpace::PreWrap);
    assert!(!wrapped.inline_nowrap);
    assert!(wrapped.preformatted_spaces);

    let fixed = element(&source, &styles, "fixed");
    assert_eq!(fixed.white_space, WhiteSpace::Pre);
    assert!(fixed.inline_nowrap);
    assert!(fixed.preformatted_spaces);

    for id in ["listing", "plain", "xmp"] {
        let block = element(&source, &styles, id);
        assert_eq!(block.display, Display::Block, "{id}");
        assert_eq!(block.white_space, WhiteSpace::Pre, "{id}");
        assert!(block.inline_nowrap, "{id}");
        assert!(block.preformatted_spaces, "{id}");
    }
    let textarea = element(&source, &styles, "textarea");
    assert_eq!(textarea.display, Display::Block);
    assert_eq!(textarea.white_space, WhiteSpace::PreWrap);
    assert!(!textarea.inline_nowrap);
    assert!(textarea.preformatted_spaces);

    let (source, styles) = styled(markup, crate::BaseStylesheet::None);
    let wrapped = element(&source, &styles, "wrapped");
    assert_eq!(wrapped.white_space, WhiteSpace::Pre);
    assert!(wrapped.inline_nowrap);
    for id in ["listing", "plain", "textarea", "xmp"] {
        let block = element(&source, &styles, id);
        assert_eq!(block.white_space, WhiteSpace::Pre, "{id}");
        assert!(block.inline_nowrap, "{id}");
        assert!(block.preformatted_spaces, "{id}");
    }
}

#[test]
fn html_standard_definition_lists_match_spacing_and_rtl_margins() {
    let markup = r#"<html><body><dl id="definitions">
        <dt>Term</dt>
        <dd id="definition-ltr">A left-to-right definition.</dd>
        <dd id="definition-rtl" dir="rtl">تعريف من اليمين إلى اليسار.</dd>
    </dl></body></html>"#;
    let (source, styles) =
        styled_with_horizontal_margins(markup, crate::BaseStylesheet::HtmlStandard);

    assert_eq!(
        element(&source, &styles, "definitions")
            .vertical_margin
            .map(|edge| edge.pixels(500, 20.0)),
        [20.0, 20.0]
    );
    let inset = |id: &str| {
        element(&source, &styles, id)
            .horizontal_margin
            .map(|edge| edge.length().pixels(500, 20.0))
    };
    assert_eq!(inset("definition-ltr"), [40.0, 0.0]);
    assert_eq!(inset("definition-rtl"), [0.0, 40.0]);

    let (source, styles) = styled_with_horizontal_margins(markup, crate::BaseStylesheet::None);
    assert_eq!(
        element(&source, &styles, "definitions")
            .vertical_margin
            .map(|edge| edge.pixels(500, 20.0)),
        [0.0, 0.0]
    );
    assert_eq!(
        element(&source, &styles, "definition-rtl")
            .horizontal_margin
            .map(|edge| edge.length().pixels(500, 20.0)),
        [0.0, 0.0]
    );
}

#[test]
fn html_standard_lists_have_outer_spacing_without_nested_list_gaps() {
    let markup = r#"<html><body>
        <ul id="outer"><li>First<ul id="nested"><li>Second</li></ul></li></ul>
        <dl><dt>Term</dt><dd><ol id="nested-in-dl"><li>Numbered</li></ol></dd></dl>
    </body></html>"#;
    let (source, styles) = styled(markup, crate::BaseStylesheet::HtmlStandard);
    assert_eq!(
        element(&source, &styles, "outer")
            .vertical_margin
            .map(|edge| edge.pixels(500, 20.0)),
        [20.0, 20.0]
    );
    for id in ["nested", "nested-in-dl"] {
        assert_eq!(
            element(&source, &styles, id)
                .vertical_margin
                .map(|edge| edge.pixels(500, 20.0)),
            [0.0, 0.0],
            "{id}"
        );
    }

    let (source, styles) = styled(markup, crate::BaseStylesheet::None);
    assert_eq!(
        element(&source, &styles, "outer")
            .vertical_margin
            .map(|edge| edge.pixels(500, 20.0)),
        [0.0, 0.0]
    );
}

fn styled_with_horizontal_margins(
    markup: &str,
    selection: crate::BaseStylesheet,
) -> (Source, Vec<Style>) {
    let source = Source::parse(markup).unwrap();
    let mut book = Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
    let chapter = book.chapters[0].href.clone();
    let mut fonts =
        crate::font_context(&[crate::test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap();
    let styles = BookStyle::load_with_base(
        &mut book,
        &chapter,
        &source,
        &mut fonts,
        crate::Settings {
            base_stylesheet: selection,
            publisher_horizontal_margins: true,
            ..Default::default()
        },
    )
    .compute(&source.elements);
    (source, styles)
}

#[test]
fn obsolete_compatibility_stylesheets_apply_reader_authored_rules() {
    let markup =
        "<html><body><h1 id='heading'>Section</h1><p id='prose'>A paragraph.</p></body></html>";
    let cases = [
        (crate::BaseStylesheet::LegacyChm, "CHM"),
        (crate::BaseStylesheet::LegacyCr3, "CR3"),
        (crate::BaseStylesheet::LegacyDoc, "DOC"),
        (crate::BaseStylesheet::LegacyDictionary, "Dictionary"),
        (crate::BaseStylesheet::LegacyHtml, "HTML"),
        (crate::BaseStylesheet::LegacyRtf, "RTF"),
        (crate::BaseStylesheet::LegacyTxt, "TXT"),
    ];
    for (choice, name) in cases {
        assert_eq!(
            crate::BaseStylesheet::ALL
                .into_iter()
                .filter(|candidate| *candidate == choice)
                .count(),
            1,
            "{name} is exposed exactly once"
        );
        let (source, styles) = styled(markup, choice);
        let paragraph = element(&source, &styles, "prose");
        let has_effect = paragraph.alignment.is_some()
            || paragraph.text_indent.pixels(500, 20.0) > 0.0
            || paragraph
                .vertical_padding
                .iter()
                .any(|value| value.pixels(500, 20.0) > 0.0)
            || paragraph.size_scale != 1.0;
        assert!(has_effect, "{name} should apply a compatibility rule");
    }
    let (source, styles) = styled(markup, crate::BaseStylesheet::LegacyDictionary);
    assert!(element(&source, &styles, "prose").size_scale < 1.0);
    let (source, styles) = styled_without_publisher(markup, crate::BaseStylesheet::LegacyCr3);
    assert_eq!(
        element(&source, &styles, "prose").alignment,
        Some(Alignment::Justify)
    );
}

#[test]
fn legacy_dictionary_keeps_generic_headings_at_body_size_and_weight() {
    let markup = r#"<html><body id="body">
        <h1 id="h1">One</h1><h2 id="h2">Two</h2><h3 id="h3">Three</h3>
        <h4 id="h4">Four</h4><h5 id="h5">Five</h5><h6 id="h6">Six</h6>
    </body></html>"#;
    let (source, styles) = styled(markup, crate::BaseStylesheet::LegacyDictionary);
    let body = element(&source, &styles, "body");

    for id in ["h1", "h2", "h3", "h4", "h5", "h6"] {
        let heading = element(&source, &styles, id);
        assert_eq!(heading.size_scale, body.size_scale, "{id} size");
        assert_eq!(heading.font_weight, FontWeight::NORMAL, "{id} weight");
    }
}

#[test]
fn legacy_dictionary_paragraphs_use_the_pinned_half_em_margins() {
    let markup = r#"<html><body><p id="prose">A dictionary definition.</p></body></html>"#;
    let (source, styles) = styled(markup, crate::BaseStylesheet::LegacyDictionary);
    let paragraph = element(&source, &styles, "prose");

    // dict.css expresses 0.5em above and below each paragraph. Keep these as
    // margins so the Reader's block-margin preference controls them, rather
    // than substituting permanent padding for only the lower edge.
    assert_eq!(paragraph.vertical_margin[0].pixels(800, 20.0), 9.0);
    assert_eq!(paragraph.vertical_margin[1].pixels(800, 20.0), 9.0);
    assert_eq!(paragraph.vertical_padding, [CssLength::Pixels(0.0); 2]);
}

#[test]
fn legacy_dictionary_preserves_pinned_emphasis_and_strong_semantics() {
    let markup = r#"<html><body>
        <emphasis id="emphasis">emphasis</emphasis><i id="italic">italic</i>
        <strong id="strong">strong</strong><b id="bold">bold</b>
    </body></html>"#;
    let (source, styles) = styled(markup, crate::BaseStylesheet::LegacyDictionary);

    for id in ["emphasis", "italic"] {
        assert_eq!(
            element(&source, &styles, id).font_style,
            FontStyle::Italic,
            "{id}"
        );
    }
    for id in ["strong", "bold"] {
        assert_eq!(
            element(&source, &styles, id).font_weight,
            FontWeight::BOLD,
            "{id}"
        );
    }
}

#[test]
fn classic_legacy_styles_match_supported_prose_heading_and_code_rules() {
    let markup = r#"<html><body><p id="prose">A paragraph.</p>
        <h1 id="h1">One</h1><h2 id="h2">Two</h2><h3 id="h3">Three</h3>
        <h4 id="h4">Four</h4><h5 id="h5">Five</h5><h6 id="h6">Six</h6>
        <strong id="strong">Strong</strong><emphasis id="emphasis">Emphasis</emphasis>
        <u id="underline">Underlined</u><del id="strike">Removed</del>
        <small id="small">Small</small><big id="big">Big</big>
        <nobr id="nowrap">No wrap</nobr>
        <epigraph id="epigraph"><p>Quotation.</p></epigraph>
        <cite id="cite"><p>Citation.</p></cite>
        <poem><stanza id="stanza">A verse line.</stanza></poem>
        <text-author id="author">A. Reader</text-author><date id="date">Spring</date>
        <annotation id="annotation">A note.</annotation>
        <pre id="code">let value = 1;</pre></body></html>"#;
    let cases = [
        crate::BaseStylesheet::LegacyChm,
        crate::BaseStylesheet::LegacyDoc,
        crate::BaseStylesheet::LegacyHtml,
        crate::BaseStylesheet::LegacyRtf,
        crate::BaseStylesheet::LegacyTxt,
    ];
    for selection in cases {
        let (source, styles) = styled(markup, selection);
        let prose = element(&source, &styles, "prose");
        assert_eq!(prose.alignment, Some(Alignment::Justify), "{selection:?}");
        assert_eq!(prose.text_indent.pixels(500, 20.0), 24.0, "{selection:?}");
        assert_eq!(
            prose.vertical_padding.map(|value| value.pixels(500, 20.0)),
            [0.0, 0.0],
            "{selection:?} paragraph padding"
        );
        assert_eq!(
            prose.vertical_margin.map(|value| value.pixels(500, 20.0)),
            [0.0, 0.0],
            "{selection:?} paragraph margins"
        );

        for (id, size, page_start) in [
            ("h1", 1.5, true),
            ("h2", 1.35, true),
            ("h3", 1.25, false),
            ("h4", 1.25, false),
            ("h5", 1.15, false),
            ("h6", 1.05, false),
        ] {
            let heading = element(&source, &styles, id);
            if matches!(id, "h4" | "h5" | "h6") {
                assert_eq!(heading.font_style, FontStyle::Italic, "{selection:?} {id}");
            }
            assert_eq!(
                heading.alignment,
                Some(Alignment::Center),
                "{selection:?} {id}"
            );
            assert_eq!(heading.size_scale, size, "{selection:?} {id}");
            let expected_heading_padding = if id == "h1" || id == "h2" { 10.0 } else { 0.0 };
            assert_eq!(
                heading
                    .vertical_padding
                    .map(|value| value.pixels(500, 20.0)),
                [expected_heading_padding; 2],
                "{selection:?} {id} padding"
            );
            assert_eq!(
                matches!(
                    heading.page_breaks.before,
                    crate::publisher_breaks::Edge::Force
                ),
                page_start,
                "{selection:?} {id}"
            );
        }

        let code = element(&source, &styles, "code");
        assert_eq!(code.font_family, Family::Generic(GenericFamily::Monospace));
        assert_eq!(code.alignment, Some(Alignment::Left));
        assert_eq!(code.white_space, WhiteSpace::Pre);
        assert_eq!(
            code.padding.map(|value| value.pixels(500, 20.0)),
            [0.0, 0.0]
        );

        assert_eq!(
            element(&source, &styles, "strong").font_weight,
            FontWeight::BOLD,
            "{selection:?} strong"
        );
        assert_eq!(
            element(&source, &styles, "emphasis").font_style,
            FontStyle::Italic,
            "{selection:?} emphasis"
        );
        assert!(element(&source, &styles, "underline").decoration.underline);
        assert!(element(&source, &styles, "strike").decoration.strike);
        assert_eq!(element(&source, &styles, "small").size_scale, 0.8);
        assert_eq!(element(&source, &styles, "big").size_scale, 1.3);
        let nowrap = element(&source, &styles, "nowrap");
        assert_eq!(nowrap.white_space, WhiteSpace::NoWrap);
        assert_eq!(nowrap.hyphens, Hyphens::None);

        for (id, expected) in [
            ("epigraph", [120.0, 20.0]),
            ("cite", [40.0, 40.0]),
            ("stanza", [120.0, 0.0]),
            ("author", [40.0, 0.0]),
            ("annotation", [40.0, 40.0]),
        ] {
            // 15% of 800 px is 120.00001 in f32; compare to a hundredth of a pixel.
            let actual = element(&source, &styles, id)
                .padding
                .map(|value| (value.pixels(800, 20.0) * 100.0).round() / 100.0);
            assert_eq!(actual, expected, "{selection:?} {id} horizontal inset");
        }
        let date = element(&source, &styles, "date");
        assert_eq!(date.size_scale, 0.8, "{selection:?} date size");
        assert_eq!(
            date.alignment,
            Some(Alignment::Center),
            "{selection:?} date"
        );
    }

    let (source, styles) = styled(
        "<html><body><title id='entry-title'>Dictionary entry</title><p id='prose'>Definition.</p><h4 id='h4'>Four</h4><h5 id='h5'>Five</h5><h6 id='h6'>Six</h6></body></html>",
        crate::BaseStylesheet::LegacyDictionary,
    );
    let dictionary_prose = element(&source, &styles, "prose");
    assert!(dictionary_prose.size_scale < 1.0);
    assert_eq!(dictionary_prose.text_indent.pixels(500, 20.0), 21.6);
    assert_eq!(
        element(&source, &styles, "entry-title").alignment,
        Some(Alignment::Center)
    );
    assert_eq!(element(&source, &styles, "entry-title").size_scale, 1.08);
    for id in ["h4", "h5", "h6"] {
        assert_eq!(element(&source, &styles, id).size_scale, 0.9, "{id}");
    }
}

#[test]
fn cr3_legacy_style_matches_its_two_em_prose_and_heading_scales() {
    let markup = r#"<html><body><p id="prose">A paragraph.</p>
        <h1 id="h1">One</h1><h2 id="h2">Two</h2><h3 id="h3">Three</h3>
        <h4 id="h4">Four</h4><h5 id="h5">Five</h5><h6 id="h6">Six</h6>
        <pre id="code">let value = 1;</pre></body></html>"#;
    let (source, styles) = styled(markup, crate::BaseStylesheet::LegacyCr3);
    let prose = element(&source, &styles, "prose");
    assert_eq!(prose.alignment, Some(Alignment::Justify));
    assert_eq!(prose.text_indent.pixels(500, 20.0), 40.0);
    assert_eq!(
        prose.vertical_margin.map(|value| value.pixels(500, 20.0)),
        [0.0, 0.0]
    );

    for (id, size, page_start) in [
        ("h1", 1.5, true),
        ("h2", 1.4, true),
        ("h3", 1.3, false),
        ("h4", 1.2, false),
        ("h5", 1.1, false),
        // CR3 leaves h6 to CRE's ordinary HTML heading size.
        ("h6", 1.0, false),
    ] {
        let heading = element(&source, &styles, id);
        assert_eq!(heading.alignment, Some(Alignment::Center), "{id}");
        assert_eq!(heading.size_scale, size, "{id}");
        assert_eq!(
            matches!(
                heading.page_breaks.before,
                crate::publisher_breaks::Edge::Force
            ),
            page_start,
            "{id} page start"
        );
    }

    let code = element(&source, &styles, "code");
    assert_eq!(code.font_family, Family::Generic(GenericFamily::Monospace));
    assert_eq!(code.alignment, Some(Alignment::Left));
    assert_eq!(code.white_space, WhiteSpace::Pre);

    let (source, styles) = styled(
        r#"<html><body><title id="title">Chapter</title>
        <h4 id="h4">Four</h4><h5 id="h5">Five</h5><h6 id="h6">Six</h6>
        <subtitle id="subtitle">Subtitle</subtitle>
        <epigraph id="epigraph"><p>Remembered.</p></epigraph>
        <cite id="cite"><p>Cited.</p></cite><v id="verse">Verse.</v>
        <poem id="poem"><stanza id="stanza">A line.</stanza></poem>
        <text-author id="author">A. Reader</text-author><date id="date">Spring</date>
        <annotation id="annotation">A note.</annotation></body></html>"#,
        crate::BaseStylesheet::LegacyCr3,
    );
    for id in [
        "title",
        "subtitle",
        "epigraph",
        "cite",
        "verse",
        "poem",
        "stanza",
        "author",
        "date",
        "annotation",
    ] {
        assert_eq!(
            element(&source, &styles, id).display,
            Display::Block,
            "{id}"
        );
    }
    for id in ["h4", "h5", "h6"] {
        assert_eq!(
            element(&source, &styles, id).font_style,
            FontStyle::Normal,
            "{id} must not inherit the renderer's italic fallback"
        );
    }
}

#[test]
fn classic_legacy_styles_preserve_cre_semantic_reading_blocks() {
    let (source, styles) = styled(
        r#"<html><body>
        <title id="title">A chapter</title><subtitle id="subtitle">A short subtitle</subtitle>
        <epigraph id="epigraph"><p id="epigraph-text">A quotation.</p></epigraph>
        <cite id="cite"><p id="cite-text">A cited passage.</p></cite>
        <v id="verse">A line of verse.</v>
        <poem id="poem"><stanza id="stanza-one">First line.</stanza><stanza id="stanza-two">Second line.</stanza></poem>
        <text-author id="author">A. Reader</text-author><date id="date">Spring</date>
        <annotation id="annotation">A note about the text.</annotation>
        </body></html>"#,
        crate::BaseStylesheet::LegacyChm,
    );
    let px = |id: &str, side: usize| {
        element(&source, &styles, id).vertical_margin[side].pixels(800, 20.0)
    };

    let title = element(&source, &styles, "title");
    assert_eq!(title.alignment, Some(Alignment::Center));
    assert_eq!(title.size_scale, 1.1);
    assert!(matches!(
        title.page_breaks.before,
        crate::publisher_breaks::Edge::Force
    ));
    let subtitle = element(&source, &styles, "subtitle");
    assert_eq!(subtitle.alignment, Some(Alignment::Center));
    assert_eq!(subtitle.font_style, FontStyle::Italic);
    assert_eq!(px("subtitle", 0), 6.0);
    assert_eq!(px("subtitle", 1), 6.0);

    let epigraph = element(&source, &styles, "epigraph");
    assert_eq!(epigraph.alignment, Some(Alignment::Left));
    assert_eq!([px("epigraph", 0), px("epigraph", 1)], [15.0, 25.0]);
    for id in ["epigraph-text", "cite-text"] {
        let paragraph = element(&source, &styles, id);
        assert_eq!(paragraph.alignment, Some(Alignment::Left));
        assert_eq!(paragraph.text_indent.pixels(800, 20.0), 0.0);
    }
    assert_eq!([px("cite", 0), px("cite", 1)], [20.0, 20.0]);

    let verse = element(&source, &styles, "verse");
    assert_eq!(verse.alignment, Some(Alignment::Left));
    assert!(verse.text_indent.hanging);
    assert_eq!(verse.text_indent.pixels(800, 20.0), 20.0);

    assert_eq!([px("poem", 0), px("poem", 1)], [20.0, 20.0]);
    assert_eq!(px("stanza-one", 0), 0.0);
    assert_eq!(px("stanza-two", 0), 20.0);
    assert_eq!(
        element(&source, &styles, "author").font_style,
        FontStyle::Italic
    );
    assert_eq!(
        element(&source, &styles, "date").font_style,
        FontStyle::Italic
    );
    let annotation = element(&source, &styles, "annotation");
    assert_eq!(annotation.size_scale, 1.0);
    assert_eq!(annotation.font_style, FontStyle::Italic);
    assert_eq!(annotation.text_indent.pixels(800, 20.0), 20.0);
}

#[test]
fn classic_legacy_semantic_insets_survive_ignored_publisher_styles() {
    let markup = r#"<html><body>
        <epigraph id="epigraph"><p>Quotation.</p></epigraph>
        <cite id="cite"><p>Citation.</p></cite>
        <poem><stanza id="stanza">A verse line.</stanza></poem>
        <text-author id="author">A. Reader</text-author><date id="date">Spring</date>
        <annotation id="annotation">A note.</annotation>
        </body></html>"#;
    for selection in [
        crate::BaseStylesheet::LegacyChm,
        crate::BaseStylesheet::LegacyDoc,
        crate::BaseStylesheet::LegacyHtml,
        crate::BaseStylesheet::LegacyRtf,
        crate::BaseStylesheet::LegacyTxt,
    ] {
        let (source, styles) = styled_without_publisher(markup, selection);
        for (id, expected) in [
            ("epigraph", [120.0, 20.0]),
            ("cite", [40.0, 40.0]),
            ("stanza", [120.0, 0.0]),
            ("author", [40.0, 0.0]),
            ("annotation", [40.0, 40.0]),
        ] {
            // 15% of 800 px is 120.00001 in f32; compare to a hundredth of a pixel.
            let actual = element(&source, &styles, id)
                .padding
                .map(|value| (value.pixels(800, 20.0) * 100.0).round() / 100.0);
            assert_eq!(
                actual, expected,
                "{selection:?} {id} when publisher styling is disabled"
            );
        }
        let date = element(&source, &styles, "date");
        assert_eq!(date.size_scale, 0.8, "{selection:?} date size");
        assert_eq!(
            date.alignment,
            Some(Alignment::Center),
            "{selection:?} date"
        );
    }

    let (source, styles) = styled_without_publisher(
        r#"<html><body name="notes"><p id="note-body">A note body.</p></body></html>"#,
        crate::BaseStylesheet::LegacyTxt,
    );
    assert_eq!(element(&source, &styles, "note-body").size_scale, 0.8);
}

#[test]
fn publisher_and_inline_styles_override_the_base_stylesheet() {
    let (source, styles) = styled(
        r#"<html><head><style>p { text-align: right; text-indent: 2em; }</style></head>
        <body><p id="css">Publisher stylesheet.</p>
        <p id="inline" style="text-align: left; text-indent: 0">Inline style.</p></body></html>"#,
        crate::BaseStylesheet::Traditional,
    );
    assert_eq!(
        element(&source, &styles, "css").alignment,
        Some(Alignment::Right)
    );
    assert_eq!(
        element(&source, &styles, "css")
            .text_indent
            .pixels(500, 20.0),
        40.0
    );
    assert_eq!(
        element(&source, &styles, "inline").alignment,
        Some(Alignment::Left)
    );
    assert_eq!(
        element(&source, &styles, "inline")
            .text_indent
            .pixels(500, 20.0),
        0.0
    );
}

#[test]
fn fictionbook_style_restores_semantic_heading_and_verse_layout() {
    let (source, styles) = styled(
        r#"<html><body><h1 id="heading">A section</h1>
        <p id="verse" class="fb2-verse">A line of verse.</p></body></html>"#,
        crate::BaseStylesheet::FictionBook,
    );
    let heading = element(&source, &styles, "heading");
    let verse = element(&source, &styles, "verse");
    assert_eq!(heading.alignment, Some(Alignment::Center));
    assert!(matches!(
        heading.page_breaks.before,
        crate::publisher_breaks::Edge::Force
    ));
    assert!(verse.text_indent.hanging);
    assert_eq!(verse.alignment, Some(Alignment::Left));
}

#[test]
fn fictionbook_style_matches_cre_block_spacing_and_subtitle_semantics() {
    let (source, styles) = styled(
        r#"<html><body>
        <blockquote id="epigraph" class="fb2-epigraph"><p id="epigraph-text">A quotation.</p></blockquote>
        <blockquote id="cite" class="fb2-cite"><p id="cite-text">A citation.</p></blockquote>
        <div id="poem" class="fb2-poem"><div id="stanza-one" class="fb2-stanza"><p>First verse.</p></div><div id="stanza-two" class="fb2-stanza"><p>Second verse.</p></div></div>
        <p id="author" class="fb2-text-author">A. Reader</p>
        <p id="date" class="fb2-date">Spring</p>
        <h2 id="section-title" class="fb2-title"><p id="section-title-text">A section</p></h2>
        <h3 id="subtitle" class="fb2-subtitle"><p id="subtitle-text">A quiet cove</p></h3>
        <aside><h2 id="note-title" class="fb2-title">Note 1</h2></aside>
        </body></html>"#,
        crate::BaseStylesheet::FictionBook,
    );
    let px = |id: &str, side: usize| {
        element(&source, &styles, id).vertical_margin[side].pixels(800, 42.0)
    };
    assert_eq!([px("epigraph", 0), px("epigraph", 1)], [15.0, 25.0]);
    assert_eq!([px("cite", 0), px("cite", 1)], [20.0, 20.0]);
    assert_eq!([px("poem", 0), px("poem", 1)], [42.0, 42.0]);
    assert_eq!(px("stanza-one", 0), 0.0);
    assert_eq!(px("stanza-two", 0), 42.0);
    assert_eq!(
        element(&source, &styles, "author")
            .text_indent
            .pixels(800, 42.0),
        0.0
    );
    assert_eq!(
        element(&source, &styles, "date")
            .text_indent
            .pixels(800, 42.0),
        0.0
    );
    for id in ["epigraph-text", "cite-text"] {
        let paragraph = element(&source, &styles, id);
        assert_eq!(paragraph.alignment, Some(Alignment::Left));
        assert_eq!(paragraph.text_indent.pixels(800, 42.0), 0.0);
    }

    let subtitle = element(&source, &styles, "subtitle");
    assert_eq!(subtitle.size_scale, 1.0);
    assert_eq!(subtitle.font_style, FontStyle::Italic);
    assert_eq!(subtitle.alignment, Some(Alignment::Center));
    assert!(matches!(
        subtitle.page_breaks.after,
        crate::publisher_breaks::Edge::Avoid
    ));
    let subtitle_text = element(&source, &styles, "subtitle-text");
    assert_eq!(subtitle_text.alignment, Some(Alignment::Center));
    assert_eq!(subtitle_text.text_indent.pixels(800, 42.0), 0.0);

    let section_title = element(&source, &styles, "section-title");
    assert!((section_title.size_scale - 1.1).abs() < 0.001);
    assert!((px("section-title", 0) - 32.34).abs() < 0.1);
    assert!((px("section-title", 1) - 23.1).abs() < 0.1);
    assert!(matches!(
        section_title.page_breaks.before,
        crate::publisher_breaks::Edge::Force
    ));
    let note_title = element(&source, &styles, "note-title");
    assert_eq!(note_title.size_scale, 1.0);
    assert_eq!(note_title.alignment, Some(Alignment::Start));
    assert!(matches!(
        note_title.page_breaks.before,
        crate::publisher_breaks::Edge::Auto
    ));
}

#[test]
fn fictionbook_tables_and_spacing_match_the_stock_defaults() {
    let (source, styles) = styled(
        r#"<html><body><table id="table"><caption id="caption">Weather</caption>
        <tbody><tr><th id="heading">Station</th><td id="cell">North</td></tr></tbody>
        </table><p><span id="spacing" class="fb2-spacing">wide letters</span></p>
        <ol id="ordered"><li id="ordered-item">One</li></ol>
        <ul id="unordered"><li id="unordered-item">Two</li></ul>
        <p><nobr id="nobr">fixed phrase</nobr></p>
        <dl><dt id="term">Term</dt><dd id="definition">Definition</dd></dl></body></html>"#,
        crate::BaseStylesheet::FictionBook,
    );
    let table = element(&source, &styles, "table");
    let heading = element(&source, &styles, "heading");
    let caption = element(&source, &styles, "caption");
    let spacing = element(&source, &styles, "spacing");
    let ordered = element(&source, &styles, "ordered");
    let unordered = element(&source, &styles, "unordered");
    let ordered_item = element(&source, &styles, "ordered-item");
    let unordered_item = element(&source, &styles, "unordered-item");
    let nobr = element(&source, &styles, "nobr");
    let term = element(&source, &styles, "term");
    let definition = element(&source, &styles, "definition");

    assert!((table.size_scale - 0.8).abs() < 0.001);
    assert!(table.border_collapse);
    assert_eq!(heading.alignment, Some(Alignment::Center));
    assert_eq!(heading.font_weight, FontWeight::BOLD);
    assert_eq!(heading.background, Some(221));
    assert_eq!(caption.background, Some(238));
    assert_eq!(spacing.letter_spacing, CssLength::Pixels(5.0));
    assert_eq!(ordered.marker, crate::list_marker::MarkerKind::Decimal);
    assert_eq!(unordered.marker, crate::list_marker::MarkerKind::Disc);
    assert!(ordered_item.display.is_list_item());
    assert!(unordered_item.display.is_list_item());
    assert_eq!(ordered_item.text_indent.pixels(500, 20.0), 0.0);
    assert_eq!(unordered_item.text_indent.pixels(500, 20.0), 0.0);
    assert!(nobr.inline_nowrap);
    assert_eq!(nobr.hyphens, Hyphens::None);
    assert_eq!(term.font_weight, FontWeight::BOLD);
    assert!(matches!(
        definition.display,
        crate::book_style::flow::Display::Block
    ));
}

#[test]
fn legacy_cr3_note_section_titles_use_run_in_display() {
    let (source, styles) = styled(
        r#"<html><body><aside><section><h2 id="note-title" class="fb2-title"><p id="note-title-text">Entry</p></h2><p id="note-definition">Definition text.</p></section></aside></body></html>"#,
        crate::BaseStylesheet::LegacyCr3,
    );

    assert_eq!(
        element(&source, &styles, "note-title").display,
        Display::RunIn
    );
    assert_eq!(
        element(&source, &styles, "note-title-text").display,
        Display::Inline
    );
}

#[test]
fn publisher_important_rule_overrides_base_heading_break() {
    let (source, styles) = styled(
        r#"<html><head><style>h1 { page-break-before: auto !important; }</style></head>
        <body><h1 id="heading">A section</h1></body></html>"#,
        crate::BaseStylesheet::FictionBook,
    );
    assert!(matches!(
        element(&source, &styles, "heading").page_breaks.before,
        crate::publisher_breaks::Edge::Auto
    ));
}

#[test]
fn a_book_base_sheet_replaces_the_builtin_base_sheet_and_clears_back() {
    let markup = r#"<html><body><p id="p">Text</p></body></html>"#;
    let (builtin_source, builtin) = styled(markup, crate::BaseStylesheet::Traditional);
    let builtin_indent = element(&builtin_source, &builtin, "p")
        .text_indent
        .pixels(1000, 42.0);

    let mut data = crate::user_styles::Data::default();
    data.choose_base_sheet(7, Some("p { text-indent: 3em; }".into()))
        .unwrap();
    let snapshot = data.snapshot(7).unwrap();
    assert_eq!(snapshot.base_css(), Some("p { text-indent: 3em; }"));
    assert!(data.snapshot(8).unwrap().base_css().is_none());

    let source = Source::parse(markup).unwrap();
    let mut book = Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
    let chapter = book.chapters[0].href.clone();
    let mut fonts =
        crate::font_context(&[crate::test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap();
    let custom = BookStyle::load_with_base(
        &mut book,
        &chapter,
        &source,
        &mut fonts,
        crate::Settings {
            base_stylesheet: crate::BaseStylesheet::None,
            ..Default::default()
        },
    )
    .with_user_css(&snapshot)
    .unwrap()
    .compute(&source.elements);
    let custom_indent = element(&source, &custom, "p")
        .text_indent
        .pixels(1000, 42.0);
    assert!(custom_indent > 0.0);
    assert_ne!(custom_indent, builtin_indent);

    data.choose_base_sheet(7, None).unwrap();
    assert!(data.snapshot(7).unwrap().base_css().is_none());
}

#[test]
fn a_book_base_sheet_refuses_oversized_text_and_keeps_the_previous_choice() {
    let mut data = crate::user_styles::Data::default();
    data.choose_base_sheet(1, Some("p { text-indent: 1em; }".into()))
        .unwrap();
    let huge = "p { text-indent: 1em; }\n".repeat(10_000);
    assert!(data.choose_base_sheet(1, Some(huge)).is_err());
    assert_eq!(
        data.snapshot(1).unwrap().base_css(),
        Some("p { text-indent: 1em; }")
    );
}

fn styled_with_user_css(markup: &str, css: &crate::user_styles::Snapshot) -> (Source, Vec<Style>) {
    let source = Source::parse(markup).unwrap();
    let mut book = Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
    let chapter = book.chapters[0].href.clone();
    let mut fonts =
        crate::font_context(&[crate::test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap();
    let styles = BookStyle::load_with_base(
        &mut book,
        &chapter,
        &source,
        &mut fonts,
        crate::Settings {
            base_stylesheet: crate::BaseStylesheet::None,
            ..Default::default()
        },
    )
    .with_user_css(css)
    .unwrap()
    .compute(&source.elements);
    (source, styles)
}

#[test]
fn font_and_body_presentation_hints_apply_by_default_and_a_tweak_turns_them_off() {
    let markup = r##"<html><body bgcolor="#ffffff" text="#202020"><p id="p"><font id="f" color="#ff0000" face="serif" size="+1">Text</font></p><p id="q">Plain</p></body></html>"##;
    let (source, hinted) = styled(markup, crate::BaseStylesheet::None);
    let f = element(&source, &hinted, "f");
    let q = element(&source, &hinted, "q");
    assert!(f.size_scale > q.size_scale);
    assert!(f.text_ink.is_some());
    assert!(q.text_ink.is_some(), "body text colour is inherited");

    let mut data = crate::user_styles::Data::default();
    data.choose(1, "font_no_presentational_hints", Some(true))
        .unwrap();
    let off = data.snapshot(1).unwrap();
    let (source, plain) = styled_with_user_css(markup, &off);
    let f = element(&source, &plain, "f");
    let q = element(&source, &plain, "q");
    assert_eq!(f.size_scale, q.size_scale);
    assert!(f.text_ink.is_none());
    assert!(q.text_ink.is_none());
}

#[test]
fn ignoring_publisher_breaks_keeps_headings_with_the_text_after_them() {
    let markup = r##"<html><body><h1 id="h" style="page-break-after:always!important">Heading</h1><p id="p">Text</p></body></html>"##;
    let mut data = crate::user_styles::Data::default();
    data.choose(1, "publisher-breaks-none", Some(true)).unwrap();
    let (source, styles) = styled_with_user_css(markup, &data.snapshot(1).unwrap());
    let heading = element(&source, &styles, "h");
    assert!(matches!(
        heading.page_breaks.after,
        crate::publisher_breaks::Edge::Avoid
    ));
}

// The pinned epub.css imports html5.css, whose `caption { text-align: center }`
// centres an unstyled caption over its table (seen side by side 2026-12-18).
#[test]
fn traditional_epub_captions_are_centred_over_their_table() {
    let (source, styles) = styled(
        r#"<html><body><table><caption id="caption">Arrivals</caption>
        <tr><td>Morning ferry</td></tr></table></body></html>"#,
        crate::BaseStylesheet::Auto,
    );
    let caption = element(&source, &styles, "caption");
    assert_eq!(caption.alignment, Some(Alignment::Center));
    assert_eq!(caption.background, Some(238));
}

// KOReader's fb2.css: `a[type="note"] { vertical-align: super; font-size: 70%;
// text-decoration: none }` (seen side by side 2026-12-18).
#[test]
fn fictionbook_note_links_are_small_raised_and_not_underlined() {
    let (source, styles) = styled(
        r##"<html><body><p>Ruler<a id="note" class="fb2-note" href="#n1">1</a>.</p><p id="n1">Note</p></body></html>"##,
        crate::BaseStylesheet::FictionBook,
    );
    let note = element(&source, &styles, "note");
    assert!((note.size_scale - 0.7).abs() < 0.001, "{}", note.size_scale);
    assert!(!note.decoration.underline);
}

#[test]
fn epub_small_and_big_elements_step_the_font_size_as_html5_css_does() {
    // KOReader's epub.css builds on html5.css: `big { font-size: larger }`,
    // `small { font-size: smaller }` (seen beside the pinned runtime 2026-12-19).
    for sheet in [crate::BaseStylesheet::Auto, crate::BaseStylesheet::HtmlStandard] {
        let (source, styles) = styled(
            "<html><body><p id='p'>Text <small id='s'>small</small> <big id='b'>big</big></p></body></html>",
            sheet,
        );
        let body = element(&source, &styles, "p").size_scale;
        assert!(element(&source, &styles, "s").size_scale < body * 0.95, "{sheet:?}");
        assert!(element(&source, &styles, "b").size_scale > body * 1.05, "{sheet:?}");
    }
}

#[test]
fn epub_element_defaults_follow_pinned_html5_css() {
    // The pinned runtime's epub.css builds on html5.css; check its element
    // rules that change how running text reads.
    let (source, styles) = styled(
        concat!(
            "<html><body><p id='p'>",
            "<address id='address'>a</address><cite id='cite'>c</cite><dfn id='dfn'>d</dfn>",
            "<var id='var'>v</var><abbr id='abbr' title='t'>ab</abbr><acronym id='acronym' title='t'>ac</acronym>",
            "<ins id='ins'>i</ins><del id='del'>d</del><strike id='strike'>s</strike>",
            "<sub id='sub'>2</sub><sup id='sup'>3</sup><font id='font' size='5'>f</font>",
            "</p><center id='center'>c</center><p id='pc' align='center'>p</p>",
            "<div id='dr' align='right'>r</div></body></html>"
        ),
        crate::BaseStylesheet::Auto,
    );
    let body = element(&source, &styles, "p").size_scale;
    let mut misses = Vec::new();
    for id in ["address", "cite", "dfn", "var"] {
        if element(&source, &styles, id).font_style != parley::FontStyle::Italic {
            misses.push(format!("{id} not italic"));
        }
    }
    for id in ["abbr", "acronym", "ins"] {
        if !element(&source, &styles, id).decoration.underline {
            misses.push(format!("{id} not underlined"));
        }
    }
    for id in ["del", "strike"] {
        if !element(&source, &styles, id).decoration.strike {
            misses.push(format!("{id} not struck"));
        }
    }
    for id in ["sub", "sup"] {
        if element(&source, &styles, id).size_scale >= body {
            misses.push(format!("{id} not smaller"));
        }
    }
    if element(&source, &styles, "font").size_scale <= body {
        misses.push("font size=5 not larger".into());
    }
    for (id, want) in [
        ("center", Alignment::Center),
        ("pc", Alignment::Center),
        ("dr", Alignment::Right),
    ] {
        if element(&source, &styles, id).alignment != Some(want) {
            misses.push(format!("{id} alignment {:?}", element(&source, &styles, id).alignment));
        }
    }
    assert!(misses.is_empty(), "{misses:?}");
}

#[test]
fn html_standard_links_use_the_pinned_blue_ink_and_underline() {
    // Pinned html5.css: `a[href] { color: #00E; text-decoration: underline }`.
    let markup = r##"<html><body><p><a id="link" href="#target">A link.</a> <a id="anchor">No link.</a></p></body></html>"##;
    let (source, styles) = styled(markup, crate::BaseStylesheet::HtmlStandard);
    let link = element(&source, &styles, "link");
    let ink = link.text_ink.expect("a link colour");
    assert!(ink < 64, "#00E is a dark ink on grayscale, got {ink}");
    assert!(link.decoration.underline, "links are underlined");
    let anchor = element(&source, &styles, "anchor");
    assert_eq!(anchor.text_ink, None);
    assert!(!anchor.decoration.underline);
}

// KOReader's epub.css and html5.css hide EPUB 3 page-number markers, which
// sometimes carry the printed page number as text ("page 4" mid-sentence).
// Seen in a private-corpus textbook beside the pinned runtime (2026-12-20).
#[test]
fn epub_pagebreak_markers_with_text_are_hidden_as_in_koreader() {
    let markup = "<html xmlns:epub='http://www.idpf.org/2007/ops'><head><style>.page-number { float: right; border-top: 1px solid #000; }</style></head><body><p>Accountants recognize <span class='page-number' epub:type='pagebreak' id='marker' title='page-4'>page 4</span>what types of information.</p></body></html>";
    for selection in [
        crate::BaseStylesheet::Auto,
        crate::BaseStylesheet::Traditional,
        crate::BaseStylesheet::HtmlStandard,
    ] {
        let (source, styles) = styled(markup, selection);
        assert!(
            element(&source, &styles, "marker").flow.suppressed,
            "{selection:?} hides the marker"
        );
    }
    let (source, styles) = styled(markup, crate::BaseStylesheet::None);
    assert!(!element(&source, &styles, "marker").flow.suppressed);
}
