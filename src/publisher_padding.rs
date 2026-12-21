//! Publisher block boxes, measured against their parent content area.
mod constrained;
pub(crate) mod fit_content;
pub(crate) mod horizontal_margins;
mod wrappers;

use crate::{
    BlockWidthMode, Settings,
    book_style::{BoxMargin, CssLength, ImageLength, Style, WritingMode},
    source::{Source, is_block_tag},
    table_layout::Cell,
};

#[derive(Clone, Copy)]
pub(crate) struct InlineTracks {
    pub(crate) columns: usize,
    pub(crate) widths: [u32; crate::table_layout::MAX_COLUMNS],
}

#[derive(Clone, Copy)]
pub(crate) struct BoxArea {
    pub x: u32,
    pub width: u32,
    // The background of a paragraph also paints its own padding.
    pub outer_x: u32,
    pub outer_width: u32,
    border: [u32; 2],
    pub cell: Option<Cell>,
    pub inline_tracks: Option<InlineTracks>,
    pub sized_wrapper: bool,
    /// The box's own positive left and right margins, inside its parent's
    /// content box: a negative first-line indent may reach into them, as in
    /// CREngine (index and bibliography entries with hanging indents).
    pub(crate) margin_room: [u32; 2],
}

fn physical_inline_tracks(
    tracks: &crate::table_widths::TableWidths,
    rtl: bool,
) -> Option<InlineTracks> {
    let (columns, mut widths) = tracks.inline_track_widths()?;
    if rtl {
        widths[..columns].reverse();
    }
    Some(InlineTracks { columns, widths })
}

