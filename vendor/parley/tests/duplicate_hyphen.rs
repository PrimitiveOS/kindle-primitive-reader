use parley::{
    Affinity, Alignment, AlignmentOptions, BreakReason, Cluster, Cursor, FontContext, FontFamily,
    InlineBox, InlineBoxKind, Layout, LayoutContext, PositionedLayoutItem, Selection,
    StyleProperty, VerticalAlign, fontique::Blob,
};
use std::sync::Arc;

const TEXT: &str = "aa-bb";

fn fonts() -> FontContext {
    let mut fonts = FontContext::new();
    assert!(
        !fonts
            .collection
            .register_fonts(
                Blob::new(Arc::new(
                    include_bytes!("../../../tests/fixtures/fonts/NotoSerif-Regular.ttf").to_vec(),
                )),
                None,
            )
            .is_empty()
    );
    fonts
}

fn wrapped(duplicate: bool, width: f32, fonts: &mut FontContext) -> Layout<()> {
    wrapped_text(TEXT, duplicate.then_some(2), 3, width, fonts)
}

fn wrapped_text(
    text: &str,
    duplicate_offset: Option<usize>,
    first_break: usize,
    width: f32,
    fonts: &mut FontContext,
) -> Layout<()> {
    let mut context = LayoutContext::new();
    let mut builder = context.ranged_builder(fonts, text, 1.0, false);
    builder.push_default(StyleProperty::FontFamily(FontFamily::named("Noto Serif")));
    builder.push_default(StyleProperty::FontSize(24.0));
    let duplicate_offsets = duplicate_offset.into_iter().collect::<Vec<_>>();
    if !duplicate_offsets.is_empty() {
        builder.set_duplicate_hyphens(&duplicate_offsets);
    }
    let mut layout = builder.build(text);
    let mut breaker = layout.break_lines();
    assert!(breaker.require_first_break(first_break, BreakReason::Regular, false));
    breaker.break_remaining(width);
    layout.align(Alignment::Start, AlignmentOptions::default());
    layout
}

fn positioned_glyphs(layout: &Layout<()>, line: usize) -> Vec<(u32, f32)> {
    layout
        .get(line)
        .unwrap()
        .items()
        .flat_map(|item| {
            let PositionedLayoutItem::GlyphRun(run) = item else {
                return Vec::new();
            };
            run.positioned_glyphs()
                .map(|glyph| (glyph.id, glyph.x))
                .collect()
        })
        .collect()
}

#[test]
fn repeated_hyphen_is_drawn_without_becoming_a_source_hit_target() {
    let mut fonts = fonts();
    let layout = wrapped(true, 200.0, &mut fonts);
    let lines: Vec<_> = layout.lines().collect();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0].text_range(), 0..3);
    assert_eq!(lines[1].text_range(), 3..5);
    let duplicate = layout.get(1).unwrap().items().next().unwrap();
    let PositionedLayoutItem::GlyphRun(duplicate) = duplicate else {
        panic!("The wrapped line should begin with the repeated glyph");
    };
    assert_eq!(duplicate.run().text_range(), 0..0);
    assert_eq!(
        duplicate.run().clusters().next().unwrap().text_range(),
        0..0
    );

    let first = positioned_glyphs(&layout, 0);
    let second = positioned_glyphs(&layout, 1);
    assert_eq!(first.last().unwrap().0, second.first().unwrap().0);
    assert!(second[1].1 > second[0].1);

    let line = layout.get(1).unwrap();
    let prefix_x = line.metrics().inline_min_coord + line.metrics().offset + 0.1;
    let hit = Cluster::from_point(&layout, prefix_x, line.metrics().baseline)
        .unwrap()
        .0;
    assert_eq!(hit.text_range(), 3..4);

    let selection = Selection::new(
        Cursor::from_byte_index(&layout, 3, Affinity::Downstream),
        Cursor::from_byte_index(&layout, 5, Affinity::Upstream),
    );
    let geometry = selection.geometry(&layout);
    assert_eq!(geometry.len(), 1);
    assert!(geometry[0].0.x0 > line.metrics().offset as f64);
}

