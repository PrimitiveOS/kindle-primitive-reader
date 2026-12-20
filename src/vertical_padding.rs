//! Vertical space around a reflow block is added once, at its first and last
//! source block. A wrapper around a table starts/ends outside the whole grid.
use crate::{
    Settings,
    book_style::{Style, borders::Pattern},
    publisher_padding::BoxArea,
    source::{Source, is_block_tag},
};
#[derive(Clone, Copy, Default)]
pub(crate) struct Space {
    pub before: u32,
    pub after: u32,
    pub before_grid: u32,
    pub after_grid: u32,
    /// Top padding of table cells whose content opens with a nested table at
    /// this block: it lies above the whole nested grid, not only this cell.
    pub host_before: u32,
    /// Bottom padding of table cells whose content closes with a nested
    /// table at this block: it lies below the whole nested grid.
    pub host_after: u32,
    pub own: [u32; 2],
}
/// The border strokes of an ordinary block box (a sidebar or framed note) whose
/// frame no other layout path draws. Tables, cells, rules, floats and anything
/// inside a table cell keep their own border handling; `fills` skips boxes the
/// fit-content path paints itself.
pub(crate) fn block_strokes(
    source: &Source,
    styles: &[Style],
    idx: usize,
    cfg: &Settings,
) -> Option<[crate::table_borders::Stroke; 4]> {
    let element = &source.elements[idx];
    let style = &styles[idx];
    let borders = style.borders.as_ref()?;
    if element.selector_only
        || element.anonymous
        || style.flow.suppressed
        || !style.flow.painted
        || style.float_side.is_some()
        // List items (contents entries with rules under them) are framed
        // like blocks; an outside marker sits outside the border box.
        || !matches!(
            style.display,
            crate::book_style::flow::Display::Block
                | crate::book_style::flow::Display::ListItem
                | crate::book_style::flow::Display::LegacyListItem
        )
        || !is_block_tag(&element.tag)
        || matches!(
            element.tag.as_str(),
            "table" | "caption" | "tr" | "td" | "th" | "thead" | "tbody" | "tfoot" | "hr"
        )
    {
        return None;
    }
    let mut parent = element.parent;
    while let Some(index) = parent {
        let ancestor = &source.elements[index];
        if matches!(ancestor.tag.as_str(), "td" | "th" | "table")
            || styles[index].float_side.is_some()
        {
            return None;
        }
        parent = ancestor.parent;
    }
    let strokes = borders.map(|border| crate::table_borders::Stroke::read_with_settings(border, cfg));
    strokes
        .iter()
        .any(|stroke| stroke.width > 0 && stroke.gray.is_some())
        .then_some(strokes)
}
pub(crate) fn layout(
    source: &Source,
    styles: &[Style],
    boxes: Option<&[BoxArea]>,
    cfg: Settings,
) -> Option<Vec<Space>> {
    layout_with_flow(
        source,
        styles,
        boxes,
        cfg,
        &crate::table_layout::TableFlow::identity(source),
        None,
        None,
    )
}
pub(crate) fn layout_with_flow(
    source: &Source,
    styles: &[Style],
    boxes: Option<&[BoxArea]>,
    cfg: Settings,
    flow: &crate::table_layout::TableFlow<'_>,
    order: Option<&[usize]>,
    float_owners: Option<&[bool]>,
) -> Option<Vec<Space>> {
    let width = cfg.text_width();
    let max = (cfg.text_height() / 2).max(1);
    if !styles.iter().any(|s| {
        s.vertical_padding
            .iter()
            .any(|p| p.pixels_with_settings(width, &cfg) > 0.)
    }) && !(0..styles.len()).any(|idx| block_strokes(source, styles, idx, &cfg).is_some())
    {
        return None;
    }
    let mut ranges: Vec<Option<(usize, usize)>> = vec![None; source.elements.len()];
    let block = |slot| &source.blocks[crate::table_layout::captions::source_index(order, slot)];
    for n in 0..source.blocks.len() {
        let b = block(n);
        if styles[b.element].flow.suppressed {
            continue;
        }
        match &mut ranges[b.element] {
            Some((_, end)) => *end = n,
            span @ None => *span = Some((n, n)),
        }
    }
    for idx in (0..ranges.len()).rev() {
        if let (Some((first, last)), Some(parent)) = (ranges[idx], source.elements[idx].parent) {
            match &mut ranges[parent] {
                Some((lo, hi)) => {
                    *lo = (*lo).min(first);
                    *hi = (*hi).max(last);
                }
                span @ None => *span = Some((first, last)),
            }
        }
    }
    let mut in_cell = Vec::with_capacity(styles.len());
    let mut spaces = vec![Space::default(); source.blocks.len()];
    for (idx, node) in source.elements.iter().enumerate() {
        let inside = matches!(node.tag.as_str(), "td" | "th")
            || flow.css_owner(idx).is_some()
            || node.parent.is_some_and(|p| in_cell[p]);
        in_cell.push(inside);
        if node.selector_only
            || styles[idx].flow.suppressed
            || float_owners.is_some_and(|owners| owners.get(idx).copied().unwrap_or(false))
            || !(is_block_tag(&node.tag)
                || matches!(node.tag.as_str(), "html" | "ol" | "ul" | "dl"))
        {
            continue;
        }
        let Some((first, last)) = ranges[idx] else {
            continue;
        };
        let base = boxes.map(|b| b[idx].outer_width).unwrap_or_else(|| {
            if inside
                && let Some(cell) = flow.block_cell(block(first))
                && width as f32 / f32::from(cell.columns)
                    >= 2.5 * cfg.styled_font(styles[idx].size_scale)
            {
                let font = cfg.styled_font(styles[idx].size_scale);
                cell.bounds(width, (font * 0.22).round() as u32).1
            } else {
                width
            }
        });
        let strokes = block_strokes(source, styles, idx, &cfg);
        let [top, bottom] = styles[idx]
            .vertical_padding
            .map(|p| (p.box_pixels_with_settings(base, &cfg) as u32).min(max));
        // A block's top and bottom border widths sit outside its padding.
        let [top, bottom] = strokes.map_or([top, bottom], |strokes| {
            [
                top.saturating_add(strokes[0].width).min(max),
                bottom.saturating_add(strokes[2].width).min(max),
            ]
        });
        let lead = &mut spaces[first];
        let opens_nested_grid = flow
            .cell(idx)
            .zip(flow.block_cell(block(first)))
            .is_some_and(|(own, first_cell)| own != first_cell);
        let before = if !inside && flow.block_cell(block(first)).is_some() {
            &mut lead.before_grid
        } else if opens_nested_grid {
            &mut lead.host_before
        } else {
            &mut lead.before
        };
        let old = *before;
        *before = before.saturating_add(top).min(max);
        if first == last && block(first).element == idx {
            lead.own[0] = *before - old;
        }
        let trail = &mut spaces[last];
        let closes_nested_grid = flow
            .cell(idx)
            .zip(flow.block_cell(block(last)))
            .is_some_and(|(own, last_cell)| own != last_cell);
        let after = if !inside && flow.block_cell(block(last)).is_some() {
            &mut trail.after_grid
        } else if closes_nested_grid {
            &mut trail.host_after
        } else {
            &mut trail.after
        };
        let old = *after;
        *after = after.saturating_add(bottom).min(max);
        if first == last && block(last).element == idx {
            trail.own[1] = *after - old;
        }
    }
    Some(spaces)
}

