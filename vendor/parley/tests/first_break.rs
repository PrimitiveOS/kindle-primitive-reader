use super::{font, glyphs};
use parley::{
    Alignment, AlignmentOptions, BaseDirection, BreakReason, FontContext, FontFamily, Layout,
    LayoutContext, OverflowWrap, PositionedLayoutItem, SoftHyphenAction, StyleProperty, YieldData,
};

fn shape(
    text: &str,
    fonts: &mut FontContext,
    family: &str,
    direction: BaseDirection,
    styled_end: usize,
    automatic: &[usize],
) -> Layout<()> {
    let mut context = LayoutContext::new();
    let mut builder = context.ranged_builder(fonts, text, 1.0, false);
    builder.push_default(StyleProperty::FontFamily(FontFamily::named(family)));
    builder.push_default(StyleProperty::FontSize(24.0));
    builder.push_default(StyleProperty::OverflowWrap(OverflowWrap::Anywhere));
    builder.push(StyleProperty::FontSize(18.0), 0..styled_end);
    builder.set_base_direction(direction);
    builder.set_automatic_hyphens(automatic);
    builder.set_soft_hyphen_policy(Some(&|_| SoftHyphenAction::Draw));
    builder.build(text)
}

fn shape_with_word_spacing(
    text: &str,
    fonts: &mut FontContext,
    word_spacing_range: std::ops::Range<usize>,
    word_spacing: f32,
) -> Layout<()> {
    let mut context = LayoutContext::new();
    let mut builder = context.ranged_builder(fonts, text, 1.0, false);
    builder.push_default(StyleProperty::FontFamily(FontFamily::named("Silkscreen")));
    builder.push_default(StyleProperty::FontSize(24.0));
    builder.push(StyleProperty::WordSpacing(word_spacing), word_spacing_range);
    builder.set_base_direction(BaseDirection::Ltr);
    builder.build(text)
}

fn capped(layout: &mut Layout<()>, width: f32, request: (usize, BreakReason, bool)) {
    let mut breaker = layout.break_lines();
    assert!(breaker.require_first_break(request.0, request.1, request.2));
    breaker.state_mut().set_layout_max_advance(width);
    breaker.state_mut().set_line_max_advance(width);
    while breaker.break_next().is_some() {}
    breaker.finish();
}

fn silkscreen() -> (FontContext, u32) {
    font(include_bytes!("../../../tests/fixtures/fonts/Silkscreen-Regular.ttf").to_vec())
}

fn noto_sans() -> (FontContext, u32) {
    font(include_bytes!("../../../tests/fixtures/fonts/NotoSans-Regular.ttf").to_vec())
}

fn check_text(layout: &Layout<()>, text: &str) {
    assert_eq!(
        layout
            .lines()
            .map(|line| &text[line.text_range()])
            .collect::<String>(),
        text,
    );
}

#[test]
fn fixed_length_tab_stops_accept_unicode_ltr_paragraphs() {
    let (mut fonts, _) = noto_sans();
    let text = "café\tfin";
    let mut layout = shape(text, &mut fonts, "Noto Sans", BaseDirection::Ltr, 0, &[]);
    assert!(layout.set_tab_stops_with_step(text, 500.0, 48.0));
    layout.break_all_lines(Some(500.0));
    check_text(&layout, text);
}