fn publisher_width(area: BoxArea, style: &Style, settings: Settings) -> Option<BoxArea> {
    let font = settings.styled_font(style.size_scale);
    let length = match style.image_width? {
        ImageLength::Pixels(px) => CssLength::Pixels(px),
        ImageLength::Fraction(ratio) => CssLength::Fraction(ratio),
        _ => return None,
    };
    let width = length.box_pixels(area.width, font);
    // Reader's own layout also sizes a framed box (a summary or letter box):
    // the declared width is its content box, so its padding and border are
    // added outside it and inset again by the area's own padding pass.
    let framed = settings.block_margins == crate::BlockMarginMode::Ignore
        && settings.block_width == BlockWidthMode::PublisherWithConstraints;
    let frame = if framed {
        let padding: f32 = style
            .padding
            .iter()
            .map(|edge| edge.box_pixels_with_settings(area.width, &settings))
            .sum();
        let border = style.borders.as_ref().map_or(0, |borders| {
            [borders[1], borders[3]]
                .map(|edge| crate::table_borders::Stroke::read_with_settings(edge, &settings).width)
                .iter()
                .sum::<u32>()
        });
        padding.max(0.0) + border as f32
    } else {
        0.0
    };
    let width = width + frame;
    if !(font.ceil()..=area.width as f32).contains(&width)
        || !framed && style.borders.is_some()
        || style.image_max_width.is_some_and(|width| !matches!(width, ImageLength::Auto))
        || !framed
            && style
                .padding
                .iter()
                .any(|edge| edge.box_pixels_with_settings(area.width, &settings) != 0.0)
        || style.horizontal_margin.iter().any(|margin| {
            matches!(margin, BoxMargin::Length(length) if length.pixels_with_settings(area.width, &settings) != 0.0)
        })
    {
        return None;
    }
    let width = width as u32;
    let remainder = area.width - width;
    let inset = match style.horizontal_margin {
        [BoxMargin::Auto, BoxMargin::Auto] => remainder / 2,
        [BoxMargin::Auto, _] => remainder,
        _ => 0,
    };
    Some(BoxArea::new(area.x + inset, width, None))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TextBoxCandidate {
    Unseen,
    Simple,
    Unsupported,
}

pub(crate) fn text_box_candidates(
    source: &Source,
    styles: &[Style],
    accepts: impl Fn(&Style) -> bool,
) -> Vec<TextBoxCandidate> {
    text_box_candidates_with_parent(source, styles, accepts, |parent| {
        source.elements[parent].tag == "body"
    })
}

pub(crate) fn text_box_candidates_with_parent(
    source: &Source,
    styles: &[Style],
    accepts: impl Fn(&Style) -> bool,
    accepts_parent: impl Fn(usize) -> bool,
) -> Vec<TextBoxCandidate> {
    text_box_candidates_with_boxes(source, styles, accepts, accepts_parent, false)
}

/// As [`text_box_candidates_with_parent`]; `text_divs` also admits a `div` and
/// a text-only `display: table` box (sized to its content, as in CREngine).
pub(crate) fn text_box_candidates_with_boxes(
    source: &Source,
    styles: &[Style],
    accepts: impl Fn(&Style) -> bool,
    accepts_parent: impl Fn(usize) -> bool,
    text_divs: bool,
) -> Vec<TextBoxCandidate> {
    // Only ordinary paragraphs represented by a single text block get this
    // policy. More elaborate boxes still use the existing provider.
    let mut candidates = vec![TextBoxCandidate::Unseen; styles.len()];
    for block in &source.blocks {
        let index = block.element;
        let element = &source.elements[index];
        let style = &styles[index];
        let eligible = candidates[index] == TextBoxCandidate::Unseen
            && (element.tag == "p" || text_divs && element.tag == "div")
            && element.parent.is_some_and(&accepts_parent)
            && (matches!(style.display, crate::book_style::flow::Display::Block)
                || text_divs && style.display == crate::book_style::flow::Display::Table)
            && style.writing_mode == WritingMode::Horizontal
            && !style.flow.suppressed
            && style.float_side.is_none()
            && accepts(style)
            && block.list_item.is_none()
            && block.table_cell.is_none()
            && !block.text.is_empty()
            && block.images.is_empty()
            && block.ruby.is_empty();
        candidates[index] = if eligible {
            TextBoxCandidate::Simple
        } else {
            TextBoxCandidate::Unsupported
        };
    }
    candidates
}

impl BoxArea {
    fn new(x: u32, width: u32, cell: Option<Cell>) -> Self {
        Self {
            x,
            width,
            outer_x: x,
            outer_width: width,
            border: [0, 0],
            cell,
            inline_tracks: None,
            sized_wrapper: false,
            margin_room: [0, 0],
        }
    }

    /// CREngine lets a negative indent use the declaring box's leading padding.
    /// Clipping the outdent to that padding leaves nearby cells and the page edge intact.
    pub fn paragraph_bounds(
        self,
        block: &crate::source::Block,
        style: &Style,
        font: f32,
    ) -> (u32, u32) {
        self.paragraph_bounds_for_text(style.direction, &block.text, style, font)
    }

    pub(crate) fn paragraph_bounds_for_text_with_settings(
        self,
        direction: parley::BaseDirection,
        text: &str,
        style: &Style,
        settings: &Settings,
    ) -> (u32, u32) {
        self.paragraph_bounds_for_text_inner(
            direction,
            text,
            style,
            settings.font_size,
            Some(settings),
        )
    }

    /// The auto direction must use the same text that is shaped. Removed inline
    /// content must not choose the side from which an outdent borrows padding.
    pub(crate) fn paragraph_bounds_for_text(
        self,
        direction: parley::BaseDirection,
        text: &str,
        style: &Style,
        font: f32,
    ) -> (u32, u32) {
        self.paragraph_bounds_for_text_inner(direction, text, style, font, None)
    }

    fn paragraph_bounds_for_text_inner(
        self,
        direction: parley::BaseDirection,
        text: &str,
        style: &Style,
        font: f32,
        settings: Option<&Settings>,
    ) -> (u32, u32) {
        let indent = settings.map_or_else(
            || style.text_indent.box_pixels(self.outer_width, font),
            |settings| {
                style
                    .text_indent
                    .box_pixels_with_settings(self.outer_width, settings)
            },
        );
        if indent >= 0.0 || self.width == self.outer_width && self.margin_room == [0, 0] {
            return (self.x, self.width);
        }
        let rtl = paragraph_is_rtl(direction, text);
        let inset = self.x - self.outer_x;
        let before = inset.saturating_sub(self.border[0]) + self.margin_room[0];
        let after = (self.outer_width - self.width - inset).saturating_sub(self.border[1])
            + self.margin_room[1];
        let outdent = ((-indent).round() as u32).min(if rtl { after } else { before });
        (
            if rtl { self.x } else { self.x - outdent },
            self.width + outdent,
        )
    }

    fn add_border(&mut self, strokes: [crate::table_borders::Stroke; 4]) {
        let left = strokes[3].width.min(self.width.saturating_sub(1));
        let right = strokes[1].width.min(self.width - left - 1);
        self.x += left;
        self.width -= left + right;
        self.border = [left, right];
    }
    fn pad(&mut self, sides: &[CssLength; 2], font: f32, settings: &Settings) {
        let left = sides[0].box_pixels_with_settings(self.width, settings);
        let right = sides[1].box_pixels_with_settings(self.width, settings);
        let sum = left + right;
        if sum <= 0. {
            return;
        }
        // Extreme or deeply nested padding must leave a usable column. Scale
        // both sides together when the publisher requests more than fits.
        let available = self.width.saturating_sub((font.ceil() as u32).max(1)) as f32;
        let remaining = sum.min(available) as u32;
        let inset = if sum <= available {
            left as u32
        } else {
            (remaining as f64 * f64::from(left) / f64::from(sum)).round() as u32
        };
        self.x += inset.min(remaining);
        self.width -= remaining;
    }
}

// Match the paragraph direction used for shaping when the document specifies auto.
// Unicode bidi isolates do not contribute to the enclosing paragraph's first strong letter.
pub(crate) fn paragraph_is_rtl(direction: parley::BaseDirection, text: &str) -> bool {
    match direction {
        parley::BaseDirection::Ltr => return false,
        parley::BaseDirection::Rtl => return true,
        parley::BaseDirection::Auto => {}
    }
    use icu_properties::{CodePointMapData, props::BidiClass};
    let classes = CodePointMapData::<BidiClass>::new();
    let mut isolates = 0_usize;
    for ch in text.chars() {
        match classes.get(ch) {
            BidiClass::LeftToRightIsolate
            | BidiClass::RightToLeftIsolate
            | BidiClass::FirstStrongIsolate => isolates += 1,
            BidiClass::PopDirectionalIsolate => isolates = isolates.saturating_sub(1),
            BidiClass::LeftToRight if isolates == 0 => return false,
            BidiClass::RightToLeft | BidiClass::ArabicLetter if isolates == 0 => return true,
            _ => {}
        }
    }
    false
}

pub(crate) fn layout(
    source: &Source,
    styles: &[Style],
    width: u32,
    font: f32,
    borders: Option<&crate::table_borders::Borders>,
    measure: impl FnMut(&crate::source::Block) -> (u32, u32),
) -> Option<Vec<BoxArea>> {
    layout_with_flow(
        source,
        styles,
        width,
        font,
        borders,
        &crate::table_layout::TableFlow::identity(source),
        Settings::default(),
        None,
        measure,
    )
}

pub(crate) fn layout_with_flow(
    source: &Source,
    styles: &[Style],
    width: u32,
    font: f32,
    borders: Option<&crate::table_borders::Borders>,
    flow: &crate::table_layout::TableFlow<'_>,
    settings: Settings,
    floated_tables: Option<&crate::float_layout::tables::Candidates>,
    mut measure: impl FnMut(&crate::source::Block) -> (u32, u32),
) -> Option<Vec<BoxArea>> {
    layout_with_flow_ranges(
        source,
        styles,
        width,
        font,
        borders,
        flow,
        settings,
        floated_tables,
        &std::collections::HashMap::new(),
        |block, _range, _cell| measure(block),
    )
}

pub(crate) fn layout_with_flow_ranges(
    source: &Source,
    styles: &[Style],
    width: u32,
    font: f32,
    borders: Option<&crate::table_borders::Borders>,
    flow: &crate::table_layout::TableFlow<'_>,
    settings: Settings,
    floated_tables: Option<&crate::float_layout::tables::Candidates>,
    // Natural widths of unsized pictures in table cells, by element.
    image_widths: &std::collections::HashMap<usize, u32>,
    mut measure: impl FnMut(
        &crate::source::Block,
        Option<&std::ops::Range<usize>>,
        Option<Cell>,
    ) -> (u32, u32),
) -> Option<Vec<BoxArea>> {
    let block_width = settings.block_width;
    // Native tables size their columns from their content, as CREngine does,
    // in Reader's own layout too (owner decision 2026-12-18): equal full-width
    // columns squeezed long cells into narrow, gappy lines.
    let stock_native = matches!(
        settings.publisher_render_mode,
        None | Some(
            crate::PublisherRenderMode::Reader
                | crate::PublisherRenderMode::Book
                | crate::PublisherRenderMode::Web
        )
    ) || styles
        .first()
        .is_some_and(|style| style.native_table_widths);
    // Text-box candidates already exclude floats. During line layout, a sized
    // box clears active footprints before using its own column geometry.
    let constrained = block_width == BlockWidthMode::PublisherWithConstraints;
    let width_candidates = match block_width {
        BlockWidthMode::Ignore => Vec::new(),
        BlockWidthMode::PublisherWithConstraints if constrained => {
            text_box_candidates(source, styles, constrained::candidate)
        }
        _ => text_box_candidates(source, styles, |style| {
            matches!(
                style.image_width,
                Some(ImageLength::Pixels(_) | ImageLength::Fraction(_))
            )
        }),
    };
    // Rules have no text run for `text_box_candidates` to measure, but their
    // declared width still defines the visible separator's page geometry.
    let horizontal_rule_widths: Vec<_> = source
        .elements
        .iter()
        .zip(styles)
        .map(|(element, style)| {
            // A rule's width is its visible length, not a text measure, so
            // Reader's own layout keeps it too (KOReader draws `width: 30%`).
            (block_width != BlockWidthMode::Ignore || settings.publisher_render_mode.is_none())
                && element.tag == "hr"
                && !style.flow.suppressed
                && matches!(
                    style.image_width,
                    Some(ImageLength::Pixels(_) | ImageLength::Fraction(_))
                )
        })
        .collect();
    let wrapper_candidates = if matches!(
        block_width,
        BlockWidthMode::PublisherWithConstraints | BlockWidthMode::PublisherWithWrappers
    ) {
        wrappers::candidates(source, styles, width, settings)
    } else {
        Vec::new()
    };
    let has_always_active_horizontal_margins = styles.iter().any(|style| {
        style.user_horizontal_margin.iter().any(|enabled| *enabled)
            || style.base_horizontal_margin.iter().any(|enabled| *enabled)
    });
    let (container_margin_candidates, signed_container_margin_candidates) =
        container_margin_candidate_vectors(source, styles, settings, width);
    let margin_candidates = if settings.publisher_horizontal_margins
        || settings.publisher_signed_horizontal_margins
        || has_always_active_horizontal_margins
    {
        horizontal_margins::candidates(source, styles, settings, width)
    } else {
        Vec::new()
    };
    if flow.is_identity()
        && (!stock_native || flow.cells().is_empty())
        && (flow.cells().is_empty() || !styles.iter().any(|style| style.inline_nowrap))
        && borders.is_none()
        && !width_candidates.contains(&TextBoxCandidate::Simple)
        && !horizontal_rule_widths.contains(&true)
        && !wrapper_candidates.contains(&true)
        && !container_margin_candidates.contains(&true)
        && !signed_container_margin_candidates.contains(&true)
        && !margin_candidates.contains(&TextBoxCandidate::Simple)
        && !(0..styles.len())
            .any(|idx| crate::vertical_padding::block_strokes(source, styles, idx, &settings).is_some())
        && !styles.iter().zip(&source.elements).any(|(style, element)| {
            !style.flow.suppressed
                && ((element.tag == "table" && style.border_collapse)
                    || (element.tag == "caption" && !flow.cells().is_empty())
                    || (matches!(element.tag.as_str(), "th" | "td") && style.image_width.is_some())
                    || (style.background.is_some()
                        && style
                            .vertical_padding
                            .iter()
                            .any(|edge| edge.pixels(width, font) > 0.))
                    || style
                        .padding
                        .iter()
                        .any(|edge| edge.pixels(width, font) > 0.0))
        })
    {
        return None;
    }
    // The source attaches its row/column metadata to text blocks. Identify
    // each cell's element once so child paragraphs share the correct box.
    let mut owners = Vec::with_capacity(source.elements.len());
    let mut tables = Vec::with_capacity(source.elements.len());
    for (idx, element) in source.elements.iter().enumerate() {
        let owner = if matches!(element.tag.as_str(), "td" | "th") {
            Some(idx)
        } else {
            element.parent.and_then(|p| owners[p])
        };
        owners.push(owner);
        tables.push(if element.tag == "table" {
            Some(idx)
        } else {
            element.parent.and_then(|p| tables[p])
        });
    }
    let mut cells = vec![None; owners.len()];
    let mut native_grids = vec![None; owners.len()];
    for &(element, cell) in flow.cells() {
        cells[element] = Some(cell);
        if matches!(cell.table, crate::table_layout::TableKey::Native(_))
            && let Some(table) = tables[element]
        {
            native_grids[table] = Some(cell);
        }
    }
    let mut widths = crate::table_widths::TableWidths::collect(
        source,
        styles,
        &tables,
        &owners,
        &cells,
        flow,
        font,
        width,
        settings,
        borders,
        stock_native,
        image_widths,
        &mut |block: &crate::source::Block| measure(block, None, None),
    );
    let mut css_widths = crate::table_widths::TableWidths::collect_css_with_ranges(
        source,
        styles,
        flow,
        font,
        width,
        settings,
        |block, range, cell| measure(block, range, Some(cell)),
    );
    let page = BoxArea::new(0, width, None);
    let rtl_paragraphs = if constrained {
        let mut rtl = vec![false; styles.len()];
        for block in &source.blocks {
            if width_candidates[block.element] == TextBoxCandidate::Simple {
                rtl[block.element] = paragraph_is_rtl(styles[block.element].direction, &block.text);
            }
        }
        rtl
    } else {
        Vec::new()
    };
    let mut sized_tables = vec![false; styles.len()];
    let mut boxes: Vec<BoxArea> = Vec::with_capacity(styles.len());
    for (idx, element) in source.elements.iter().enumerate() {
        let table = tables[idx];
        let parent = element.parent.map_or(page, |i| boxes[i]);
        if styles[idx].flow.suppressed {
            boxes.push(BoxArea::new(parent.x, parent.width, None));
            continue;
        }
        let caption_table = table.filter(|&t| {
            element.tag == "caption"
                && styles[idx].display == crate::book_style::flow::Display::TableCaption
                && native_grids[t].is_some()
        });
        let mut area = BoxArea::new(parent.x, parent.width, parent.cell);
        if let Some(table) = caption_table {
            let root = boxes[table];
            let mut inner = BoxArea::new(root.outer_x, root.outer_width, None);
            // The caption sits inside the outer stroke and outside table padding.
            if let Some(edges) = borders.and_then(|b| b.outer_edges(table)) {
                inner.add_border(edges);
            }
            area = BoxArea::new(inner.x, inner.width, None);
        }
        let css_root = flow.css_root(idx);
        if css_root {
            if constrained && let Some(published) = publisher_width(area, &styles[idx], settings) {
                area = published;
            }
            area.sized_wrapper = true;
        }
        if horizontal_rule_widths[idx] {
            // A rule's border is its line, not a frame around content, so it does not
            // stop the declared width from applying.
            let mut rule = styles[idx].clone();
            rule.borders = None;
            if let Some(published) = publisher_width(area, &rule, settings) {
                area = published;
            }
        }
        if container_margin_candidates[idx]
            && let Some(inset) = horizontal_margins::inset(area, &styles[idx], settings)
        {
            area = inset;
        } else if signed_container_margin_candidates[idx]
            && let Some((x, width)) = horizontal_margins::signed_inset(
                area.x,
                area.width,
                &styles[idx],
                settings,
                styles[idx].direction == parley::BaseDirection::Rtl,
            )
            && let Ok(x) = u32::try_from(x)
        {
            area = BoxArea::new(x, width, area.cell);
        }
        let wrapper = wrapper_candidates.get(idx) == Some(&true);
        if wrapper || width_candidates.get(idx) == Some(&TextBoxCandidate::Simple) {
            let style = &styles[idx];
            let published = if constrained && !wrapper {
                constrained::inset(area, style, settings, rtl_paragraphs[idx])
            } else {
                None
            };
            if let Some(published) = published.or_else(|| publisher_width(area, style, settings)) {
                area = published;
                area.sized_wrapper = wrapper;
            }
        }
        if margin_candidates.get(idx) == Some(&TextBoxCandidate::Simple)
            && let Some(inset) = horizontal_margins::inset(area, &styles[idx], settings)
        {
            area = inset;
        }
        if stock_native
            && let Some(grid) = native_grids[idx]
            && (area.width as f32 / f32::from(grid.columns) >= 2.5 * font
                || widths
                    .get(&idx)
                    .is_some_and(|tracks| area.width >= tracks.min_width()))
        {
            use crate::table_widths::{NativeMode, TableWidths};
            let (space, count) = borders.map_or((0, 0), |b| b.spacing_for_table(idx));
            let edges = borders.and_then(|b| b.outer_edges(idx));
            let stroke = edges.map_or(0, |edges| edges[1].width + edges[3].width);
            let style = &styles[idx];
            let floating = area.cell.is_none()
                && area.x == 0
                && area.width == width
                && floated_tables.is_some_and(|candidates| candidates.contains(idx));
            let mode = if floating {
                NativeMode::Float
            } else if settings.publisher_render_mode == Some(crate::PublisherRenderMode::Web) {
                NativeMode::Web
            } else {
                NativeMode::Book
            };
            let width = TableWidths::native_width(
                widths.get(&idx),
                style,
                area.width,
                settings,
                stroke,
                space.saturating_mul(count),
                mode,
            )
            .max(u32::from(grid.columns));
            let remainder = area.width - width;
            let inset = match style.horizontal_margin {
                [BoxMargin::Auto, BoxMargin::Auto] => remainder / 2,
                [BoxMargin::Auto, _] => remainder,
                [_, BoxMargin::Auto] => 0,
                [_, _] if grid.rtl => remainder,
                _ => 0,
            };
            area = BoxArea::new(area.x + inset, width, area.cell);
            sized_tables[idx] = true;
        }
        if let Some(cell) = cells[idx]
            && (table.is_some_and(|table| sized_tables[table])
                || area.width as f32 / f32::from(cell.columns) >= 2.5 * font)
        {
            if let crate::table_layout::TableKey::Css(key) = cell.table {
                if let (Some(grid), Some(tracks)) = (flow.css_grid(key), css_widths.get_mut(&key)) {
                    let decorated = borders.filter(|borders| borders.cells.contains_key(&cell));
                    let (offset, available) = decorated.map_or((0, area.width), |borders| {
                        borders.horizontal(cell, area.width)
                    });
                    let available = tracks.resolve_css(available, grid.explicit_root.is_some());
                    if let Some(root) = boxes.get_mut(key) {
                        root.inline_tracks = physical_inline_tracks(tracks, cell.rtl);
                    }
                    let (column, width) = tracks
                        .bounds(cell, available, 0)
                        .unwrap_or_else(|| cell.bounds(available, 0));
                    area = BoxArea::new(area.x + offset + column, width, Some(cell));
                    if let Some(borders) = decorated {
                        area.add_border(borders.cells[&cell].edges);
                    }
                }
            } else {
                let decorated = borders.filter(|b| b.cells.contains_key(&cell));
                let (offset, available) =
                    decorated.map_or((0, area.width), |b| b.horizontal(cell, area.width));
                let inset =
                    if decorated.is_some() || table.is_some_and(|id| styles[id].border_collapse) {
                        0
                    } else {
                        (font * 0.22).round() as u32
                    };
                let (start, width) = table
                    .and_then(|id| widths.get(&id))
                    .and_then(|s| s.bounds(cell, available, inset))
                    .unwrap_or_else(|| cell.bounds(available, inset));
                area = BoxArea::new(area.x + offset + start, width, Some(cell));
                if let Some(b) = decorated {
                    area.add_border(b.cells[&cell].edges);
                }
            }
        }
        if let Some(edges) = borders.and_then(|b| b.outer_edges(idx)) {
            area.add_border(edges);
        }
        if caption_table.is_some()
            && let Some(edges) = &styles[idx].borders
        {
            area.add_border(
                edges.map(|edge| crate::table_borders::Stroke::read_with_settings(edge, &settings)),
            );
        }
        if !element.selector_only
            && !(styles[idx].border_collapse
                && (element.tag == "table"
                    || matches!(
                        styles[idx].display,
                        crate::book_style::flow::Display::Table
                            | crate::book_style::flow::Display::InlineTable
                    )))
            && (is_block_tag(&element.tag)
                || caption_table.is_some()
                || matches!(element.tag.as_str(), "html" | "dl" | "ul" | "ol" | "table"))
        {
            // An ordinary block's border sits outside its padding.
            if let Some(strokes) =
                crate::vertical_padding::block_strokes(source, styles, idx, &settings)
            {
                area.add_border(strokes);
            }
            area.pad(&styles[idx].padding, font, &settings);
        }
        if (sized_tables[idx] || !stock_native && area.width >= 32)
            && let Some(tracks) = widths.get_mut(&idx)
        {
            let (space, n) = borders.map_or((0, 0), |b| b.spacing_for_table(idx));
            let available = area.width
                - space.min(area.width.saturating_sub(n.saturating_sub(1)) / n.max(1)) * n;
            if let Some(grid) = native_grids[idx]
                && available >= u32::from(grid.columns)
            {
                tracks.resolve(available);
                area.inline_tracks = physical_inline_tracks(tracks, grid.rtl);
            }
        }
        boxes.push(area);
    }
    Some(boxes)
}

fn container_margin_candidate_vectors(
    source: &Source,
    styles: &[Style],
    settings: Settings,
    width: u32,
) -> (Vec<bool>, Vec<bool>) {
    let has_block_descendants = horizontal_margins::has_block_descendants(source, styles);
    // A text-only paragraph with padding or a border (an indented verse line
    // with a hanging indent, a boxed note) is not a plain text box, so its
    // margin goes outside its border and padding here, as for a container.
    let eligible = |index: usize, style: &Style| {
        (has_block_descendants[index] || !constrained::plain_edges(style, settings, width))
            && style.display == crate::book_style::flow::Display::Block
            && style.writing_mode == WritingMode::Horizontal
            && !style.flow.suppressed
            && style.float_side.is_none()
    };
    // Outer margins change descendant placement. Text-only blocks use their
    // own text-box candidate below, so one margin is never applied twice.
    let positive = source
        .elements
        .iter()
        .zip(styles)
        .enumerate()
        .map(|(index, (_, style))| {
            eligible(index, style)
                && horizontal_margins::container_candidate(style, settings, width)
        })
        .collect();
    let signed = source
        .elements
        .iter()
        .zip(styles)
        .enumerate()
        .map(|(index, (_, style))| {
            eligible(index, style) && horizontal_margins::signed_candidate(style, settings, width)
        })
        .collect();
    (positive, signed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Book, book_style::BookStyle};

    #[test]
    fn horizontal_margin_inset_uses_one_path_for_text_and_descendant_containers() {
        let source = Source::parse(
            "<html><body><div id='text-only'>Only text</div><section id='container'><p>Child text</p></section></body></html>",
        )
        .unwrap();
        let mut styles: Vec<_> = source
            .elements
            .iter()
            .map(|element| Style {
                display: crate::book_style::flow::Display::native(&element.tag),
                ..Style::default()
            })
            .collect();
        let find = |id: &str| {
            source
                .elements
                .iter()
                .position(|element| element.id.as_deref() == Some(id))
                .unwrap()
        };
        let text_only = find("text-only");
        let container = find("container");
        for index in [text_only, container] {
            styles[index].horizontal_margin = [
                BoxMargin::Length(CssLength::Pixels(12.0)),
                BoxMargin::Length(CssLength::Pixels(12.0)),
            ];
        }
        let settings = Settings {
            publisher_horizontal_margins: true,
            ..Settings::default()
        };
        let (containers, signed_containers) =
            container_margin_candidate_vectors(&source, &styles, settings, 600);
        let text_boxes = horizontal_margins::candidates(&source, &styles, settings, 600);

        assert!(!containers[text_only]);
        assert!(!signed_containers[text_only]);
        assert!(matches!(text_boxes[text_only], TextBoxCandidate::Simple));
        assert!(containers[container]);
        assert!(!signed_containers[container]);
        assert!(!matches!(text_boxes[container], TextBoxCandidate::Simple));
    }

    #[test]
    fn signed_container_margin_expands_child_area_when_origin_stays_on_page() {
        let source = Source::parse(
            "<html><body><section id='container'><p>Child text</p></section></body></html>",
        )
        .unwrap();
        let mut styles: Vec<_> = source
            .elements
            .iter()
            .map(|element| Style {
                display: crate::book_style::flow::Display::native(&element.tag),
                ..Style::default()
            })
            .collect();
        let container = source
            .elements
            .iter()
            .position(|element| element.id.as_deref() == Some("container"))
            .unwrap();
        styles[container].horizontal_margin = [
            BoxMargin::Length(CssLength::Pixels(-12.0)),
            BoxMargin::Length(CssLength::Pixels(0.0)),
        ];
        let settings = Settings {
            publisher_signed_horizontal_margins: true,
            ..Settings::default()
        };
        let (positive, signed) =
            container_margin_candidate_vectors(&source, &styles, settings, 600);
        assert!(!positive[container]);
        assert!(signed[container]);
        assert_eq!(
            horizontal_margins::signed_inset(20, 600, &styles[container], settings, false),
            Some((8, 612))
        );
        assert!(
            horizontal_margins::signed_inset(0, 600, &styles[container], settings, false)
                .is_some_and(|(x, _)| x < 0)
        );
    }

    #[test]
    fn projected_auto_direction_chooses_the_remaining_leading_padding() {
        let source =
            Source::parse("<html><body><p style='text-indent:-100px'>Latin אבג</p></body></html>")
                .unwrap();
        let mut book = Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
        let href = book.chapters[0].href.clone();
        let styles = BookStyle::load_for_flow(&mut book, &href, &source, true, &Default::default())
            .unwrap()
            .compute(&source.elements);
        let style = &styles[source.blocks[0].element];
        let area = BoxArea {
            x: 20,
            width: 150,
            outer_x: 0,
            outer_width: 200,
            border: [0, 0],
            cell: None,
            inline_tracks: None,
            sized_wrapper: false,
            margin_room: [0, 0],
        };
        assert_eq!(
            area.paragraph_bounds_for_text(parley::BaseDirection::Auto, "Latin אבג", style, 40.),
            (0, 170)
        );
        assert_eq!(
            area.paragraph_bounds_for_text(parley::BaseDirection::Auto, "אבג", style, 40.),
            (20, 180)
        );
        assert_eq!(
            area.paragraph_bounds_for_text(parley::BaseDirection::Ltr, "אבג", style, 40.),
            (0, 170)
        );
    }

    #[test]
    fn hidden_cell_cannot_contribute_measurement_or_padding_and_plain_grids_still_repack() {
        let source=Source::parse("<html><body><table><tr><td style='display:none;padding:0 200px'>Hidden huge width</td><td id='kept' style='width:100px'>Kept</td></tr></table></body></html>").unwrap();
        let mut book = Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
        let href = book.chapters[0].href.clone();
        let styles = BookStyle::load_for_flow(&mut book, &href, &source, true, &Default::default())
            .unwrap()
            .compute(&source.elements);
        let flow = crate::table_layout::TableFlow::new(&source, &styles).unwrap();
        let mut measured = 0;
        let boxes = layout_with_flow(
            &source,
            &styles,
            600,
            40.,
            None,
            &flow,
            Settings::default(),
            None,
            |block| {
                assert!(!styles[block.element].flow.suppressed);
                measured += 1;
                (40, 40)
            },
        )
        .unwrap();
        assert_eq!(measured, 1);
        let kept = source
            .elements
            .iter()
            .position(|element| element.id.as_deref() == Some("kept"))
            .unwrap();
        assert_eq!(boxes[kept].cell.unwrap().columns, 1);
        // The table takes the kept cell's declared 100px, less its separate-cell
        // gutter; the hidden cell's 200px padding contributes nothing.
        assert_eq!((boxes[kept].x, boxes[kept].width), (9, 82));
        assert!(
            source
                .blocks
                .iter()
                .filter(|b| styles[b.element].flow.suppressed)
                .all(|b| boxes[b.element].cell.is_none())
        );
    }

    #[test]
    fn nested_boxes_resolve_percentage_edges_inside_their_table_cells() {
        let text = r#"<html><body style="padding:0 10%"><table><tr>
        <td style="padding-left:10%"><p id="first" style="padding:0 10%">Inside first</p></td>
        <td><p id="second" dir="rtl" style="padding-right:30px">Second</p></td>
        </tr></table><aside style="padding-left:20%"><p id="child" style="padding:0 1000%">Tight</p></aside>
        <p id="sibling">Outside the aside</p></body></html>"#;
        let source = Source::parse(text).unwrap();
        let mut book = Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
        let href = book.chapters[0].href.clone();
        let mut fonts =
            crate::font_context(&[crate::test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap();
        let styles =
            BookStyle::load(&mut book, &href, &source, &mut fonts).compute(&source.elements);
        // Percentage edges inside cells, on Flat's equal-width grid: this test
        // measures no content, so content-sized columns would collapse.
        let flow = crate::table_layout::TableFlow::new(&source, &styles).unwrap();
        let boxes = layout_with_flow(
            &source,
            &styles,
            1000,
            40.,
            None,
            &flow,
            Settings {
                publisher_render_mode: Some(crate::PublisherRenderMode::Flat),
                ..Settings::default()
            },
            None,
            |_| (0, 0),
        )
        .unwrap();
        let r = |id| {
            boxes[source
                .elements
                .iter()
                .position(|el| el.id.as_deref() == Some(id))
                .unwrap()]
        };
        let first = r("first");
        let second = r("second");
        let tight = r("child");
        let sibling = r("sibling");
        let (first_x, cell_width) = first.cell.unwrap().bounds(800, 9);
        let (second_x, second_width) = second.cell.unwrap().bounds(800, 9);
        let ten_percent = (cell_width as f32 * 0.1).floor() as u32;
        let nested = ((cell_width - ten_percent) as f32 * 0.1).floor() as u32;
        assert_eq!(
            (first.x, first.width),
            (
                100 + first_x + ten_percent + nested,
                cell_width - ten_percent - 2 * nested
            )
        );
        assert_eq!(
            (second.x, second.width),
            (100 + second_x, second_width - 30)
        );
        assert_eq!(tight.width, 40);
        assert_eq!((sibling.x, sibling.width), (100, 800));
    }
}

#[cfg(test)]
#[path = "publisher_padding/width_tests.rs"]
mod width_tests;

#[cfg(test)]
mod height_tests;

#[cfg(test)]
mod wrapper_tests;
