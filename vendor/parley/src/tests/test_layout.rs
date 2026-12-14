// Copyright 2026 the Parley Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

use super::utils::{
    ColorBrush,
    fonts::{FONT_FAMILY_LIST, create_font_context},
};
use crate::{
    Alignment, AlignmentOptions, FontFamily, IndentOptions, IndentRange, Layout, LayoutContext,
};

fn content_width_layout(
    text: &str,
    fonts: &mut crate::FontContext,
    context: &mut LayoutContext<ColorBrush>,
) -> Layout<ColorBrush> {
    let mut builder = context.ranged_builder(fonts, text, 1.0, false);
    builder.push_default(FontFamily::from(FONT_FAMILY_LIST));
    builder.build(text)
}

#[test]
fn clear_resets_to_new() {
    let mut fcx = create_font_context();
    let mut lcx: LayoutContext<ColorBrush> = LayoutContext::new();

    static TEXT: &str = "Some text that will wrap across several lines.";

    let mut builder = lcx.ranged_builder(&mut fcx, TEXT, 1., false);
    builder.push_default(FontFamily::from(FONT_FAMILY_LIST));
    let mut layout = builder.build(TEXT);
    layout.set_text_indent(10., IndentOptions::default());
    layout.break_all_lines(Some(50.));
    layout.align(Alignment::Center, AlignmentOptions::default());
    assert!(layout.lines().len() > 1);
    assert!(layout.width() > 0.);
    assert!(layout.height() > 0.);

    layout.clear();

    assert_eq!(layout.data, Layout::new().data);
}

#[test]
fn content_widths_resolve_source_mapped_indents_at_each_fragment_start() {
    let mut fonts = create_font_context();
    let mut context: LayoutContext<ColorBrush> = LayoutContext::new();
    let text = "alpha beta";
    let base = content_width_layout(text, &mut fonts, &mut context).calculate_content_widths();

    let mut first = content_width_layout(text, &mut fonts, &mut context);
    first.set_text_indent_ranges(&[IndentRange {
        range: 0..5,
        amount: 20.0,
        left_inset: 0.0,
        right_inset: 0.0,
        options: IndentOptions::default(),
    }]);
    let first = first.calculate_content_widths();

    let mut second = content_width_layout(text, &mut fonts, &mut context);
    second.set_text_indent_ranges(&[IndentRange {
        range: 6..10,
        amount: 40.0,
        left_inset: 0.0,
        right_inset: 0.0,
        options: IndentOptions {
            hanging: true,
            ..IndentOptions::default()
        },
    }]);
    let second = second.calculate_content_widths();

    let mut both = content_width_layout(text, &mut fonts, &mut context);
    both.set_text_indent_ranges(&[
        IndentRange {
            range: 0..5,
            amount: 20.0,
            left_inset: 0.0,
            right_inset: 0.0,
            options: IndentOptions::default(),
        },
        IndentRange {
            range: 6..10,
            amount: 40.0,
            left_inset: 0.0,
            right_inset: 0.0,
            options: IndentOptions {
                hanging: true,
                ..IndentOptions::default()
            },
        },
    ]);
    let both = both.calculate_content_widths();

    assert!((first.max - (base.max + 20.0)).abs() < 0.01);
    assert!((both.max - first.max).abs() < 0.01);
    assert!((both.min - first.min.max(second.min)).abs() < 0.01);
}

#[test]
fn content_widths_apply_each_line_indent_after_forced_breaks() {
    let mut fonts = create_font_context();
    let mut context: LayoutContext<ColorBrush> = LayoutContext::new();
    let text = "alpha\nbeta";
    let base = content_width_layout(text, &mut fonts, &mut context).calculate_content_widths();
    let mut layout = content_width_layout(text, &mut fonts, &mut context);
    layout.set_text_indent_ranges(&[IndentRange {
        range: 0..text.len(),
        amount: 20.0,
        left_inset: 0.0,
        right_inset: 0.0,
        options: IndentOptions {
            each_line: true,
            ..IndentOptions::default()
        },
    }]);
    let indented = layout.calculate_content_widths();

    assert!((indented.max - (base.max + 20.0)).abs() < 0.01);
}