#[test]
fn first_break_crosses_runs_without_replacing_contour_or_alignment() {
    let (mut fonts, _) = silkscreen();
    let text = "OMEGA ALPHA GOES ON";
    let end = "OMEGA ".len();
    let mut layout = shape(text, &mut fonts, "Silkscreen", BaseDirection::Ltr, end, &[]);
    layout.break_all_lines(Some(410.0));
    assert_eq!(layout.get(0).unwrap().text_range(), 0..text.len());
    let mut breaker = layout.break_lines();
    assert!(breaker.require_first_break(end, BreakReason::Regular, false));
    breaker.state_mut().set_layout_max_advance(500.0);
    breaker.state_mut().set_line_max_advance(410.0);
    breaker.state_mut().set_line_x(22.0);
    breaker.state_mut().set_line_y(11.0);
    let first = |breaker: &mut parley::BreakLines<'_, ()>| {
        let YieldData::LineBreak(line) = breaker.break_next().unwrap() else {
            panic!("Expected a regular line");
        };
        assert_eq!(line.reason, BreakReason::Regular);
        assert_eq!(line.line_y_start, 11.0);
        assert_eq!(line.metrics.inline_min_coord, 22.0);
        assert_eq!(line.metrics.inline_max_coord, 432.0);
    };
    first(&mut breaker);
    assert!(breaker.revert());
    first(&mut breaker);
    breaker.state_mut().set_line_x(0.0);
    breaker.state_mut().set_line_max_advance(500.0);
    while breaker.break_next().is_some() {}
    breaker.finish();
    layout.align(Alignment::Center, AlignmentOptions::default());
    let first = layout.get(0).unwrap();
    assert_eq!(first.text_range(), 0..end);
    assert_eq!(first.break_reason(), BreakReason::Regular);
    assert!(!first.has_discretionary_hyphen());
    assert!(first.metrics().offset > 0.0);
    assert!(first.metrics().hanging_advance > 0.0);
    assert_eq!(layout.get(1).unwrap().text_range(), end..text.len());
    assert_eq!(layout.get(1).unwrap().break_reason(), BreakReason::None);
    check_text(&layout, text);
}

#[test]
fn first_break_rejects_partial_atoms_and_retains_necessary_earlier_breaks() {
    let (mut fonts, _) = silkscreen();
    let text = "ÉÉABCDEF";
    let end = "ÉÉ".len();
    let mut make = || shape(text, &mut fonts, "Silkscreen", BaseDirection::Ltr, 0, &[]);
    let mut layout = make();
    capped(&mut layout, 500.0, (end, BreakReason::Emergency, false));
    assert_eq!(layout.get(0).unwrap().text_range(), 0..end);
    assert_eq!(
        layout.get(0).unwrap().break_reason(),
        BreakReason::Emergency
    );
    check_text(&layout, text);

    let mut layout = make();
    capped(&mut layout, 12.0, (end, BreakReason::Emergency, false));
    assert!(layout.get(0).unwrap().text_range().end < end);
    check_text(&layout, text);

    let mut layout = make();
    capped(&mut layout, 500.0, (1, BreakReason::Emergency, false));
    assert_eq!(layout.get(0).unwrap().text_range(), 0..text.len());
    assert_eq!(layout.get(0).unwrap().break_reason(), BreakReason::None);

    let text = "E\u{301}GARDEN";
    let mut layout = shape(text, &mut fonts, "Silkscreen", BaseDirection::Ltr, 0, &[]);
    capped(&mut layout, 500.0, (1, BreakReason::Emergency, false));
    assert_eq!(layout.get(0).unwrap().text_range(), 0..text.len());
}

#[test]
fn first_break_uses_finite_width_word_space_shrinking() {
    let (mut fonts, _) = silkscreen();
    let prefix = "AB CD";
    let text = "AB CD EF";
    let end = prefix.len() + 1;
    let mut measured = shape(prefix, &mut fonts, "Silkscreen", BaseDirection::Ltr, 0, &[]);
    measured.set_word_spacing_percent(prefix, 200, 100, &[]);
    measured.break_all_lines(Some(500.0));
    let width = measured.get(0).unwrap().metrics().advance - 2.0;

    let mut control = shape(text, &mut fonts, "Silkscreen", BaseDirection::Ltr, 0, &[]);
    control.set_word_spacing_percent(text, 200, 100, &[]);
    capped(&mut control, width, (end, BreakReason::Regular, false));
    assert!(control.get(0).unwrap().text_range().end < end);

    let mut layout = shape(text, &mut fonts, "Silkscreen", BaseDirection::Ltr, 0, &[]);
    layout.set_word_spacing_percent(text, 200, 25, &[]);
    capped(&mut layout, width, (end, BreakReason::Regular, false));
    let line = layout.get(0).unwrap();
    assert_eq!(line.text_range(), 0..end);
    assert_eq!(line.break_reason(), BreakReason::Regular);
    assert!((line.metrics().advance - line.metrics().hanging_advance - width).abs() < 0.001);
    check_text(&layout, text);
}

