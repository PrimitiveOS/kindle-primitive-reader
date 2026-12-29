//! The Pages grid uses Primitive Browser's icon, title and short caption.
use super::{Action, Button, Canvas, Icon, Item, ReadingControls, Rect, Target, TextStyle};
use crate::app::interface_language::InterfaceLanguage;
use std::ops::Range;

/// Keep the last row as full as the others, preserving command order.
pub(super) fn rows(count: usize, max_columns: usize) -> Vec<Range<usize>> {
    let lines = count.div_ceil(max_columns);
    let mut start = 0;
    (0..lines)
        .map(|line| {
            let end = start + count / lines + usize::from(line < count % lines);
            let row = start..end;
            start = end;
            row
        })
        .collect()
}

pub(super) fn caption(item: &Item, controls: &ReadingControls) -> Option<String> {
    if controls.interface_language != InterfaceLanguage::English || item.detail.is_some() {
        return item.detail.clone();
    }
    Some(
        match &item.action {
            Action::Show(crate::app::Screen::Links) => "Links on this page",
            Action::Overview => "Page thumbnails",
            Action::Skim => "Preview a jump",
            Action::PinCurrentPage => "Return here later",
            _ => return None,
        }
        .into(),
    )
}

pub(super) fn draw_tile(
    canvas: &mut Canvas,
    button: &Button,
    icon: Icon,
    rtl: bool,
    size: i32,
    pressed: bool,
) {
    let rect = button.rect.inset(5);
    let active = pressed != button.selected;
    let ink = if active { 255 } else { 0 };
    let info = matches!(button.target, Target::Invoke(Action::Heading));
    let align = |style: TextStyle| if rtl { style.right() } else { style };
    let edge = |w, leading| {
        if leading != rtl {
            rect.x + 16
        } else {
            rect.right() - w - 16
        }
    };
    if !info {
        canvas.panel(rect, 18, 2, 255 - ink);
        canvas.icon(Rect::new(edge(44, true), rect.y + 14, 44, 44), icon, ink);
    }
    let x = rect.x + 16;
    let width = rect.w - 32;
    let content_y = rect.y + if info { 12 } else { 60 };
    let bottom = rect.bottom() - 10;
    let bounds = Rect::new(x, content_y, width, bottom - content_y);
    let mut px = (size + 2).min(34);
    // Reserve a line for a live value such as the actual refresh rate.
    let wants_value = button.detail.is_some();
    let preferred_height = bounds.h - if wants_value { 34 } else { 0 };
    let (style, lines, height) = loop {
        let style = align(TextStyle::new(px).bold().ink(ink).break_long_words());
        let count = canvas.text_pages(bounds, &button.label, style).len().max(1);
        let height = (px * 5 * count as i32 + 3) / 4;
        if px <= 24 || (height <= preferred_height && (count == 1 || px <= 28)) {
            let lines = count.min((bounds.h * 4 / (px * 5)).max(1) as usize);
            break (style, lines, (px * 5 * lines as i32 + 3) / 4);
        }
        px -= 2;
    };
    let subtitle = align(TextStyle::new(24).ink(if active { 255 } else { 85 }));
    let detail = button.detail.as_deref().filter(|s| {
        !s.is_empty()
            && height + 34 <= bounds.h
            && canvas.text_pages(bounds, s, subtitle).len() == 1
    });
    let title_y = bottom - height - if detail.is_some() { 34 } else { 0 };
    canvas.text(
        Rect::new(x, title_y, width, height + 4),
        &button.label,
        style.lines(lines),
    );
    if let Some(detail) = detail {
        canvas.text(Rect::new(x, bottom - 30, width, 34), detail, subtitle);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pages_grid_keeps_every_command_in_order() {
        for count in 0..32 {
            let rows = rows(count, 4);
            assert_eq!(rows.len(), count.div_ceil(4));
            assert!(rows.iter().all(|r| (1..=4).contains(&r.len())));
            assert_eq!(
                rows.into_iter().flatten().collect::<Vec<_>>(),
                (0..count).collect::<Vec<_>>()
            );
        }
    }
}