#[derive(Clone, Copy)]
pub(crate) struct Fill {
    pub element: usize,
    top: f32,
    bottom: f32,
    pub(super) left: i32,
    pub(super) right: i32,
    gray: u8,
    stroke: Option<Stroke>,
}

#[derive(Clone, Copy)]
struct Stroke {
    pattern: Pattern,
    alpha: u8,
    vertical: bool,
    side: u8,
}

impl Fill {
    pub fn cell(element: usize, area: BoxArea, top: f32, bottom: f32, gray: u8) -> Self {
        Self::rectangle(
            element,
            area.outer_x..area.outer_x + area.outer_width,
            top,
            bottom,
            gray,
        )
    }

    pub(crate) fn rectangle(
        element: usize,
        columns: std::ops::Range<u32>,
        top: f32,
        bottom: f32,
        gray: u8,
    ) -> Self {
        Self {
            element,
            top,
            bottom,
            left: columns.start.min(i32::MAX as u32) as i32,
            right: columns.end.min(i32::MAX as u32) as i32,
            gray,
            stroke: None,
        }
    }

    pub(crate) fn rectangle_signed(
        element: usize,
        columns: std::ops::Range<i32>,
        top: f32,
        bottom: f32,
        gray: u8,
    ) -> Self {
        Self {
            element,
            top,
            bottom,
            left: columns.start,
            right: columns.end,
            gray,
            stroke: None,
        }
    }