#[test]
fn cluster_shrink_budget_can_fit_a_line_without_changing_source_text() {
    let (mut fonts, _) = silkscreen();
    let text = "AB";
    let mut natural = shape(text, &mut fonts, "Silkscreen", BaseDirection::Ltr, 0, &[]);
    natural.break_all_lines(Some(500.0));
    let natural_width = natural.get(0).unwrap().metrics().advance;
    let width = natural_width - 1.0;

    let mut layout = shape(text, &mut fonts, "Silkscreen", BaseDirection::Ltr, 0, &[]);
    assert!(layout.set_cluster_shrink_percent(text, &[0..1], &[], 50));
    layout.break_all_lines(Some(width));

    let line = layout.get(0).unwrap();
    assert_eq!(line.text_range(), 0..text.len());
    assert!(line.metrics().advance < natural_width);
    check_text(&layout, text);
}

#[test]
fn shaped_atom_minimum_em_filter_uses_selected_font_advance() {
    let (mut fonts, _) = noto_sans();
    let text = "A";
    let layout = shape(text, &mut fonts, "Noto Sans", BaseDirection::Ltr, 0, &[]);
    assert_eq!(
        layout.filter_shaped_atom_ranges_by_minimum_em_advance(text, &[0..1], 50),
        [0..1]
    );
    assert!(
        layout
            .filter_shaped_atom_ranges_by_minimum_em_advance(text, &[0..1], 90)
            .is_empty()
    );
}

#[test]
fn cluster_justification_ranges_match_complete_shaped_atoms() {
    let (mut fonts, _) = noto_sans();
    let text = "AB";
    let mut layout = shape(text, &mut fonts, "Noto Sans", BaseDirection::Ltr, 0, &[]);
    assert!(layout.set_cluster_justification_ranges(text, &[0..1]));
    assert!(!layout.set_cluster_justification_ranges(text, &[3..4]));
}

#[test]
fn cluster_shrink_limits_allow_different_width_floors_per_source_range() {
    let (mut fonts, _) = silkscreen();
    let text = "AB";
    let mut natural = shape(text, &mut fonts, "Silkscreen", BaseDirection::Ltr, 0, &[]);
    natural.break_all_lines(Some(500.0));
    let natural_width = natural.get(0).unwrap().metrics().advance;
    let first = parley::Cluster::from_byte_index(&natural, 0)
        .unwrap()
        .advance()
        .round();
    let second = parley::Cluster::from_byte_index(&natural, 1)
        .unwrap()
        .advance()
        .round();
    let capacity = (first * 25.0 / 100.0).floor() + (second * 50.0 / 100.0).floor();

    let mut layout = shape(text, &mut fonts, "Silkscreen", BaseDirection::Ltr, 0, &[]);
    assert!(layout.set_cluster_shrink_percent_with_limits(
        text,
        &[(0..1, 75, 0), (1..2, 50, 0)],
        &[],
    ));
    layout.break_all_lines(Some(natural_width - capacity));

    assert_eq!(layout.get(0).unwrap().text_range(), 0..text.len());
    assert!(layout.get(0).unwrap().metrics().advance <= natural_width - capacity);
    check_text(&layout, text);
}

#[test]
fn immediate_cjk_width_adjustment_always_narrows_the_advance_and_glyph() {
    let (mut fonts, _) = silkscreen();
    let text = "AB";
    let mut natural = shape(text, &mut fonts, "Silkscreen", BaseDirection::Ltr, 0, &[]);
    natural.break_all_lines(Some(500.0));
    let natural_width = natural.get(0).unwrap().metrics().advance;

    let mut layout = shape(text, &mut fonts, "Silkscreen", BaseDirection::Ltr, 0, &[]);
    assert!(layout.set_cluster_shrink_percent_with_adjustment_modes(
        text,
        &[(0..1, 50, 0, true, None, None)],
        &[],
    ));
    layout.break_all_lines(Some(500.0));

    let line = layout.get(0).unwrap();
    assert!(line.metrics().advance < natural_width);
    let scales = line
        .items()
        .filter_map(|item| match item {
            PositionedLayoutItem::GlyphRun(run) => Some(
                run.positioned_glyphs_with_x_scale()
                    .map(|(_, scale)| scale)
                    .collect::<Vec<_>>(),
            ),
            _ => None,
        })
        .flatten()
        .collect::<Vec<_>>();
    assert!(scales.iter().any(|scale| *scale < 1.0));
    assert!(scales.iter().any(|scale| *scale == 1.0));
    check_text(&layout, text);
}

