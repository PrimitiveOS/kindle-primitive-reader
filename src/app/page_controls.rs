//! Lower page settings. Only the document options live here. The system
//! quick panel owns power, connectivity and device state.
use super::{Button, Canvas, Rect, Target, TextStyle, Visual, font_meter};
use primitive_ui::{BLACK, PAPER, SECONDARY};

/// Preserve the complete name at the largest of the available sizes.
/// A second line is useful for translations of short labels like Rendering.
fn fitted(
    canvas: &mut Canvas,
    bounds: Rect,
    text: &str,
    preferred: i32,
    bold: bool,
    max_lines: usize,
) -> (TextStyle, i32, usize) {
    let mut px = preferred;
    loop {
        let plain = TextStyle::new(px).break_long_words();
        let style = if bold { plain.bold() } else { plain };
        let lines = canvas.text_pages(bounds, text, style).len().max(1);
        if lines == 1 || px <= 24 {
            return (style, px, lines.min(max_lines));
        }
        px = (px - 2).max(24);
    }
}

/// A numeric setting has the same title and secondary value hierarchy as a
/// Launcher row. Keep the original translated string for holds and search.
pub(super) fn draw_label(canvas: &mut Canvas, rect: Rect, label: &str, rtl: bool, size: i32) {
    let align = |style: TextStyle| if rtl { style.right() } else { style };
    let preferred = if size > 28 { 38 } else { 34 };
    if let Some((title, value)) = label.split_once(" · ") {
        let (heading, px, lines) = fitted(canvas, rect, title, preferred, true, 2);
        let (detail, small, detail_lines) = fitted(canvas, rect, value, 28, false, 2);
        if lines == 1 && detail_lines == 1 {
            let y = rect.y + (rect.h - (px + small) * 5 / 4) / 2;
            let secondary = y + px * 5 / 4;
            canvas.text(
                Rect::new(rect.x, y, rect.w, secondary - y + 4),
                title,
                align(heading),
            );
            canvas.text(
                Rect::new(rect.x, secondary, rect.w, small * 5 / 4 + 4),
                value,
                align(detail.ink(SECONDARY)),
            );
            return;
        }
    }
    let (style, px, lines) = fitted(canvas, rect, label, preferred, true, 3);
    let height = (px * 5 * lines as i32 + 3) / 4;
    canvas.text(
        Rect::new(rect.x, rect.y + (rect.h - height) / 2, rect.w, height + 4),
        label,
        align(style.lines(lines)),
    );
}

pub(in crate::app) fn draw_selector(
    canvas: &mut Canvas,
    rect: Rect,
    icon: primitive_ui::Icon,
    label: &str,
    size: i32,
    selected: bool,
    pressed: bool,
) {
    // Same round glyph and contrasting fill as primitive-quick. The
    // entire slot, including the caption, is the touch target.
    let bounds = Rect::new(rect.x + 2, rect.y, rect.w - 4, rect.h);
    let (style, px, lines) = fitted(canvas, bounds, label, size.min(30), selected, 2);
    let height = (px * 5 * lines as i32 + 3) / 4;
    let diameter = (rect.h - height - 12).clamp(28, 100);
    let y = rect.y + (rect.h - height - diameter - 4) / 2;
    let circle = Rect::new(rect.x + (rect.w - diameter) / 2, y, diameter, diameter);
    let (inside, ink) = colors(pressed != selected);
    canvas.pill(circle, 3, inside);
    canvas.icon(circle.inset(diameter / 5), icon, ink);
    canvas.text(
        Rect::new(bounds.x, circle.bottom() + 4, bounds.w, height + 4),
        label,
        style.center().lines(lines),
    );
}

pub(super) fn draw_button(button: &Button, canvas: &mut Canvas, size: i32, pressed: bool) -> bool {
    let rect = button.rect;
    match (&button.target, button.visual) {
        (Target::TopSection(_) | Target::BottomSection(_), Visual::Shortcut(icon)) => {
            draw_selector(
                canvas,
                rect,
                icon,
                &button.label,
                size,
                button.selected,
                pressed,
            );
            true
        }
        (_, Visual::ExactFont(rtl)) => {
            font_meter::draw_readout(
                canvas,
                rect,
                button.detail.as_deref().unwrap_or_default(),
                size,
                rtl,
                pressed,
            );
            true
        }
        (_, Visual::Stepper(plus)) if rect.w == super::MIN_TARGET => {
            font_meter::draw_step(canvas, rect, plus, pressed);
            true
        }
        (_, Visual::Stepper(plus)) => {
            // Let the symbol carry the step direction. Keep the accessible
            // name in the button and show it next to the round control.
            let d = 72;
            let caption = Rect::new(0, 0, rect.w - d - 32, rect.h);
            let (style, px, lines) = fitted(canvas, caption, &button.label, size, false, 2);
            let line_height = px * 5 / 4;
            let width = canvas.measure(&button.label, px).min(caption.w);
            let x = rect.x + (rect.w - width - d - 16) / 2;
            let y = rect.y + rect.h / 2;
            font_meter::draw_step(canvas, Rect::new(x, rect.y, d, rect.h), plus, pressed);
            let h = line_height * lines as i32;
            canvas.text(
                Rect::new(x + d + 16, y - h / 2, width + 6, h + 4),
                &button.label,
                style.lines(lines),
            );
            true
        }
        _ => false,
    }
}

fn colors(active: bool) -> (u8, u8) {
    if active {
        (BLACK, PAPER)
    } else {
        (PAPER, BLACK)
    }
}