#[test]
fn repeated_hyphen_advance_participates_in_following_line_fit() {
    let mut fonts = fonts();
    let plain = wrapped(false, 200.0, &mut fonts);
    let repeated = wrapped(true, 200.0, &mut fonts);
    assert_eq!(
        plain.get(1).unwrap().text_range(),
        repeated.get(1).unwrap().text_range()
    );
    assert!(repeated.get(1).unwrap().metrics().advance > plain.get(1).unwrap().metrics().advance);
}

#[test]
fn leading_duplicate_hyphen_keeps_source_node_collision_correction_active() {
    let text = "aa-Tower";
    let mut fonts = fonts();
    let mut context = LayoutContext::new();
    let mut builder = context.ranged_builder(&mut fonts, text, 1.0, false);
    builder.push_default(StyleProperty::FontFamily(FontFamily::named("Noto Serif")));
    builder.push_default(StyleProperty::FontSize(24.0));
    builder.push_default(StyleProperty::LetterSpacing(-10.0));
    builder.set_duplicate_hyphens(&[2]);
    let mut layout = builder.build(text);
    let mut breaker = layout.break_lines();
    assert!(breaker.require_first_break(3, BreakReason::Regular, false));
    breaker.break_remaining(300.0);

    let before = {
        let second = layout.get(1).unwrap();
        let leading = second.items().next().unwrap();
        assert!(matches!(
            leading,
            PositionedLayoutItem::GlyphRun(run) if run.run().text_range().is_empty()
        ));
        second.metrics().advance
    };
    let text_nodes = [0..3, 3..4, 4..text.len()];
    assert!(layout.correct_word_boundary_collisions(
        text,
        &text_nodes,
        &[],
        true,
        |_, _, _| 0.0,
        None,
    ));
    assert!(layout.get(1).unwrap().metrics().advance > before);
}

#[test]
fn zero_size_in_flow_anchor_does_not_suppress_source_node_correction() {
    let text = "aTower";
    let mut fonts = fonts();
    let mut context = LayoutContext::new();
    let mut builder = context.ranged_builder(&mut fonts, text, 1.0, false);
    builder.push_default(StyleProperty::FontFamily(FontFamily::named("Noto Serif")));
    builder.push_default(StyleProperty::FontSize(24.0));
    builder.push_default(StyleProperty::LetterSpacing(-10.0));
    builder.push_inline_box(InlineBox {
        id: 0,
        kind: InlineBoxKind::InFlow,
        index: 1,
        width: 0.0,
        height: 0.0,
        baseline: Some(0.0),
        vertical_align: VerticalAlign::BASELINE,
    });
    let mut layout = builder.build(text);
    let mut breaker = layout.break_lines();
    breaker.break_remaining(300.0);
    let before = layout.get(0).unwrap().metrics().advance;

    assert!(layout.correct_word_boundary_collisions(
        text,
        &[0..1, 1..text.len()],
        &[],
        true,
        |_, _, _| 0.0,
        None,
    ));
    assert!(layout.get(0).unwrap().metrics().advance > before);
}

#[test]
fn synthesized_weight_uses_its_adjusted_ink_for_source_node_spacing() {
    let text = "aTower";
    let corrected_advance = |weight: f32, synthesis: f32, fonts: &mut FontContext| {
        let mut context = LayoutContext::new();
        let mut builder = context.ranged_builder(fonts, text, 1.0, false);
        builder.push_default(StyleProperty::FontFamily(FontFamily::named(
            "Noto Serif",
        )));
        builder.push_default(StyleProperty::FontSize(24.0));
        builder.push_default(StyleProperty::FontWeight(parley::FontWeight::new(weight)));
        builder.push_default(StyleProperty::LetterSpacing(-10.0));
        let mut layout = builder.build(text);
        let mut breaker = layout.break_lines();
        breaker.break_remaining(300.0);
        let text_nodes = [0..1, 1..text.len()];
        assert!(layout.correct_word_boundary_collisions(
            text,
            &text_nodes,
            &[],
            true,
            |_, requested, _| if requested != 400.0 { synthesis } else { 0.0 },
            None,
        ));
        layout.get(0).unwrap().metrics().advance
    };

    let mut fonts = fonts();
    let regular = corrected_advance(400.0, 0.0, &mut fonts);
    let synthesized_bold = corrected_advance(700.0, 3.0, &mut fonts);
    let synthesized_light = corrected_advance(300.0, -3.0, &mut fonts);
    assert!(synthesized_bold > regular);
    assert!(synthesized_light < regular);
}