#[test]
fn terminal_cjk_width_adjustment_can_admit_the_last_glyph() {
    let (mut fonts, _) = silkscreen();
    for (text, cjk_range, terminal_prefix) in
        [("AB", 1..2, "AB"), ("ABC", 1..2, "AB"), ("B", 0..1, "B")]
    {
        let mut natural = shape(
            terminal_prefix,
            &mut fonts,
            "Silkscreen",
            BaseDirection::Ltr,
            0,
            &[],
        );
        natural.break_all_lines(Some(500.0));
        let width = natural.get(0).unwrap().metrics().advance - 1.0;

        let mut layout = shape(text, &mut fonts, "Silkscreen", BaseDirection::Ltr, 0, &[]);
        assert!(layout.set_cluster_cjk_characters(text, &[cjk_range.clone()]));
        assert!(layout.set_cluster_shrink_percent_with_adjustment_modes(
            text,
            &[(cjk_range, 100, 0, false, None, Some((50, 0, true)))],
            &[],
        ));
        layout.break_all_lines(Some(width));

        let line = layout.get(0).unwrap();
        assert_eq!(line.text_range(), 0..terminal_prefix.len());
        assert!(line.metrics().advance <= width);
        let scales = line
            .items()
            .filter_map(|item| match item {
                PositionedLayoutItem::GlyphRun(run) => Some(
                    run.positioned_glyphs_with_x_scale()
                        .map(|(_, scale)| scale)
                        .collect::<Vec<_>>(),
                ),
                _ => None,
            })
            .flatten()
            .collect::<Vec<_>>();
        assert!(scales.iter().any(|scale| *scale < 1.0));
        if text.len() > terminal_prefix.len() {
            assert_eq!(
                layout.get(1).unwrap().text_range(),
                terminal_prefix.len()..text.len()
            );
        }
        check_text(&layout, text);
    }
}

#[test]
fn terminal_punctuation_cannot_use_its_own_trailing_gap_to_fit() {
    let (mut fonts, _) = silkscreen();
    let text = "A!";
    let mut natural = shape(text, &mut fonts, "Silkscreen", BaseDirection::Ltr, 0, &[]);
    natural.break_all_lines(Some(500.0));
    let width = natural.get(0).unwrap().metrics().advance - 1.0;

    let mut layout = shape(text, &mut fonts, "Silkscreen", BaseDirection::Ltr, 0, &[]);
    assert!(layout.set_cluster_shrink_percent_with_priorities(
        text,
        &[1..2],
        &[],
        50,
        &[(1..2, 2)],
    ));
    layout.break_all_lines(Some(width));
    assert_eq!(layout.get(0).unwrap().text_range(), 0..1);
    assert_eq!(layout.get(1).unwrap().text_range(), 1..2);
    check_text(&layout, text);
}

#[test]
fn deferred_punctuation_capacity_is_not_spent_on_latin_text() {
    let (mut fonts, _) = silkscreen();
    let text = "A!B";
    let mut natural = shape(text, &mut fonts, "Silkscreen", BaseDirection::Ltr, 0, &[]);
    natural.break_all_lines(Some(500.0));
    let width = natural.get(0).unwrap().metrics().advance - 1.0;

    let mut layout = shape(text, &mut fonts, "Silkscreen", BaseDirection::Ltr, 0, &[]);
    assert!(layout.set_cluster_shrink_percent_with_priorities(
        text,
        &[1..2],
        &[],
        50,
        &[(1..2, 2)],
    ));
    layout.break_all_lines(Some(width));
    assert_eq!(layout.lines().count(), 2);
    check_text(&layout, text);
}