    pub(crate) fn patterned_rectangle(
        element: usize,
        columns: std::ops::Range<u32>,
        top: f32,
        bottom: f32,
        gray: u8,
        pattern: Pattern,
        alpha: u8,
        vertical: bool,
        side: u8,
    ) -> Self {
        let mut fill = Self::rectangle(element, columns, top, bottom, gray);
        fill.stroke = Some(Stroke {
            pattern,
            alpha,
            vertical,
            side,
        });
        fill
    }

    pub(crate) fn patterned_rectangle_signed(
        element: usize,
        columns: std::ops::Range<i32>,
        top: f32,
        bottom: f32,
        gray: u8,
        pattern: Pattern,
        alpha: u8,
        vertical: bool,
        side: u8,
    ) -> Self {
        let mut fill = Self::rectangle_signed(element, columns, top, bottom, gray);
        fill.stroke = Some(Stroke {
            pattern,
            alpha,
            vertical,
            side,
        });
        fill
    }

    pub fn painted_bottom(&self) -> f32 {
        if self.stroke.is_some_and(|stroke| {
            stroke.alpha > 0
                && !matches!(stroke.pattern, Pattern::None | Pattern::Hidden)
                && matches!(stroke.pattern, Pattern::Inset | Pattern::Outset)
        }) || (self.gray < 255
            && self.stroke.is_none_or(|stroke| {
                stroke.alpha > 0 && !matches!(stroke.pattern, Pattern::None | Pattern::Hidden)
            }))
        {
            self.bottom
        } else {
            0.
        }
    }
    pub fn paint(
        &self,
        page: &mut [u8],
        stride: usize,
        margin: usize,
        range: &std::ops::Range<f32>,
    ) {
        if stride == 0 || self.right <= self.left {
            return;
        }
        let start = ((self.top - range.start).floor().max(0.) as usize).min(page.len() / stride);
        let end = ((self.bottom - range.start).ceil().max(0.) as usize).min(page.len() / stride);
        let margin = margin as i64;
        let left = (margin + i64::from(self.left)).clamp(0, stride as i64) as usize;
        let right = (margin + i64::from(self.right)).clamp(0, stride as i64) as usize;
        if start >= end || left >= right {
            return;
        }
        for y in start..end {
            let offset = y * stride;
            let Some(stroke) = self.stroke else {
                page[offset + left..offset + right].fill(self.gray);
                continue;
            };
            let gray = stroke
                .pattern
                .gray_for_side(self.gray, usize::from(stroke.side));
            if matches!(
                stroke.pattern,
                Pattern::Solid | Pattern::Inset | Pattern::Outset
            ) && stroke.alpha == 255
            {
                page[offset + left..offset + right].fill(gray);
                continue;
            }
            let absolute_y = range.start.floor() as i64 + y as i64;
            let y_origin = self.top.floor() as i64;
            let across_width = if stroke.vertical {
                i64::from(self.right.saturating_sub(self.left))
            } else {
                (self.bottom.ceil() as i64 - self.top.floor() as i64).max(0)
            };
            for screen_x in left..right {
                let x = screen_x as i64 - margin;
                let (across, along) = if stroke.vertical {
                    (x - i64::from(self.left), absolute_y - y_origin)
                } else {
                    (absolute_y - y_origin, x - i64::from(self.left))
                };
                let painted = match stroke.pattern {
                    Pattern::None | Pattern::Hidden => false,
                    Pattern::Double if across_width >= 3 => {
                        let edge = (across_width + 1) / 3;
                        across < edge || across >= across_width - edge
                    }
                    Pattern::Dotted => {
                        let period = (2 * across_width).max(1);
                        along.rem_euclid(period) < across_width
                    }
                    Pattern::Dashed => {
                        let period = (6 * across_width).max(1);
                        along.rem_euclid(period) < 3 * across_width
                    }
                    Pattern::Solid | Pattern::Double | Pattern::Inset | Pattern::Outset => true,
                };
                if !painted || stroke.alpha == 0 {
                    continue;
                }
                let pixel = &mut page[offset + screen_x];
                *pixel = ((u32::from(gray) * u32::from(stroke.alpha)
                    + u32::from(*pixel) * u32::from(255 - stroke.alpha)
                    + 127)
                    / 255) as u8;
            }
        }
    }
}
/// Backgrounds extend through padding and supported sized wrappers.
/// Layout coordinates stay separate from text hit bounds and source offsets.
pub(crate) fn fills(
    source: &Source,
    styles: &[Style],
    boxes: Option<&[BoxArea]>,
    positions: &[(f32, f32)],
    cfg: Settings,
    includes_own_padding: impl Fn(usize) -> bool,
) -> Vec<Fill> {
    if positions.is_empty() {
        return Vec::new();
    }
    let mut spans = vec![(f32::INFINITY, f32::NEG_INFINITY); source.elements.len()];
    for (b, &(top, bottom)) in source.blocks.iter().zip(positions) {
        if styles[b.element].flow.suppressed {
            continue;
        }
        let r = &mut spans[b.element];
        r.0 = r.0.min(top);
        r.1 = r.1.max(bottom);
    }
    let mut out = Vec::new();
    for idx in (0..spans.len()).rev() {
        let (mut top, mut bottom) = spans[idx];
        if !top.is_finite() {
            continue;
        }
        let el = &source.elements[idx];
        let style = &styles[idx];
        if !el.selector_only
            && !includes_own_padding(idx)
            && (is_block_tag(&el.tag) || matches!(el.tag.as_str(), "html" | "ol" | "ul" | "dl"))
        {
            let (left, width) = boxes.map_or((0, cfg.text_width()), |b| {
                (b[idx].outer_x, b[idx].outer_width)
            });
            let [before, after] = style.vertical_padding.map(|v| {
                (v.box_pixels_with_settings(width, &cfg) as u32).min(cfg.text_height() / 2)
            });
            let strokes = block_strokes(source, styles, idx, &cfg);
            let [before, after] = strokes.map_or([before, after], |strokes| {
                [
                    before.saturating_add(strokes[0].width).min(cfg.text_height() / 2),
                    after.saturating_add(strokes[2].width).min(cfg.text_height() / 2),
                ]
            });
            top -= before as f32;
            bottom += after as f32;
            // `out` is reversed at the end (parents paint first), so a box's
            // border strokes go in before its background: the background then
            // paints first and the frame stays visible over it.
            let background = (style.flow.painted
                && (before > 0 || after > 0 || boxes.is_some_and(|boxes| boxes[idx].sized_wrapper)))
            .then_some(style.background)
            .flatten();
            if let Some(strokes) = strokes {
                let box_left = left.min(i32::MAX as u32) as i32;
                let box_right = left.saturating_add(width).min(i32::MAX as u32) as i32;
                for (side, stroke) in strokes.into_iter().enumerate() {
                    let Some((gray, alpha)) = stroke.gray else {
                        continue;
                    };
                    if stroke.width == 0 {
                        continue;
                    }
                    let thick = stroke.width.min(width).min(i32::MAX as u32) as i32;
                    let (columns, y0, y1, vertical) = match side {
                        0 => (box_left..box_right, top, (top + stroke.width as f32).min(bottom), false),
                        1 => (box_right.saturating_sub(thick)..box_right, top, bottom, true),
                        2 => (box_left..box_right, (bottom - stroke.width as f32).max(top), bottom, false),
                        _ => (box_left..box_left.saturating_add(thick).min(box_right), top, bottom, true),
                    };
                    if columns.start < columns.end && y0 < y1 {
                        out.push(Fill::patterned_rectangle_signed(
                            idx,
                            columns,
                            y0,
                            y1,
                            gray,
                            stroke.pattern,
                            alpha,
                            vertical,
                            side as u8,
                        ));
                    }
                }
            }
            if let Some(gray) = background {
                out.push(Fill {
                    element: idx,
                    left: left.min(i32::MAX as u32) as i32,
                    right: left.saturating_add(width).min(i32::MAX as u32) as i32,
                    top,
                    bottom,
                    gray,
                    stroke: None,
                });
            }
        }
        if let Some(parent) = el.parent {
            let p = &mut spans[parent];
            p.0 = p.0.min(top);
            p.1 = p.1.max(bottom);
        }
    }
    out.reverse();
    out
}

