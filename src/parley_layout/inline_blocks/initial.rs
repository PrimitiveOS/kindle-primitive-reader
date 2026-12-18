//! A displaced initial keeps a real text range, just like a styled inline box.
use super::{InlineText, Segment, TextBox, intersection, slice_runs};
use crate::{
    Settings,
    book_style::{
        Style,
        pseudo::{Placement, Run},
    },
    float_layout::{Contour, Side},
    flow_view::LayoutBlock,
    parley_layout::{LineIndent, PaintBrush, make_paragraph},
    source::StyledText,
};
use parley::{FontContext, Layout, LayoutContext, PositionedLayoutItem};
use skrifa::{
    FontRef, GlyphId, MetadataProvider,
    instance::{LocationRef, Size},
};

pub(crate) struct Plan {
    pub(crate) text: InlineText,
    pub(crate) runs: Vec<StyledText>,
    pub(crate) contour: Contour,
}

impl Plan {
    pub(crate) fn new(
        context: &mut LayoutContext<PaintBrush>,
        fonts: &mut FontContext,
        block: &LayoutBlock<'_>,
        styles: &[Style],
        settings: Settings,
        width: u32,
    ) -> Option<Self> {
        let letter = block.first_letter.as_ref()?;
        let placement = letter.rule.placement?;
        if settings.float_mode == crate::FloatMode::Ignore
            || letter.bytes.start != 0
            || letter.bytes.len() > 64
            || letter.bytes.end >= block.text.len()
            || block
                .images
                .iter()
                .any(|image| image.offset < letter.bytes.end)
            || block
                .ruby
                .iter()
                .any(|ruby| intersection(&ruby.bytes, &letter.bytes).is_some())
            || styles[block.element].preformatted_spaces
        {
            return None;
        }
        let rtl =
            crate::publisher_padding::paragraph_is_rtl(styles[block.element].direction, block.text);
        let text = block.text.get(letter.bytes.clone())?;
        let shape =
            |context: &mut LayoutContext<PaintBrush>, fonts: &mut FontContext, style: &Style| {
                let mut fragment = block.text_fragment(block.element, text, Vec::new());
                let typography = [Run {
                    bytes: 0..text.len(),
                    style,
                    host: None,
                }];
                fragment.generated = &typography;
                let mut shape_at = |line_width: u32| {
                    make_paragraph(
                        context,
                        fonts,
                        &fragment,
                        Some(line_width),
                        settings,
                        styles,
                        &[],
                        &[],
                        false,
                        LineIndent::default(),
                        &Default::default(),
                        None,
                    )
                };
                let layout = shape_at(width);
                // A right-to-left cap line aligns to the end of the column;
                // the box itself is placed by `cap_x`, so shape it again at
                // its own width to keep the glyph at the box's left edge.
                let own = layout.width().ceil() as u32;
                if rtl && own > 0 && own < width {
                    shape_at(own)
                } else {
                    layout
                }
            };
        let mut style = letter.rule.apply(&styles[letter.owner]);
        let [margin_left, margin_right] = letter.rule.margins(width, &style, &settings);
        // Signed margins are part of the drop cap's margin box. Negative
        // values may intentionally let the cap overhang the paragraph edge or
        // share its advance with following text, so use the same signed
        // geometry for placement and the wrapping contour. Keep extreme values
        // on the ordinary text path; they can move the cap entirely off-page
        // or leave no safe text column.
        if !margin_left.is_finite()
            || !margin_right.is_finite()
            || margin_left.abs() > width as f32
            || margin_right.abs() > width as f32
        {
            return None;
        }
        let side = match placement {
            Placement::Float(side) => side.resolve(if rtl {
                parley::BaseDirection::Rtl
            } else {
                parley::BaseDirection::Ltr
            }),
            Placement::Numeric(_, Some(side)) => side.resolve(if rtl {
                parley::BaseDirection::Rtl
            } else {
                parley::BaseDirection::Ltr
            }),
            Placement::Numeric(_, None) if rtl => Side::Right,
            Placement::Numeric(_, None) => Side::Left,
        };
        let right_side_initial = side == Side::Right;
        let (layout, y, height, cutoff) = match placement {
            Placement::Float(_) => {
                let layout = shape(context, fonts, &style);
                let natural = layout.height();
                // CREngine sizes a floated initial by its declared line
                // height (`line-height: 0.85` on a 3.2em letter wraps three
                // lines, not four). Reader's floor against tight publisher
                // line heights protects running text, not this box; the box
                // still covers the letter's ink so no line runs into it.
                let declared = if style.line_height_minimum.is_some() {
                    None
                } else if let Some(relative) = style.line_height_relative {
                    relative.pixels(settings)
                } else {
                    style
                        .line_height
                        .map(|factor| factor * style.font_pixels(settings))
                };
                let height = match declared {
                    Some(declared) if declared.is_finite() && declared < natural => declared,
                    _ => natural,
                }
                .max(ink_bottom(&layout).unwrap_or(0.0));
                (layout, 0., height, height)
            }
            Placement::Numeric(initial, _) => {
                let body = shape(context, fonts, &styles[block.element]);
                let current = shape(context, fonts, &style);
                let strut = body.height();
                let target = cap_height(&body)? + (initial.size - 1.) * strut;
                style.size_scale *= target / cap_height(&current)?;
                if !style.size_scale.is_finite() || style.size_scale > 8. {
                    return None;
                }
                let layout = shape(context, fonts, &style);
                let y = body.first_baseline()? + (f32::from(initial.sink) - 1.) * strut
                    - layout.first_baseline()?;
                let ink = ink_bottom(&layout).unwrap_or_else(|| layout.height());
                // The selected font's empty descent and line spacing do not
                // keep text away after the last requested line. Real ink does.
                let cutoff = (f32::from(initial.sink) * strut).max(y + ink);
                (layout, y, ink, cutoff)
            }
        };
        let size = [layout.width(), height];
        let occupied = size[0] + margin_left + margin_right;
        if !occupied.is_finite() || occupied <= 0.0 || occupied > width as f32 {
            return None;
        }
        let cap_x = if right_side_initial {
            width as f32 - size[0] - margin_right
        } else {
            margin_left
        };
        if !cap_x.is_finite() || cap_x + size[0] <= 0.0 || cap_x >= width as f32 {
            return None;
        }
        let inset = occupied.ceil() as u32;
        let extent = cutoff - y.min(0.);
        if layout.len() != 1
            || inset == 0
            || width.saturating_sub(inset) < settings.font_size.ceil() as u32 * 3
            || extent > settings.text_height() as f32
        {
            return None;
        }
        let cap = TextBox {
            source: letter.bytes.clone(),
            layout,
            x: cap_x,
            y,
            size,
            padding: [0.; 4],
            outer_hit_expansion: [0.; 4],
            border: [crate::table_borders::Stroke::default(); 4],
            margin: [0.; 4],
            gray: None,
            ruby: Vec::new(),
            floating: false,
            inline_images: Vec::new(),
            nested_raster_floats: Vec::new(),
            cell_decorations: Vec::new(),
            inner_inline_text: None,
        };
        let remaining = letter.bytes.end..block.text.len();
        let contour = if right_side_initial {
            Contour::right_initial(width, inset, cutoff)
        } else {
            Contour::left_initial(width, inset, cutoff)
        };
        Some(Self {
            text: InlineText {
                text: block.text[remaining.clone()].to_owned(),
                segments: vec![Segment {
                    source: remaining.clone(),
                    offset: 0,
                    display_end: None,
                }],
                boxes: vec![cap],
                decorations: Vec::new(),
                inline_images: Vec::new(),
                generated: false,
                detached_initial: true,
            },
            runs: slice_runs(block, &remaining, 0),
            contour,
        })
    }
}