#[test]
fn deferred_punctuation_capacity_is_spent_when_cjk_needs_width() {
    let (mut fonts, _) = silkscreen();
    let text = "A!!!!!!!!xB";
    let punctuation: Vec<_> = (1..9).map(|index| index..index + 1).collect();
    let priorities: Vec<_> = punctuation
        .iter()
        .map(|range| (range.clone(), 2))
        .collect();
    let cjk_start = text.len() - 1;
    let mut natural = shape(text, &mut fonts, "Silkscreen", BaseDirection::Ltr, 0, &[]);
    natural.break_all_lines(Some(500.0));
    let width = natural.get(0).unwrap().metrics().advance - 1.0;
    let deferred_capacity: f32 = punctuation
        .iter()
        .map(|range| {
            let advance = parley::Cluster::from_byte_index(&natural, range.start)
                .unwrap()
                .advance()
                .round();
            (advance * 0.5).floor()
        })
        .sum();
    let candidate_width = parley::Cluster::from_byte_index(&natural, cjk_start)
        .unwrap()
        .advance();
    assert!(deferred_capacity >= candidate_width);

    let mut layout = shape(text, &mut fonts, "Silkscreen", BaseDirection::Ltr, 0, &[]);
    assert!(layout.set_cluster_shrink_percent_with_priorities(
        text,
        &punctuation,
        &[],
        50,
        &priorities,
    ));
    assert!(layout.set_cluster_cjk_characters(text, &[cjk_start..text.len()]));
    layout.break_all_lines(Some(width));
    assert_eq!(layout.lines().count(), 1);
    assert!(layout.get(0).unwrap().metrics().advance <= width);
    check_text(&layout, text);
}

#[test]
fn deferred_punctuation_capacity_does_not_override_a_saved_space_wrap() {
    let (mut fonts, _) = silkscreen();
    let text = "A! B";
    let mut natural = shape(text, &mut fonts, "Silkscreen", BaseDirection::Ltr, 0, &[]);
    natural.break_all_lines(Some(500.0));
    let width = natural.get(0).unwrap().metrics().advance - 1.0;

    let mut layout = shape(text, &mut fonts, "Silkscreen", BaseDirection::Ltr, 0, &[]);
    assert!(layout.set_cluster_shrink_percent_with_priorities(
        text,
        &[1..2],
        &[],
        50,
        &[(1..2, 2)],
    ));
    assert!(layout.set_cluster_cjk_characters(text, &[3..4]));
    layout.break_all_lines(Some(width));

    assert_eq!(layout.lines().count(), 2);
    assert_eq!(layout.get(1).unwrap().text_range().start, 3);
    check_text(&layout, text);
}

#[test]
fn line_end_cjk_width_does_not_override_a_saved_space_wrap() {
    let (mut fonts, _) = silkscreen();
    let text = "A B";
    let mut natural = shape(text, &mut fonts, "Silkscreen", BaseDirection::Ltr, 0, &[]);
    natural.break_all_lines(Some(500.0));
    let width = natural.get(0).unwrap().metrics().advance - 1.0;

    let mut layout = shape(text, &mut fonts, "Silkscreen", BaseDirection::Ltr, 0, &[]);
    assert!(layout.set_cluster_cjk_characters(text, &[2..3]));
    assert!(layout.set_cluster_shrink_percent_with_edge_limits(
        text,
        &[(2..3, 100, 2, None, Some((50, 2)))],
        &[],
    ));
    layout.break_all_lines(Some(width));

    assert_eq!(layout.lines().count(), 2);
    assert_eq!(layout.get(1).unwrap().text_range().start, 2);
    check_text(&layout, text);
}

#[test]
fn overflowing_separator_cannot_spend_its_own_shrink_capacity_on_the_next_word() {
    let (mut fonts, _) = silkscreen();
    let mut prefix = shape_with_word_spacing("A ", &mut fonts, 1..2, 200.0);
    prefix.set_word_spacing_percent("A ", 100, 100, &[]);
    prefix.break_all_lines(Some(1000.0));
    let prefix_width = prefix.get(0).unwrap().metrics().advance;

    let mut letter = shape("A", &mut fonts, "Silkscreen", BaseDirection::Ltr, 0, &[]);
    letter.break_all_lines(Some(1000.0));
    let letter_width = letter.get(0).unwrap().metrics().advance;
    let space_width = prefix_width - letter_width;
    let shrink_capacity = (space_width.round() * 75.0 / 100.0).floor();
    let width = prefix_width - 0.5;
    let text = "A B";

    let mut natural = shape_with_word_spacing(text, &mut fonts, 1..2, 200.0);
    natural.set_word_spacing_percent(text, 100, 100, &[]);
    natural.break_all_lines(Some(1000.0));
    let full_width = natural.get(0).unwrap().metrics().advance;
    assert!(full_width - shrink_capacity <= width);

    let mut layout = shape_with_word_spacing(text, &mut fonts, 1..2, 200.0);
    layout.set_word_spacing_percent(text, 100, 25, &[]);
    let mut breaker = layout.break_lines();
    breaker.state_mut().set_fit_tolerance(1.25);
    breaker.break_remaining(width);
    let first = layout.get(0).unwrap();
    assert_eq!(first.text_range(), 0..2);
    assert_eq!(first.break_reason(), BreakReason::Regular);
    assert!(first.metrics().hanging_advance > 0.0);
    assert!(layout.get(1).is_some());
    assert_eq!(layout.get(1).unwrap().text_range().start, 2);
    check_text(&layout, text);
}