#[test]
fn only_two_preformatted_words_suppress_source_node_correction() {
    let text = "aTower";
    let mut fonts = fonts();
    let mut make_layout = || {
        let mut context = LayoutContext::new();
        let mut builder = context.ranged_builder(&mut fonts, text, 1.0, false);
        builder.push_default(StyleProperty::FontFamily(FontFamily::named("Noto Serif")));
        builder.push_default(StyleProperty::FontSize(24.0));
        builder.push_default(StyleProperty::LetterSpacing(-10.0));
        let mut layout = builder.build(text);
        let mut breaker = layout.break_lines();
        breaker.break_remaining(300.0);
        layout
    };
    let nodes = [0..1, 1..text.len()];

    let mut mixed = make_layout();
    assert!(mixed.correct_word_boundary_collisions_with_preformatted(
        text,
        &nodes,
        &[],
        &[0..1],
        true,
        |_, _, _| 0.0,
        None,
    ));

    let mut both_preformatted = make_layout();
    assert!(!both_preformatted.correct_word_boundary_collisions_with_preformatted(
        text,
        &nodes,
        &[],
        &[0..text.len()],
        true,
        |_, _, _| 0.0,
        None,
    ));
}

#[test]
fn a_preformatted_boundary_glyph_does_not_hide_a_mixed_word() {
    let text = "aTower";
    let mut fonts = fonts();
    let mut context = LayoutContext::new();
    let mut builder = context.ranged_builder(&mut fonts, text, 1.0, false);
    builder.push_default(StyleProperty::FontFamily(FontFamily::named("Noto Serif")));
    builder.push_default(StyleProperty::FontSize(24.0));
    builder.push_default(StyleProperty::LetterSpacing(-10.0));
    let mut layout = builder.build(text);
    let mut breaker = layout.break_lines();
    breaker.break_remaining(300.0);
    let nodes = [0..1, 1..text.len()];

    // The left word and only the first glyph of the right word are marked
    // preformatted. CRE skips correction only when both complete words are.
    assert!(layout.correct_word_boundary_collisions_with_preformatted(
        text,
        &nodes,
        &[],
        &[0..2],
        true,
        |_, _, _| 0.0,
        None,
    ));
}

#[test]
fn an_overflowing_first_source_atom_cannot_leave_a_hyphen_only_line() {
    let mut fonts = fonts();
    let layout = wrapped(true, 1.0, &mut fonts);
    assert_eq!(layout.len(), 2);
    assert_eq!(layout.get(0).unwrap().text_range(), 0..3);
    assert_eq!(layout.get(1).unwrap().text_range(), 3..5);
}

#[test]
fn a_leading_duplicate_does_not_create_a_break_before_its_first_source_atom() {
    let mut fonts = fonts();
    let layout = wrapped_text("aa- bb", Some(2), 3, 1.0, &mut fonts);
    let lines: Vec<_> = layout.lines().collect();
    assert_eq!(lines[0].text_range(), 0..3);
    assert!(lines[1..].iter().all(|line| !line.text_range().is_empty()));
}

#[test]
fn locked_run_in_separator_is_not_a_justification_opportunity() {
    let text = "aa bb";
    let mut fonts = fonts();
    let advance = |locked: &[std::ops::Range<usize>], fonts: &mut FontContext| {
        let mut context = LayoutContext::new();
        let mut builder = context.ranged_builder(fonts, text, 1.0, false);
        builder.push_default(StyleProperty::FontFamily(FontFamily::named("Noto Serif")));
        builder.push_default(StyleProperty::FontSize(24.0));
        let mut layout = builder.build(text);
        layout.set_cluster_justification_disabled_ranges(text, locked);
        layout.break_lines().break_remaining(200.0);
        layout.align(
            Alignment::Justify,
            AlignmentOptions {
                last_line_alignment: Some(Alignment::Justify),
                ..AlignmentOptions::default()
            },
        );
        layout.get(0).unwrap().metrics().advance
    };

    let ordinary = advance(&[], &mut fonts);
    let run_in_locked = advance(&[2..3], &mut fonts);
    assert!(ordinary > run_in_locked);
}
