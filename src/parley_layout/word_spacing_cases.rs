use super::*;
use crate::WordSpacePercent;

struct FloatEpubVariant(std::path::PathBuf);

impl FloatEpubVariant {
    fn with_card_size(width: u32, height: u32) -> Self {
        Self::transform_chapter(|markup| {
            let original = ".card { float:left; width:300px; height:200px; margin:0 24px 12px 0; background:#ccc }";
            let resized = format!(
                ".card {{ float:left; width:{width}px; height:{height}px; margin:0 24px 12px 0; background:#ccc }}"
            );
            assert!(
                markup.contains(original),
                "the source float style must match"
            );
            markup.replace(original, &resized)
        })
    }

    fn with_preformatted_paragraph(words: &str) -> Self {
        Self::transform_chapter(|markup| {
            let paragraph = format!("<p>{words}</p>");
            let preformatted = format!("<pre style=\"white-space:pre-wrap\">{words}</pre>");
            assert!(
                markup.contains(&paragraph),
                "the source paragraph must match"
            );
            markup.replace(&paragraph, &preformatted)
        })
    }

    fn transform_chapter(transform: impl FnOnce(String) -> String) -> Self {
        use std::io::{Read as _, Write as _};
        use std::sync::atomic::{AtomicUsize, Ordering};

        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let source = std::fs::read(crate::test_fixture("word-spacing-float.epub")).unwrap();
        let mut input = zip::ZipArchive::new(std::io::Cursor::new(source)).unwrap();
        let mut chapter = String::new();
        input
            .by_name("OEBPS/c.xhtml")
            .unwrap()
            .read_to_string(&mut chapter)
            .unwrap();
        let chapter = transform(chapter).into_bytes();
        let path = std::env::temp_dir().join(format!(
            "reader-word-spacing-float-{}-{}.epub",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .unwrap();
        let fixture = Self(path);
        let mut output = zip::ZipWriter::new(file);
        for name in [
            "mimetype",
            "META-INF/container.xml",
            "OEBPS/content.opf",
            "OEBPS/c.xhtml",
        ] {
            let bytes = if name == "OEBPS/c.xhtml" {
                chapter.clone()
            } else {
                let mut bytes = Vec::new();
                input
                    .by_name(name)
                    .unwrap()
                    .read_to_end(&mut bytes)
                    .unwrap();
                bytes
            };
            let compression = if name == "mimetype" {
                zip::CompressionMethod::Stored
            } else {
                zip::CompressionMethod::Deflated
            };
            output
                .start_file(
                    name,
                    zip::write::SimpleFileOptions::default().compression_method(compression),
                )
                .unwrap();
            output.write_all(&bytes).unwrap();
        }
        output.finish().unwrap();
        fixture
    }
}

impl Drop for FloatEpubVariant {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn shaped(
    text: &str,
    pair: Option<WordSpacePercent>,
    width: f32,
    preserved: &[Range<usize>],
) -> Layout<PaintBrush> {
    let mut fonts =
        crate::font_context(&[crate::test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap();
    let mut context: LayoutContext<PaintBrush> = LayoutContext::new();
    let mut builder = context.ranged_builder(&mut fonts, text, 1.0, true);
    builder.push_default(StyleProperty::FontSize(40.0));
    let mut layout = builder.build(text);
    if let Some(pair) = pair {
        layout.set_word_spacing_percent(text, pair.scaling, pair.minimum, preserved);
    }
    layout.break_all_lines(Some(width));
    layout.align(Alignment::Start, AlignmentOptions::default());
    layout
}

fn shaped_with_condensible_wraps(
    text: &str,
    pair: WordSpacePercent,
    width: f32,
    preserved: &[Range<usize>],
    condensible_wraps: &[Range<usize>],
    protected: &[Range<usize>],
) -> Layout<PaintBrush> {
    let mut fonts =
        crate::font_context(&[crate::test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap();
    let mut context: LayoutContext<PaintBrush> = LayoutContext::new();
    let mut builder = context.ranged_builder(&mut fonts, text, 1.0, true);
    builder.push_default(StyleProperty::FontSize(40.0));
    let mut layout = builder.build(text);
    layout.set_word_spacing_percent_with_condensible_wraps(
        text,
        pair.scaling,
        pair.minimum,
        preserved,
        condensible_wraps,
        protected,
    );
    layout.break_all_lines(Some(width));
    layout.align(Alignment::Start, AlignmentOptions::default());
    layout
}

fn shaped_with_fit_tolerance(text: &str, width: f32, tolerance: f32) -> Layout<PaintBrush> {
    let mut fonts =
        crate::font_context(&[crate::test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap();
    let mut context: LayoutContext<PaintBrush> = LayoutContext::new();
    let mut builder = context.ranged_builder(&mut fonts, text, 1.0, true);
    builder.push_default(StyleProperty::FontSize(40.0));
    let mut layout = builder.build(text);
    let mut breaker = layout.break_lines();
    breaker.state_mut().set_fit_tolerance(tolerance);
    breaker.break_remaining(width);
    layout.align(Alignment::Start, AlignmentOptions::default());
    layout
}

fn shaped_with_cre_pixel_fit(text: &str, pair: WordSpacePercent, width: f32) -> Layout<PaintBrush> {
    let mut fonts =
        crate::font_context(&[crate::test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap();
    let mut context: LayoutContext<PaintBrush> = LayoutContext::new();
    let mut builder = context.ranged_builder(&mut fonts, text, 1.0, true);
    builder.push_default(StyleProperty::FontSize(40.0));
    let mut layout = builder.build(text);
    layout.set_word_spacing_percent(text, pair.scaling, pair.minimum, &[]);
    let mut breaker = layout.break_lines();
    breaker.state_mut().set_cre_pixel_advances(true);
    breaker.break_remaining(width);
    layout.align(Alignment::Start, AlignmentOptions::default());
    layout
}

fn advance(layout: &Layout<PaintBrush>, offset: usize) -> f32 {
    parley::Cluster::from_byte_index(layout, offset)
        .unwrap()
        .advance()
}

#[test]
fn percent_scales_selected_font_spaces_but_not_fixed_spaces_or_letters() {
    let text = "A B\u{a0}C\u{2003}D";
    let normal = shaped(text, None, 2000., &[]);
    let changed = shaped(
        text,
        Some(WordSpacePercent {
            scaling: 95,
            minimum: 100,
        }),
        2000.,
        &[],
    );
    for (at, ch) in text.char_indices() {
        if matches!(ch, ' ' | '\u{a0}') {
            // CREngine rounds the natural space to whole pixels, then truncates the
            // scaled width (lvtextfm.cpp: char_width * percent / 100).
            let expected = (advance(&normal, at).round() * 0.95).floor();
            assert!(
                (advance(&changed, at) - expected).abs() < 0.01,
                "{ch:?}: got {} expected {expected}",
                advance(&changed, at)
            );
        } else {
            assert!(
                (advance(&changed, at) - advance(&normal, at)).abs() < 0.01,
                "{ch:?}"
            );
        }
    }
}

#[test]
fn shrink_admits_a_word_only_when_needed_and_obeys_minimum() {
    let text = "alpha beta gamma";
    let pair = WordSpacePercent {
        scaling: 100,
        minimum: 50,
    };
    let wide = shaped(text, Some(pair), 2000., &[]);
    let natural = wide.get(0).unwrap().metrics().advance;
    let spaces: Vec<_> = text
        .match_indices(' ')
        .map(|(at, _)| (at, advance(&wide, at)))
        .collect();
    let capacity: f32 = spaces.iter().map(|(_, width)| width * 0.5).sum();
    let target = natural - capacity * 0.5;
    let fitted = shaped(text, Some(pair), target, &[]);
    let rigid = shaped(
        text,
        Some(WordSpacePercent {
            minimum: 100,
            ..pair
        }),
        target,
        &[],
    );
    assert_eq!(fitted.len(), 1);
    assert!(rigid.len() > 1);
    assert!((fitted.get(0).unwrap().metrics().advance - target).abs() < 0.02);
    for (at, width) in &spaces {
        let fitted_width = advance(&fitted, *at);
        assert!(fitted_width >= *width * 0.5 - 0.01);
        assert!(fitted_width < *width);
        assert!((advance(&wide, *at) - *width).abs() < 0.01);
    }
    let too_narrow = shaped(text, Some(pair), natural - capacity - 1.0, &[]);
    assert!(
        too_narrow.len() > 1,
        "must not exceed permitted condensing to fit the final word"
    );
}

#[test]
#[ignore = "CREngine pixel parity was retired on 2026-12-14 (docs/plan.md, Direction reset). This pins CREngine line-fit geometry, not reading behavior."]
fn cre_pixel_condensing_uses_rounded_line_end_overflow_and_keeps_fractional_paint_width() {
    let text = "alpha beta gamma delta epsilon zeta eta theta";
    let pair = WordSpacePercent {
        scaling: 100,
        minimum: 50,
    };
    let natural = shaped(text, Some(pair), 2000.0, &[]);
    let line = natural.get(0).unwrap();
    let painted_width = line.metrics().advance;
    let fit_width: f32 = line
        .items()
        .filter_map(|item| match item {
            PositionedLayoutItem::GlyphRun(run) => {
                Some(run.glyphs().map(|glyph| glyph.advance.round()).sum::<f32>())
            }
            PositionedLayoutItem::InlineBox(_) => None,
        })
        .sum();
    let capacity: f32 = text
        .match_indices(' ')
        .map(|(at, _)| (advance(&natural, at).round() * 0.5).floor())
        .sum();
    assert!(capacity > 0.0);

    let requested_shrink = capacity / 2.0;
    let available = fit_width - requested_shrink;
    let fitted = shaped_with_cre_pixel_fit(text, pair, available);

    assert_eq!(fitted.len(), 1);
    assert!(
        (fitted.get(0).unwrap().metrics().advance - (painted_width - requested_shrink)).abs()
            < 0.01,
        "the paint width should spend the fit-derived shrink while retaining fractional glyph advances"
    );
}

#[test]
fn preserved_contour_wrap_spaces_can_condense_without_scaling_preformatted_spaces() {
    let text = "alpha beta";
    let space = 5..6;
    let natural = shaped(text, None, 2000.0, &[]);
    let width = natural.get(0).unwrap().metrics().advance - 1.0;
    let pair = WordSpacePercent {
        scaling: 100,
        minimum: 50,
    };
    let beta = text.find("beta").unwrap();
    let line_with_beta = |layout: &Layout<PaintBrush>| {
        layout
            .lines()
            .position(|line| line.text_range().contains(&beta))
            .unwrap()
    };

    let rigid = shaped(text, Some(pair), width, std::slice::from_ref(&space));
    assert!(line_with_beta(&rigid) > 0);

    let contour = shaped_with_condensible_wraps(
        text,
        pair,
        width,
        std::slice::from_ref(&space),
        std::slice::from_ref(&space),
        &[],
    );
    assert_eq!(line_with_beta(&contour), 0);
    assert!(
        (advance(&contour, space.start) - (advance(&natural, space.start) - 1.0)).abs() < 0.01,
        "the contour space should shrink only by the one pixel needed to fit beta"
    );

    let preformatted = shaped_with_condensible_wraps(
        text,
        pair,
        width,
        std::slice::from_ref(&space),
        std::slice::from_ref(&space),
        std::slice::from_ref(&space),
    );
    assert!(line_with_beta(&preformatted) > 0);
}

#[test]
fn preserved_contour_budget_runs_from_natural_gap_to_scaled_minimum() {
    let text = "alpha beta";
    let space = 5..6;
    let natural = shaped(text, None, 2000.0, &[]);
    let natural_width = natural.get(0).unwrap().metrics().advance;
    let cre_natural_space = advance(&natural, space.start).round();
    let scaling = 75;
    let minimum = 50;
    let cre_scaled_space = (cre_natural_space * f32::from(scaling) / 100.0).floor();
    let condensing = (cre_scaled_space * f32::from(100 - minimum) / 100.0).floor();
    let natural_to_minimum = cre_natural_space - cre_scaled_space + condensing;
    assert!(natural_to_minimum > condensing);

    let pair = WordSpacePercent { scaling, minimum };
    let preserved = std::slice::from_ref(&space);
    let fitted_at_scaled_minimum = shaped_with_condensible_wraps(
        text,
        pair,
        natural_width - natural_to_minimum + 0.1,
        preserved,
        preserved,
        &[],
    );
    let beta = text.find("beta").unwrap();
    assert_eq!(
        fitted_at_scaled_minimum
            .lines()
            .position(|line| line.text_range().contains(&beta)),
        Some(0),
        "a preserved contour gap should shrink from natural width to the scaled minimum"
    );

    let below_scaled_minimum = shaped_with_condensible_wraps(
        text,
        pair,
        natural_width - natural_to_minimum - 0.1,
        preserved,
        preserved,
        &[],
    );
    assert_ne!(
        below_scaled_minimum
            .lines()
            .position(|line| line.text_range().contains(&beta)),
        Some(0),
        "a preserved contour gap must not shrink below CRE's scaled minimum"
    );

    let unpressured = shaped_with_condensible_wraps(text, pair, 2000.0, preserved, preserved, &[]);
    assert!((advance(&unpressured, space.start) - advance(&natural, space.start)).abs() < 0.01);
}

#[test]
fn bounded_fit_tolerance_admits_fractional_overflow_without_changing_line_geometry() {
    let text = "alpha beta";
    let natural = shaped(text, None, 2000.0, &[]);
    let natural_width = natural.get(0).unwrap().metrics().advance;
    let available = natural_width - 1.0;
    let exact_fit = shaped_with_fit_tolerance(text, available, 0.0);
    let cre_fit = shaped_with_fit_tolerance(text, available, 1.25);

    assert_eq!(exact_fit.len(), 2);
    assert_eq!(cre_fit.len(), 1);
    assert!(cre_fit.get(0).unwrap().metrics().advance > available);
    assert!(cre_fit.get(0).unwrap().metrics().advance <= available + 1.25);
    assert!((cre_fit.get(0).unwrap().metrics().advance - natural_width).abs() < 0.01);
}

#[test]
fn float_condensing_is_limited_to_lines_with_narrowed_inline_bounds() {
    assert!(float_contour_restricts_line(416.0, 1156.0, 1156.0));
    assert!(float_contour_restricts_line(0.0, 740.0, 1156.0));
    assert!(!float_contour_restricts_line(0.0, 1156.0, 1156.0));
    assert!(!float_contour_restricts_line(f32::NAN, 740.0, 1156.0));
}

#[test]
fn prefix_and_preformatted_locks_keep_their_gap_and_nbsp_remains_unbreakable() {
    let text = "\u{a0}— \" alpha\u{a0}beta gamma delta";
    let normal = shaped(text, None, 2000., &[]);
    let pair = WordSpacePercent {
        scaling: 100,
        minimum: 25,
    };
    let natural = normal.get(0).unwrap().metrics().advance;
    let fitted = shaped(text, Some(pair), natural - 2., &[]);
    assert_eq!(fitted.len(), 1);
    for at in [0, 5, 7] {
        assert!((advance(&fitted, at) - advance(&normal, at)).abs() < 0.01);
    }
    let nbsp = text.find("alpha").unwrap() + "alpha".len();
    assert!(advance(&fitted, nbsp) < advance(&normal, nbsp));
    let preserved = shaped(text, Some(WordSpacePercent::SMALL), 2000., &[0..text.len()]);
    assert_eq!(
        normal.get(0).unwrap().metrics().advance,
        preserved.get(0).unwrap().metrics().advance
    );
    for line in shaped("alpha\u{a0}beta gamma", Some(pair), 150., &[]).lines() {
        assert_ne!(line.text_range().end, "alpha\u{a0}".len());
    }
}

#[test]
fn all_word_spacing_settings_keep_canonical_source() {
    let path = crate::test_fixture("field-notes-epub3.epub");
    let fonts = [crate::test_fixture("fonts/NotoSans-Regular.ttf")];
    let make = |pair| {
        crate::Probe::open(
            &path,
            crate::Engine::Parley,
            &fonts,
            Settings {
                percent_word_spacing: pair,
                ..Settings::default()
            },
            0,
        )
        .unwrap()
    };
    // No stored pair lays out as Medium (`missing_percentage_policy_lays_out_as_medium`);
    // every preset, and the rigid 100%/100% pair, must keep the same source and anchors.
    let old = make(None);
    for pair in [
        WordSpacePercent {
            scaling: 100,
            minimum: 100,
        },
        WordSpacePercent::SMALL,
        WordSpacePercent::MEDIUM,
        WordSpacePercent::LARGE,
    ] {
        let changed = make(Some(pair));
        assert_eq!(old.source.revision, changed.source.revision);
        for (a, b) in old.source.blocks.iter().zip(&changed.source.blocks) {
            assert_eq!((a.key, &a.text), (b.key, &b.text));
            for word in crate::selection::word_ranges(&a.text).take(5) {
                let start = old.anchor(a.key, word.start);
                let end = old.anchor(a.key, word.end);
                let selected = changed.select_range(&start, &end).unwrap();
                assert_eq!(selected.text, a.text[word]);
                let page = changed.page_for(&start).unwrap();
                let boxes = changed.selection_rects(page, &selected);
                assert!(!boxes.is_empty());
            }
        }
    }
}

#[test]
fn multiline_condensing_justification_and_tracking_keep_copy_word_hits_and_links() {
    let path = crate::test_fixture("field-notes-epub3.epub");
    let fonts = [crate::test_fixture("fonts/NotoSans-Regular.ttf")];
    let paragraph="The returning boats cross the harbor while careful readers follow every word along the shore. ".repeat(8);
    let markup = format!(
        "<html><body><p id='start'>Before the voyage <a href='#end'>returning boats</a> {paragraph}</p><p id='end'>Arrival.</p></body></html>"
    );
    for pair in [
        WordSpacePercent::SMALL,
        WordSpacePercent::MEDIUM,
        WordSpacePercent::LARGE,
    ] {
        let probe = crate::Probe::from_book_content(
            Book::open(&path).unwrap(),
            crate::Engine::Parley,
            &fonts,
            Settings {
                width: 420,
                height: 460,
                margin: 12,
                font_size: 38.,
                percent_word_spacing: Some(pair),
                alignment: crate::TextAlignment::Justify,
                word_expansion: 15,
                letter_spacing: 0.5,
                automatic_hyphenation: false,
                disable_soft_hyphens: true,
                ..Settings::default()
            },
            0,
            Some(markup.clone()),
        )
        .unwrap();
        assert!(probe.page_count() > 1);
        let block = &probe.source.blocks[0];
        let all = probe
            .select_range(
                &probe.anchor(block.key, 0),
                &probe.anchor(block.key, block.text.len()),
            )
            .unwrap();
        assert_eq!(all.text, block.text);
        let mut hits = 0;
        for range in crate::selection::word_ranges(&block.text)
            .filter(|range| range.len() > 4)
            .take(35)
        {
            let start = probe.anchor(block.key, range.start);
            let end = probe.anchor(block.key, range.end);
            let selected = probe.select_range(&start, &end).unwrap();
            let page = probe.page_for(&start).unwrap();
            let boxes = probe.selection_rects(page, &selected);
            if let [rect] = &boxes[..] {
                let (x, y) = (
                    (rect.x + rect.width / 2) as f32,
                    (rect.y + rect.height / 2) as f32,
                );
                assert_eq!(probe.word_at(page, x, y).unwrap(), selected);
                if block
                    .links
                    .iter()
                    .any(|link| link.bytes.contains(&range.start))
                {
                    assert_eq!(
                        probe.link_at(page, x, y).unwrap().fragment.as_deref(),
                        Some("end")
                    );
                }
                hits += 1;
            }
        }
        assert!(
            hits >= 20,
            "enough independent source-to-pixel-to-source word checks"
        );
    }
}

#[test]
fn candidate_rewind_repeated_layout_and_forced_break_reset_do_not_carry_capacity() {
    let pair = WordSpacePercent {
        scaling: 95,
        minimum: 25,
    };
    let prefix = format!("{}\n", "one two three four five six ".repeat(5));
    let suffix = "\u{a0}— Albatross beta extraordinary delta epsilon zeta eta theta";
    let text = format!("{prefix}{suffix}");
    let width = 290.0;
    let mut joined = shaped(&text, Some(pair), width, &[]);
    let separate = shaped(suffix, Some(pair), width, &[]);
    let expected: Vec<_> = separate.lines().map(|line| line.text_range()).collect();
    let actual: Vec<_> = joined
        .lines()
        .map(|line| line.text_range())
        .filter(|r| r.start >= prefix.len())
        .map(|r| r.start - prefix.len()..r.end - prefix.len())
        .collect();
    assert_eq!(actual, expected);
    let old: Vec<_> = joined
        .lines()
        .map(|line| (line.text_range(), line.metrics().advance))
        .collect();
    joined.break_all_lines(Some(width));
    joined.align(Alignment::Start, AlignmentOptions::default());
    let again: Vec<_> = joined
        .lines()
        .map(|line| (line.text_range(), line.metrics().advance))
        .collect();
    assert_eq!(again, old);
    let after_break = prefix.len();
    assert!((advance(&joined, after_break) - advance(&separate, 0)).abs() < 0.01);
}

#[test]
fn trailing_picture_only_line_keeps_source_caret_and_cannot_borrow_old_space_capacity() {
    let text = "alpha beta gamma delta epsilon";
    let mut fonts =
        crate::font_context(&[crate::test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap();
    let mut context: LayoutContext<PaintBrush> = LayoutContext::new();
    let mut builder = context.ranged_builder(&mut fonts, text, 1.0, true);
    builder.push_default(StyleProperty::FontSize(40.0));
    builder.push_inline_box(parley::InlineBox {
        id: 1,
        index: text.len(),
        kind: parley::InlineBoxKind::InFlow,
        width: 350.0,
        height: 90.0,
        baseline: None,
        vertical_align: parley::VerticalAlign::BASELINE,
    });
    let mut layout = builder.build(text);
    layout.set_word_spacing_percent(text, 95, 25, &[]);
    layout.break_all_lines(Some(290.0));
    // A final cursor line may follow an overflowing inline box; inspect the
    // line that actually owns the picture rather than assuming it is last.
    let last = layout
        .lines()
        .find(|line| {
            line.items()
                .any(|item| matches!(item, PositionedLayoutItem::InlineBox(_)))
        })
        .unwrap();
    assert!(
        last.runs().next().is_none(),
        "{:?}",
        last.runs().map(|run| run.text_range()).collect::<Vec<_>>()
    );
    assert_eq!(last.text_range(), text.len()..text.len());
    assert_eq!(last.metrics().advance, 350.0);
    for line in layout.lines() {
        let range = line.text_range();
        assert!(range.start <= range.end && range.end <= text.len());
    }
}

#[test]
fn measured_space_scaling_includes_tracking_and_extreme_bounds_keep_gaps_nonnegative() {
    let text = "alpha beta";
    let load = |pair: Option<WordSpacePercent>, width: f32| {
        let mut fonts =
            crate::font_context(&[crate::test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap();
        let mut context: LayoutContext<PaintBrush> = LayoutContext::new();
        let mut builder = context.ranged_builder(&mut fonts, text, 1.0, true);
        builder.push_default(StyleProperty::FontSize(12.0));
        builder.push_default(StyleProperty::LetterSpacing(-1.0));
        let mut layout = builder.build(text);
        if let Some(pair) = pair {
            layout.set_word_spacing_percent(text, pair.scaling, pair.minimum, &[]);
        }
        layout.break_all_lines(Some(width));
        layout.align(Alignment::Start, AlignmentOptions::default());
        layout
    };
    let old = load(None, 1000.);
    let pair = WordSpacePercent {
        scaling: 10,
        minimum: 25,
    };
    let natural = load(Some(pair), 1000.);
    let at = text.find(' ').unwrap();
    // Whole-pixel natural width, then truncated scaled width (CREngine rule).
    let expected = (advance(&old, at).round() * 0.1).floor();
    assert!((advance(&natural, at) - expected).abs() < 0.001);
    let target = natural.get(0).unwrap().metrics().advance - advance(&natural, at) * 0.5;
    let condensed = load(Some(pair), target);
    assert_eq!(condensed.len(), 1);
    assert!(advance(&condensed, at) >= advance(&natural, at) * 0.25 - 0.001);
    assert!(advance(&condensed, at) >= 0.0);
}

// Same ten words as tests/fixtures/word-spacing-engine.epub, measured at 42 px with
// the KOReader check scripts/koreader-word-spacing-check.lua. CREngine changes each
// space by exactly -1 px at 95% and -3 px at 75%, which is the integer rule
// floor(round(space) * percent / 100) - round(space) with round(space) = 11.
#[test]
fn space_deltas_match_the_koreader_oracle_at_42_px() {
    let text = "aaa aab aac aad aae aaf aag aah aai aaj";
    let load = |pair: Option<WordSpacePercent>| {
        let mut fonts =
            crate::font_context(&[crate::test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap();
        let mut context: LayoutContext<PaintBrush> = LayoutContext::new();
        let mut builder = context.ranged_builder(&mut fonts, text, 1.0, true);
        builder.push_default(StyleProperty::FontSize(42.0));
        let mut layout = builder.build(text);
        if let Some(pair) = pair {
            layout.set_word_spacing_percent(text, pair.scaling, pair.minimum, &[]);
        }
        layout.break_all_lines(Some(10_000.));
        layout.align(Alignment::Start, AlignmentOptions::default());
        layout
    };
    let normal = load(None);
    let spaces: Vec<usize> = text.match_indices(' ').map(|(at, _)| at).collect();
    let base = advance(&normal, spaces[0]);
    assert_eq!(base.round(), 11.0, "space width at 42 px");
    // The scaled space is a whole pixel count: floor(11 * percent / 100).
    for (scaling, expected_width) in [(95u16, 10.0_f32), (75, 8.0)] {
        let changed = load(Some(WordSpacePercent {
            scaling,
            minimum: 100,
        }));
        for &at in &spaces {
            let width = advance(&changed, at);
            assert!(
                (width - expected_width).abs() < 0.01,
                "scale {scaling}: space at {at} is {width}, expected {expected_width}"
            );
        }
    }
}

#[test]
fn missing_percentage_policy_lays_out_as_medium() {
    let path = crate::test_fixture("field-notes-epub3.epub");
    let fonts = [crate::test_fixture("fonts/NotoSans-Regular.ttf")];
    let text = "alpha beta";
    let markup = format!("<html><body><p>{text}</p></body></html>");
    let natural = shaped(text, None, 2000.0, &[]);
    let width = (natural.get(0).unwrap().metrics().advance.floor() as u32).saturating_sub(2);
    let positions = |pair: Option<WordSpacePercent>, width: u32, word_spacing: f32| {
        let probe = crate::Probe::from_book_content(
            Book::open(&path).unwrap(),
            crate::Engine::Parley,
            &fonts,
            Settings {
                width,
                height: 800,
                margin: 0,
                font_size: 40.0,
                word_spacing,
                percent_word_spacing: pair,
                ..Settings::default()
            },
            0,
            Some(markup.clone()),
        )
        .unwrap();
        let block = &probe.source.blocks[0];
        crate::selection::word_ranges(&block.text)
            .into_iter()
            .map(|range| {
                let start = probe.anchor(block.key, range.start);
                let end = probe.anchor(block.key, range.end);
                let selected = probe.select_range(&start, &end).unwrap();
                let page = probe.page_for(&start).unwrap();
                let rectangles = probe.selection_rects(page, &selected);
                (rectangles[0].x, rectangles[0].y)
            })
            .collect::<Vec<_>>()
    };

    // With nothing stored, layout uses Medium (95% scaling, 75% minimum): the default the
    // reading settings show and KOReader's DCREREADER_CONFIG_WORD_SPACING_MEDIUM.
    for width in [width, width + 40, 2000] {
        let default_policy = positions(None, width, 0.0);
        assert_eq!(default_policy.len(), 2);
        assert_eq!(
            default_policy,
            positions(Some(WordSpacePercent::MEDIUM), width, 0.0),
            "the unconfigured policy lays out exactly as Medium at {width} px"
        );
    }
}

#[test]
fn legacy_additive_word_spacing_applies_without_a_percentage_pair() {
    let path = crate::test_fixture("field-notes-epub3.epub");
    let fonts = [crate::test_fixture("fonts/NotoSans-Regular.ttf")];
    let text = "alpha beta";
    let markup = format!("<html><body><p>{text}</p></body></html>");
    let width = 600;
    let height = 800;
    let make_probe = |pair: Option<WordSpacePercent>, word_spacing: f32| {
        crate::Probe::from_book_content(
            Book::open(&path).unwrap(),
            crate::Engine::Parley,
            &fonts,
            Settings {
                width,
                height,
                margin: 0,
                font_size: 40.0,
                word_spacing,
                percent_word_spacing: pair,
                ..Settings::default()
            },
            0,
            Some(markup.clone()),
        )
        .unwrap()
    };
    let positions = |probe: &crate::Probe| {
        let block = &probe.source.blocks[0];
        crate::selection::word_ranges(&block.text)
            .into_iter()
            .map(|range| {
                let start = probe.anchor(block.key, range.start);
                let end = probe.anchor(block.key, range.end);
                let selected = probe.select_range(&start, &end).unwrap();
                let page = probe.page_for(&start).unwrap();
                let rectangles = probe.selection_rects(page, &selected);
                (rectangles[0].x, rectangles[0].y)
            })
            .collect::<Vec<_>>()
    };

    let rigid = Some(WordSpacePercent {
        scaling: 100,
        minimum: 100,
    });
    // Legacy pixel spacing applies only when no percentage pair is stored. Keep the
    // first two words on the same line so the comparison measures their gap, not a wrap.
    let mut without_probe = make_probe(rigid, 0.0);
    let mut legacy_probe = make_probe(None, 3.0);
    let mut percentage_probe = make_probe(rigid, 3.0);
    let without_additive = positions(&without_probe);
    let with_additive = positions(&legacy_probe);
    let with_percentage_pair = positions(&percentage_probe);
    assert_eq!(
        with_additive[1].1, without_additive[1].1,
        "the compared word must remain on the same line"
    );
    assert_eq!(
        with_additive[1].0 - without_additive[1].0,
        3,
        "missing percentage settings must retain Reader's additive word spacing: baseline={without_additive:?}, legacy={with_additive:?}"
    );
    assert_eq!(
        with_percentage_pair, without_additive,
        "a stored percentage pair takes precedence over a legacy pixel value"
    );
    if let Some(dir) = std::env::var_os("READER_WORD_SPACING_SCREENSHOTS") {
        let dir = std::path::PathBuf::from(dir);
        image::save_buffer(
            dir.join("word-spacing-legacy-additive.png"),
            &legacy_probe.capture(0).unwrap(),
            width,
            height,
            image::ColorType::L8,
        )
        .unwrap();
        image::save_buffer(
            dir.join("word-spacing-percentage-mode.png"),
            &percentage_probe.capture(0).unwrap(),
            width,
            height,
            image::ColorType::L8,
        )
        .unwrap();
    }
}

// The same 24 words as tests/fixtures/word-spacing-wrapped.epub, laid out through
// Reader's paragraph path at 42 px in a 1156 px text width (the KOReader check
// scripts/koreader-word-spacing-lines-check.lua). Zero indent isolates the
// line-admission boundary from the default EPUB paragraph indent. CREngine keeps
// natural spaces on the wrapped first line and admits word 14 using whole-pixel
// glyph advances; only the final line shrinks.
#[test]
fn wrapped_paragraph_keeps_natural_spaces_on_the_first_line_and_shrinks_the_last() {
    let path = crate::test_fixture("word-spacing-wrapped.epub");
    let fonts = [crate::test_fixture("fonts/NotoSans-Regular.ttf")];
    let words: Vec<String> = (0..24)
        .map(|index| {
            format!(
                "a{}{}",
                char::from(b'a' + (index / 26) as u8),
                char::from(b'a' + (index % 26) as u8)
            )
        })
        .collect();
    let text = words.join(" ");
    let markup = format!(
        "<html><head><style>p {{ text-indent:0 }}</style></head><body><p>{text}</p></body></html>"
    );
    let screenshots =
        std::env::var_os("READER_WORD_SPACING_SCREENSHOTS").map(std::path::PathBuf::from);
    let positions = |pair: Option<WordSpacePercent>, screenshot: &str| {
        let mut probe = crate::Probe::from_book_content(
            Book::open(&path).unwrap(),
            crate::Engine::Parley,
            &fonts,
            Settings {
                width: 1264,
                height: 1606,
                margin: 54,
                font_size: 42.,
                render_dpi: 96,
                percent_word_spacing: pair,
                ..Settings::default()
            },
            0,
            Some(markup.clone()),
        )
        .unwrap();
        if let Some(directory) = &screenshots {
            std::fs::create_dir_all(directory).unwrap();
            image::save_buffer(
                directory.join(screenshot),
                &probe.capture(0).unwrap(),
                1264,
                1606,
                image::ColorType::L8,
            )
            .unwrap();
        }
        let block = &probe.source.blocks[0];
        assert_eq!(block.text, text);
        let mut out = Vec::new();
        for range in crate::selection::word_ranges(&block.text) {
            let start = probe.anchor(block.key, range.start);
            let end = probe.anchor(block.key, range.end);
            let selected = probe.select_range(&start, &end).unwrap();
            let page = probe.page_for(&start).unwrap();
            let boxes = probe.selection_rects(page, &selected);
            let [rect] = &boxes[..] else {
                panic!("one rect per word: {boxes:?}")
            };
            out.push((rect.y as f32, rect.x as f32));
        }
        out
    };
    let natural = positions(
        Some(WordSpacePercent {
            scaling: 100,
            minimum: 100,
        }),
        "word-spacing-24-word-100.png",
    );
    let scaled = positions(
        Some(WordSpacePercent {
            scaling: 95,
            minimum: 75,
        }),
        "word-spacing-24-word-95.png",
    );
    assert_eq!(natural.len(), 24);
    let natural_first_row = natural[0].0;
    let scaled_first_row = scaled[0].0;
    let natural_first_count = natural
        .iter()
        .take_while(|(row, _)| *row == natural_first_row)
        .count();
    let scaled_first_count = scaled
        .iter()
        .take_while(|(row, _)| *row == scaled_first_row)
        .count();
    assert_eq!(natural_first_count, 14);
    assert_eq!(scaled_first_count, 14);
    assert_eq!(natural[13].0, natural_first_row);
    assert!(natural[14].0 > natural_first_row);
    assert_eq!(scaled[13].0, scaled_first_row);
    assert!(scaled[14].0 > scaled_first_row);
    for (index, (&(_, x), &(_, scaled_x))) in natural.iter().zip(&scaled).enumerate().take(13) {
        assert!(
            (x - scaled_x).abs() < 0.5,
            "word {index} on the wrapped line moved by {}",
            scaled_x - x
        );
    }
    let (_, natural_last) = natural[23];
    let (_, scaled_last) = scaled[23];
    assert!(
        natural_last - scaled_last > 5.0,
        "last-line words must move left by one space reduction per space: natural={natural_last}, scaled={scaled_last}, delta={}",
        natural_last - scaled_last
    );
}

#[test]
fn real_float_epub_preserves_justification_and_moves_word_into_contour() {
    let words = std::fs::read_to_string(crate::test_fixture("word-spacing-float.words"))
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    let fonts = [crate::test_fixture("fonts/NotoSans-Regular.ttf")];
    let screenshots =
        std::env::var_os("READER_FLOAT_WORD_SPACING_SCREENSHOTS").map(std::path::PathBuf::from);
    let fixture = crate::test_fixture("word-spacing-float.epub");
    let positions = |book_path: &std::path::Path,
                     pair: WordSpacePercent,
                     alignment: crate::TextAlignment,
                     width: u32,
                     screenshot: Option<&str>| {
        let mut probe = crate::Probe::from_book_content(
            Book::open(book_path).unwrap(),
            crate::Engine::Parley,
            &fonts,
            Settings {
                width,
                height: 1606,
                margin: 54,
                font_size: 42.,
                line_height: 1.2,
                render_dpi: 96,
                float_mode: crate::FloatMode::PublisherHeight,
                alignment,
                percent_word_spacing: Some(pair),
                ..Settings::default()
            },
            0,
            None,
        )
        .unwrap();
        if let (Some(directory), Some(screenshot)) = (&screenshots, screenshot) {
            std::fs::create_dir_all(directory).unwrap();
            image::save_buffer(
                directory.join(screenshot),
                &probe.capture(0).unwrap(),
                width,
                1606,
                image::ColorType::L8,
            )
            .unwrap();
        }
        let paragraph = probe
            .source
            .blocks
            .iter()
            .find(|block| block.text.contains(&words[0]))
            .expect("the fixture paragraph contains the measured words");
        let ranges = crate::selection::word_ranges(&paragraph.text).collect::<Vec<_>>();
        assert_eq!(ranges.len(), words.len());
        ranges
            .into_iter()
            .zip(&words)
            .map(|(range, word)| {
                assert_eq!(&paragraph.text[range.clone()], word);
                let start = probe.anchor(paragraph.key, range.start);
                let end = probe.anchor(paragraph.key, range.end);
                let selected = probe.select_range(&start, &end).unwrap();
                let page = probe.page_for(&start).unwrap();
                let boxes = probe.selection_rects(page, &selected);
                let rect = boxes
                    .first()
                    .unwrap_or_else(|| panic!("fixture word has selection geometry: {word}"));
                (page, rect.y as f32, rect.x as f32)
            })
            .collect::<Vec<_>>()
    };
    let natural = positions(
        &fixture,
        WordSpacePercent {
            scaling: 100,
            minimum: 75,
        },
        crate::TextAlignment::Publisher,
        1264,
        None,
    );
    let scaled = positions(
        &fixture,
        WordSpacePercent {
            scaling: 95,
            minimum: 75,
        },
        crate::TextAlignment::Publisher,
        1264,
        None,
    );
    assert_eq!(natural.len(), words.len());
    assert_eq!(scaled.len(), words.len());
    let final_line_y = natural
        .iter()
        .map(|(_, y, _)| *y)
        .max_by(f32::total_cmp)
        .unwrap();
    let fully_justified_lines_match = natural
        .iter()
        .zip(&scaled)
        .filter(|((_, y, _), _)| *y < final_line_y)
        // Whole-pixel glyph advances round the scaled space width, so a
        // justified gap can land a word on the neighbouring pixel.
        .all(|((page, y, x), (current_page, current_y, current_x))| {
            page == current_page && y == current_y && (x - current_x).abs() <= 1.0
        });
    assert!(
        fully_justified_lines_match,
        "fully justified lines should retain their word positions at 95%; only the ragged final line may shift"
    );

    let start_aligned_natural = positions(
        &fixture,
        WordSpacePercent {
            scaling: 100,
            minimum: 75,
        },
        crate::TextAlignment::Start,
        1264,
        None,
    );
    let start_aligned_scaled = positions(
        &fixture,
        WordSpacePercent {
            scaling: 95,
            minimum: 75,
        },
        crate::TextAlignment::Start,
        1264,
        None,
    );
    let last = words.len() - 1;
    assert_eq!(start_aligned_natural.len(), words.len());
    assert_eq!(start_aligned_scaled.len(), words.len());
    let final_word_shift = start_aligned_natural[last].2 - start_aligned_scaled[last].2;
    assert!(
        final_word_shift >= 5.0,
        "start-aligned final-line words should reflect the 95% scaling; last-word shift={final_word_shift}"
    );
    let contour_shift = start_aligned_natural
        .iter()
        .zip(&start_aligned_scaled)
        .filter(|((_, y, x), _)| *y < 54.0 + 200.0 + 12.0 && *x > 54.0 + 300.0)
        .filter(|((base_page, base_y, _), (current_page, current_y, _))| {
            base_page != current_page || base_y != current_y
        })
        .count();
    assert!(
        contour_shift == 0,
        "95% spacing should preserve the float-contour line assignment when no word fits; moved contour words={contour_shift}"
    );

    let contour_natural = positions(
        &fixture,
        WordSpacePercent {
            scaling: 100,
            minimum: 75,
        },
        crate::TextAlignment::Publisher,
        930,
        Some("word-spacing-float-930-100.png"),
    );
    let contour_scaled = positions(
        &fixture,
        WordSpacePercent {
            scaling: 95,
            minimum: 75,
        },
        crate::TextAlignment::Publisher,
        930,
        Some("word-spacing-float-930-95.png"),
    );
    let moving_word = words.iter().position(|word| word == "stkr").unwrap();
    let (natural_page, natural_y, _) = contour_natural[moving_word];
    let (scaled_page, scaled_y, scaled_x) = contour_scaled[moving_word];
    let float_bottom = 54.0 + 200.0 + 12.0;
    let float_right = 54.0 + 300.0;
    assert_eq!(natural_page, scaled_page);
    assert!(
        natural_y >= float_bottom && scaled_y < float_bottom && scaled_x > float_right,
        "95% spacing should move stkr from below the float into its contour: natural=({natural_y}, {}), scaled=({scaled_y}, {scaled_x})",
        contour_natural[moving_word].2
    );

    for (float_width, float_height, page_width, natural_capture, scaled_capture) in [
        (
            220,
            120,
            930,
            "word-spacing-float-220x120-100.png",
            "word-spacing-float-220x120-95.png",
        ),
        (
            360,
            280,
            930,
            "word-spacing-float-360x280-100.png",
            "word-spacing-float-360x280-95.png",
        ),
    ] {
        let variant = FloatEpubVariant::with_card_size(float_width, float_height);
        let natural = positions(
            &variant.0,
            WordSpacePercent {
                scaling: 100,
                minimum: 75,
            },
            crate::TextAlignment::Start,
            page_width,
            Some(natural_capture),
        );
        let scaled = positions(
            &variant.0,
            WordSpacePercent {
                scaling: 95,
                minimum: 75,
            },
            crate::TextAlignment::Start,
            page_width,
            Some(scaled_capture),
        );
        let contour_right = (54 + float_width + 24) as f32;
        let contour_bottom = (54 + float_height + 12) as f32;
        for (label, positions) in [("100%", &natural), ("95%", &scaled)] {
            let beside = positions
                .iter()
                .filter(|(page, y, _)| *page == 0 && *y >= 54.0 && *y < contour_bottom)
                .collect::<Vec<_>>();
            assert!(
                !beside.is_empty(),
                "{float_width}x{float_height} float should have words alongside it at {label}"
            );
            assert!(
                beside.iter().all(|(_, _, x)| *x >= contour_right),
                "words must stay to the right of the {float_width}x{float_height} float at {label}"
            );
            assert!(
                positions.iter().any(|(page, y, x)| {
                    *page == 0 && *y >= contour_bottom && *x < contour_right
                }),
                "text should resume at the leading edge below the {float_width}x{float_height} float at {label}"
            );
        }
        assert_eq!(
            (natural[moving_word].0, natural[moving_word].1),
            (scaled[moving_word].0, scaled[moving_word].1),
            "stkr remains below these stable float contours"
        );
    }

    let preformatted = FloatEpubVariant::with_preformatted_paragraph(&words.join(" "));
    let preformatted_100 = positions(
        &preformatted.0,
        WordSpacePercent {
            scaling: 100,
            minimum: 75,
        },
        crate::TextAlignment::Start,
        930,
        None,
    );
    let preformatted_95 = positions(
        &preformatted.0,
        WordSpacePercent {
            scaling: 95,
            minimum: 75,
        },
        crate::TextAlignment::Start,
        930,
        Some("word-spacing-float-preformatted-95.png"),
    );
    assert_eq!(
        preformatted_100, preformatted_95,
        "pre-wrap spaces remain locked against percentage scaling and contour condensing"
    );
}