#[test]
fn first_break_retains_authored_and_automatic_discretionary_hyphens() {
    let (mut fonts, id) = silkscreen();
    let automatic_end = "LEAD AB".len();
    for (text, end, automatic) in [
        ("LEAD AB\u{ad}CDEFGH", "LEAD AB\u{ad}".len(), [].as_slice()),
        ("LEAD ABCDEFGH", automatic_end, [automatic_end].as_slice()),
    ] {
        let mut make = || {
            shape(
                text,
                &mut fonts,
                "Silkscreen",
                BaseDirection::Ltr,
                0,
                automatic,
            )
        };
        let mut layout = make();
        capped(&mut layout, 500.0, (end, BreakReason::Regular, true));
        let line = layout.get(0).unwrap();
        assert_eq!(line.text_range(), 0..end);
        assert_eq!(line.break_reason(), BreakReason::Regular);
        assert!(line.has_discretionary_hyphen());
        assert_eq!(glyphs(&layout, 0).last().unwrap().0, id);
        check_text(&layout, text);

        let mut layout = make();
        capped(&mut layout, 500.0, (end, BreakReason::Regular, false));
        assert_eq!(layout.get(0).unwrap().text_range(), 0..text.len());
        assert!(!layout.get(0).unwrap().has_discretionary_hyphen());
    }
}

#[cfg(target_os = "macos")]
#[test]
fn first_break_retains_rtl_hyphen_and_logical_utf8_end() {
    let font_file = "/System/Library/Fonts/Supplemental/Arial Unicode.ttf";
    let (mut fonts, id) = font(std::fs::read(font_file).unwrap());
    let text = "אב גד\u{ad}הוזחטיכל מנ";
    let end = "אב גד\u{ad}".len();
    let mut layout = shape(
        text,
        &mut fonts,
        "Arial Unicode MS",
        BaseDirection::Rtl,
        0,
        &[],
    );
    capped(&mut layout, 500.0, (end, BreakReason::Regular, true));
    layout.align(Alignment::Start, AlignmentOptions::default());
    let line = layout.get(0).unwrap();
    assert_eq!(line.text_range(), 0..end);
    assert!(line.has_discretionary_hyphen());
    let placed = glyphs(&layout, 0);
    assert_eq!(placed.first().unwrap().0, id);
    assert!(placed.first().unwrap().3);
    check_text(&layout, text);
}

#[test]
fn first_break_leaves_mandatory_and_end_breaks_to_normal_layout() {
    let (mut fonts, _) = silkscreen();
    let text = "LOOK\nPAST HERE";
    let mut layout = shape(text, &mut fonts, "Silkscreen", BaseDirection::Ltr, 0, &[]);
    let mut breaker = layout.break_lines();
    assert!(!breaker.require_first_break("LOOK\n".len(), BreakReason::Explicit, false));
    assert!(!breaker.require_first_break(text.len(), BreakReason::Regular, false));
    assert!(!breaker.require_first_break(1, BreakReason::None, false));
    assert!(!breaker.require_first_break(1, BreakReason::Emergency, true));
    assert!(breaker.require_first_break("LOOK\nPAST ".len(), BreakReason::Regular, false));
    breaker.state_mut().set_layout_max_advance(500.0);
    breaker.state_mut().set_line_max_advance(500.0);
    while breaker.break_next().is_some() {}
    breaker.finish();
    assert_eq!(layout.get(0).unwrap().break_reason(), BreakReason::Explicit);
    assert_eq!(layout.get(0).unwrap().text_range(), 0.."LOOK\n".len());
    assert_eq!(layout.get(1).unwrap().break_reason(), BreakReason::None);
    check_text(&layout, text);
}