#[cfg(test)]
mod flow_tests {
    use super::*;

    #[test]
    fn signed_fill_clips_at_the_physical_page_edge() {
        let mut page = vec![255; 6];
        Fill::rectangle_signed(0, -3..2, 0.0, 1.0, 0).paint(&mut page, 6, 3, &(0.0..1.0));
        assert_eq!(page, [0, 0, 0, 0, 0, 255]);

        let mut page = vec![255; 6];
        Fill::rectangle_signed(0, 2..8, 0.0, 1.0, 0).paint(&mut page, 6, 0, &(0.0..1.0));
        assert_eq!(page, [255, 255, 0, 0, 0, 0]);
    }

    #[test]
    fn patterned_empty_host_strokes_keep_dash_dot_double_and_alpha_paint() {
        let mut dotted = vec![255; 12 * 3];
        Fill::patterned_rectangle(0, 0..12, 0.0, 3.0, 0, Pattern::Dotted, 255, false, 0).paint(
            &mut dotted,
            12,
            0,
            &(0.0..3.0),
        );
        assert_eq!(
            &dotted[0..12],
            &[0, 0, 0, 255, 255, 255, 0, 0, 0, 255, 255, 255]
        );

        let mut dashed = vec![255; 2 * 18];
        Fill::patterned_rectangle(0, 0..2, 0.0, 18.0, 0, Pattern::Dashed, 255, true, 1).paint(
            &mut dashed,
            2,
            0,
            &(0.0..18.0),
        );
        assert_eq!(&dashed[0..12], &[0; 12]);
        assert_eq!(&dashed[12..24], &[255; 12]);
        assert_eq!(&dashed[24..36], &[0; 12]);

        let mut double = vec![255; 3 * 3];
        Fill::patterned_rectangle(0, 0..3, 0.0, 3.0, 0, Pattern::Double, 255, false, 0).paint(
            &mut double,
            3,
            0,
            &(0.0..3.0),
        );
        assert_eq!(&double, &[0, 0, 0, 255, 255, 255, 0, 0, 0]);

        let mut translucent = vec![255; 1];
        Fill::patterned_rectangle(0, 0..1, 0.0, 1.0, 0, Pattern::Solid, 128, false, 0).paint(
            &mut translucent,
            1,
            0,
            &(0.0..1.0),
        );
        assert_eq!(translucent, [127]);
    }