fn cap_height(layout: &Layout<PaintBrush>) -> Option<f32> {
    let line = layout.get(0)?;
    let (font, size) = line.items().find_map(|item| match item {
        PositionedLayoutItem::GlyphRun(glyphs) => {
            Some((glyphs.run().font().clone(), glyphs.run().font_size()))
        }
        _ => None,
    })?;
    let face = FontRef::from_index(font.data.data(), font.index).ok()?;
    let metrics = face.metrics(Size::new(size), LocationRef::default());
    metrics
        .cap_height
        .filter(|height| *height > 0.)
        .or_else(|| metrics.x_height.filter(|height| *height > 0.))
        // Fonts for scripts without uppercase forms often omit OS/2 capHeight.
        // Their ascent still provides a stable line-relative sizing anchor for
        // CSS initial-letter instead of disabling the initial entirely.
        .or_else(|| (metrics.ascent > 0.).then_some(metrics.ascent))
}

fn ink_bottom(layout: &Layout<PaintBrush>) -> Option<f32> {
    let mut bottom: Option<f32> = None;
    for item in layout.get(0)?.items() {
        if let PositionedLayoutItem::GlyphRun(glyphs) = item {
            let run = glyphs.run();
            let font = run.font();
            let face = FontRef::from_index(font.data.data(), font.index).ok()?;
            let metrics = face.glyph_metrics(Size::new(run.font_size()), LocationRef::default());
            for glyph in glyphs.positioned_glyphs() {
                let box_ = metrics.bounds(GlyphId::new(glyph.id))?;
                let edge = glyph.y - box_.y_min;
                bottom = Some(bottom.map_or(edge, |current| current.max(edge)));
            }
        }
    }
    bottom.filter(|height| *height > 0.)
}