    #[test]
    fn inset_edges_use_cre_shade_and_light_values() {
        assert_eq!(Pattern::Inset.gray_for_side(128, 0), 80);
        assert_eq!(Pattern::Inset.gray_for_side(128, 1), 128);
        assert_eq!(Pattern::Inset.gray_for_side(128, 2), 128);
        assert_eq!(Pattern::Inset.gray_for_side(128, 3), 80);
        assert_eq!(Pattern::Inset.gray_for_side(0, 0), 76);
        assert_eq!(Pattern::Inset.gray_for_side(0, 2), 178);
    }

    fn styled(body: &str) -> (Source, Vec<Style>) {
        let source = Source::parse(&format!("<html><body>{body}</body></html>")).unwrap();
        let mut book = crate::Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
        let href = book.chapters[0].href.clone();
        let styles = crate::book_style::BookStyle::load_for_flow(
            &mut book,
            &href,
            &source,
            true,
            &Default::default(),
        )
        .unwrap()
        .compute(&source.elements);
        (source, styles)
    }

    #[test]
    fn float_owner_padding_is_kept_in_its_contour_without_dropping_ancestor_padding() {
        let (source, styles) = styled(
            "<section style='padding-top:9px;padding-bottom:11px'><div id='float' style='float:left;width:30%;margin:0;padding:4px 8px 6px;border:2px solid'>Floating text</div></section>",
        );
        let owner = source
            .elements
            .iter()
            .position(|element| element.id.as_deref() == Some("float"))
            .unwrap();
        let block = source
            .blocks
            .iter()
            .position(|block| block.text.contains("Floating text"))
            .unwrap();
        let mut float_owners = vec![false; styles.len()];
        float_owners[owner] = true;
        let spaces = layout_with_flow(
            &source,
            &styles,
            None,
            Settings::default(),
            &crate::table_layout::TableFlow::identity(&source),
            None,
            Some(&float_owners),
        )
        .unwrap();
        assert_eq!((spaces[block].before, spaces[block].after), (9, 11));
    }

    #[test]
    fn removed_blocks_do_not_claim_wrapper_padding_or_background_extents() {
        let (source, styles) = styled(
            "<section style='padding-top:12px;padding-bottom:15px;background:#ccc'><p style='display:none'>Hidden first</p><p>Kept first</p><p>Kept last</p><p style='display:none'>Hidden last</p></section>",
        );
        let cfg = Settings::default();
        let spaces = layout(&source, &styles, None, cfg).unwrap();
        assert_eq!((spaces[0].before, spaces[0].after), (0, 0));
        assert_eq!((spaces[1].before, spaces[1].after), (12, 0));
        assert_eq!((spaces[2].before, spaces[2].after), (0, 15));
        assert_eq!((spaces[3].before, spaces[3].after), (0, 0));
        let fills = fills(
            &source,
            &styles,
            None,
            &[(0., 900.), (30., 50.), (60., 80.), (0., 900.)],
            cfg,
            |_| false,
        );
        assert_eq!(fills.len(), 1);
        assert_eq!((fills[0].top, fills[0].bottom), (18., 95.));
    }

    #[test]
    fn hidden_visibility_keeps_padding_geometry_but_only_visible_child_paints() {
        let (source, styles) = styled(
            "<section style='visibility:hidden;padding-top:12px;padding-bottom:15px;background:#ccc'><p style='visibility:visible;padding-top:3px;padding-bottom:4px;background:#888'>Visible child</p><p>Unpainted child</p></section>",
        );
        let cfg = Settings::default();
        let hidden = layout(&source, &styles, None, cfg).unwrap();
        let mut visible = styles.clone();
        for style in &mut visible {
            style.flow.painted = true;
        }
        let shown = layout(&source, &visible, None, cfg).unwrap();
        assert!(hidden.iter().zip(&shown).all(|(a, b)| (
            a.before,
            a.after,
            a.before_grid,
            a.after_grid
        ) == (
            b.before,
            b.after,
            b.before_grid,
            b.after_grid
        )));
        let painted = fills(
            &source,
            &styles,
            None,
            &[(30., 50.), (60., 80.)],
            cfg,
            |_| false,
        );
        assert_eq!(painted.len(), 1);
        assert_eq!(source.elements[painted[0].element].tag, "p");
        assert_eq!(
            (painted[0].top, painted[0].bottom, painted[0].gray),
            (27., 54., 136)
        );
    }
}
