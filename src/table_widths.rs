//! Intrinsic sizing and column widths for tables in the horizontal reading view.
use crate::{
    Settings,
    book_style::{ImageLength, Style},
    source::{Block, EmbeddedImage, Source},
    table_layout::{Cell, TableKey},
};
use std::collections::{BTreeMap, HashMap};

// Larger, nested, and unsupported illustrated grids retain bounded layout.
const MAX_MEASURED_BYTES: usize = 256 * 1024;
const MAX_MEASURED_BLOCKS: usize = 2048;

/// Eligibility shared by computed table repair and intrinsic track sizing.
/// Image-only blocks may stack bounded sized images; mixed blocks may keep
/// simple in-flow inline images whose fixed widths can contribute to the cell
/// demand without decoding media during table planning.
pub(crate) fn simple_sized_image_block(block: &Block, styles: &[Style]) -> bool {
    block.text.is_empty()
        && !block.images.is_empty()
        && block.images.iter().all(|image| {
            styles.get(image.element).is_some_and(|style| {
                fixed_sized_table_image(image, style)
                    && matches!(
                        style.display,
                        crate::book_style::flow::Display::Inline
                            | crate::book_style::flow::Display::Block
                    )
            })
        })
}

/// Mixed text/image cell content is admitted only for explicitly sized inline
/// objects with bounded box geometry. Raster floats have their own contained
/// flow inside a repaired CSS table cell.
pub(crate) fn simple_sized_inline_images(block: &Block, styles: &[Style]) -> bool {
    !block.text.is_empty()
        && !block.images.is_empty()
        && block.images.iter().all(|image| {
            !image.display_block
                && styles.get(image.element).is_some_and(|style| {
                    style.display == crate::book_style::flow::Display::Inline
                        && fixed_sized_table_image(image, style)
                })
        })
}

pub(crate) fn fixed_sized_table_image(image: &EmbeddedImage, style: &Style) -> bool {
    let fixed_width = match style.image_width {
        Some(
            ImageLength::Pixels(value)
            | ImageLength::Physical(value)
            | ImageLength::Em(value)
            | ImageLength::RootEm(value),
        ) => value.is_finite() && value > 0.0,
        Some(_) => false,
        None => image
            .width
            .is_some_and(|value| value.is_finite() && value > 0.0),
    };
    fixed_width
        && !style.flow.suppressed
        && style.writing_mode == crate::book_style::WritingMode::Horizontal
        && style.image_min_width.is_none()
        && style.image_max_width.is_none()
        && style.image_max_height.is_none()
        && style.min_height.is_none()
        && style.borders.is_none()
        && style
            .padding
            .iter()
            .chain(&style.vertical_padding)
            .all(|edge| edge.is_zero())
        && style.horizontal_margin.iter().all(|margin| {
            matches!(margin, crate::book_style::BoxMargin::Length(length)
                if length.is_zero())
        })
        && style.vertical_margin.iter().all(|edge| edge.is_zero())
}

/// Intrinsic width of a bounded image-only block. Images in an empty text
/// block are placed as full-line artwork by Reader, so stacked images require
/// the widest image rather than the sum of every image in the block.
fn image_only_block_width(
    block: &Block,
    styles: &[Style],
    available: u32,
    settings: Settings,
) -> Option<u32> {
    if block.images.is_empty() {
        return Some(0);
    }
    if !simple_sized_image_block(block, styles) {
        return None;
    }
    block
        .images
        .iter()
        .map(|image| explicit_image_width(image, &styles[image.element], available, settings))
        .try_fold(0u32, |widest, width| width.map(|width| widest.max(width)))
}

/// Return (minimum object demand, maximum object demand). Objects in an
/// image-only block stack vertically; inline images in text share the
/// paragraph's maximum-content width and each independently contributes a
/// min-content floor. Breakable trailing whitespace contributes only to the
/// maximum-content bound.
fn table_image_widths(
    block: &Block,
    styles: &[Style],
    available: u32,
    settings: Settings,
) -> Option<(u32, u32)> {
    if block.images.is_empty() {
        return Some((0, 0));
    }
    if block.text.is_empty() {
        let width = image_only_block_width(block, styles, available, settings)?;
        return Some((width, width));
    }
    if !simple_sized_inline_images(block, styles) {
        return None;
    }
    block
        .images
        .iter()
        .try_fold((0_u32, 0_u32), |(minimum, maximum), image| {
            let width = explicit_image_width(image, &styles[image.element], available, settings)?;
            let gap = if image.space_after {
                (settings.font_size * 0.25).ceil().max(0.0) as u32
            } else {
                0
            };
            Some((
                minimum.max(width),
                maximum.checked_add(width.checked_add(gap)?)?,
            ))
        })
}

fn table_image_widths_in_cell(
    block: &Block,
    styles: &[Style],
    available: u32,
    settings: Settings,
    flow: &crate::table_layout::TableFlow<'_>,
    cell: Cell,
    range: Option<&std::ops::Range<usize>>,
) -> Option<(u32, u32)> {
    let Some(range) = range else {
        return table_image_widths(block, styles, available, settings);
    };
    let mut minimum = 0_u32;
    let mut maximum = 0_u32;
    for image in &block.images {
        let image_cell = flow
            .css_owner(image.element)
            .and_then(|owner| flow.cell(owner));
        let in_range = range.start <= image.offset && image.offset <= range.end;
        if image_cell != Some(cell) {
            if image_cell.is_none() && in_range {
                return None;
            }
            continue;
        }
        if !in_range {
            continue;
        }
        let style = styles.get(image.element)?;
        if image.display_block
            || style.display != crate::book_style::flow::Display::Inline
            || !fixed_sized_table_image(image, style)
        {
            return None;
        }
        let width = explicit_image_width(image, style, available, settings)?;
        let gap = if image.space_after {
            (settings.font_size * 0.25).ceil().max(0.0) as u32
        } else {
            0
        };
        minimum = minimum.max(width);
        maximum = maximum.checked_add(width.checked_add(gap)?)?;
    }
    Some((minimum, maximum))
}

fn explicit_image_width(
    image: &EmbeddedImage,
    style: &Style,
    available: u32,
    settings: Settings,
) -> Option<u32> {
    let width = match style.image_width {
        Some(width) => width.pixels(available, style.font_pixels(settings))?,
        None => {
            let html_scale = if settings.render_dpi == 0 {
                1.0
            } else {
                f32::from(settings.render_dpi) / 96.0
            };
            image.width? * html_scale
        }
    };
    if !width.is_finite() || width <= 0.0 {
        return None;
    }
    let bounded = width.ceil().min(available as f32) as u32;
    (bounded > 0).then_some(bounded)
}

#[derive(Default)]
struct Column {
    min: u32,
    max: u32,
    sum: u64,
    count: u32,
    percent: u32,
    fixed: u32,
}

impl Column {
    fn observe(&mut self, style: &Style, min: u32, max: u32, settings: Settings) {
        let outer_min = intrinsic_width(min, style, settings);
        let outer_max = intrinsic_width(max, style, settings);
        self.min = self.min.max(outer_min);
        self.max = self.max.max(outer_max);
        self.sum += u64::from(outer_max);
        self.count += 1;
    }

    fn prefer_hint(&mut self, style: &Style, settings: Settings, width: u32, same_kind_only: bool) {
        match style.image_width {
            Some(ImageLength::Fraction(ratio)) => {
                let percent = ((ratio * 25600.).round() / 256.).clamp(0., 100.) as u32;
                if !same_kind_only || self.fixed == 0 {
                    self.percent = self.percent.max(percent);
                }
            }
            Some(hint) if !same_kind_only || self.percent == 0 => {
                let fixed = hint
                    .pixels(width, style.font_pixels(settings))
                    .unwrap_or(0.)
                    .clamp(0., width as f32) as u32;
                self.fixed = self.fixed.max(fixed);
            }
            _ => (),
        }
    }

    fn prefer_group_minimum(
        tracks: &mut [Self],
        indices: &[usize],
        style: &Style,
        settings: Settings,
        width: u32,
    ) {
        if indices.is_empty() || indices.len() > crate::table_layout::MAX_COLUMNS || width == 0 {
            return;
        }
        let percent_group = matches!(style.image_width, Some(ImageLength::Fraction(_)));
        let total = match style.image_width {
            Some(ImageLength::Fraction(ratio)) => {
                (ratio * width as f32).round().clamp(0.0, width as f32) as u32
            }
            Some(ImageLength::Auto | ImageLength::FitContent) | None => return,
            Some(hint) => hint
                .pixels(width, style.font_pixels(settings))
                .unwrap_or(0.0)
                .clamp(0.0, width as f32) as u32,
        };
        let current: Vec<_> = indices
            .iter()
            .map(|&index| {
                let track = &tracks[index];
                let percent = (u64::from(track.percent) * u64::from(width) / 100) as u32;
                track.min.max(track.fixed).max(percent)
            })
            .collect();
        let current_total = current
            .iter()
            .fold(0u64, |sum, &track| sum.saturating_add(u64::from(track)));
        let shortfall = u64::from(total).saturating_sub(current_total);
        if shortfall == 0 {
            return;
        }
        let count = indices.len() as u64;
        let base = (shortfall / count) as u32;
        let remainder = (shortfall % count) as usize;
        for (offset, (&index, &current)) in indices.iter().zip(&current).enumerate() {
            let share = base + if offset < remainder { 1 } else { 0 };
            let preferred = current.saturating_add(share);
            let percent = ((u64::from(preferred) * 100).div_ceil(u64::from(width))).min(100) as u32;
            if percent_group || tracks[index].percent > 0 {
                tracks[index].percent = tracks[index].percent.max(percent);
            } else {
                tracks[index].fixed = tracks[index].fixed.max(preferred);
            }
        }
    }
}

// Percentage padding depends on the final outer width. Invert that relationship
// while measuring a cell with no assigned width yet.
fn intrinsic_width(content: u32, style: &Style, settings: Settings) -> u32 {
    let mut width = content;
    let mut percent = 0.0;
    let mut terms = 0;
    for edge in &style.padding {
        match edge {
            crate::book_style::CssLength::Fraction(r) if *r > 0. => {
                percent += (r * 25600.).round() / 25600.;
                terms += 1;
            }
            _ => width = width.saturating_add(edge.box_pixels_with_settings(0, &settings) as u32),
        }
    }
    if percent > 0. && percent < 1. {
        width
            .saturating_add((width as f64 * f64::from(percent) / (1. - f64::from(percent))) as u32)
            .saturating_add(terms)
    } else {
        width
    }
}

pub(super) struct TableWidths {
    columns: Vec<Column>,
    edges: Vec<u32>,
    has_nowrap: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum NativeMode {
    Book,
    Web,
    Float,
}

impl TableWidths {
    /// Keep resolved track sizes available to the bounded inline table path.
    /// The track map uses the same 64-column limit as the shared table grid.
    pub(super) fn inline_track_widths(
        &self,
    ) -> Option<(usize, [u32; crate::table_layout::MAX_COLUMNS])> {
        if !(1..=crate::table_layout::MAX_COLUMNS).contains(&self.columns.len())
            || self.edges.len() != self.columns.len() + 1
        {
            return None;
        }
        let mut widths = [0; crate::table_layout::MAX_COLUMNS];
        for (index, pair) in self.edges.windows(2).enumerate() {
            widths[index] = pair[1].saturating_sub(pair[0]);
        }
        Some((self.columns.len(), widths))
    }

    /// The narrowest width at which every column still fits its content.
    pub(super) fn min_width(&self) -> u32 {
        self.columns
            .iter()
            .fold(0u32, |sum, column| sum.saturating_add(column.min.max(1)))
    }

    pub(super) fn collect(
        source: &Source,
        styles: &[Style],
        tables: &[Option<usize>],
        owners: &[Option<usize>],
        cells: &[Option<Cell>],
        flow: &crate::table_layout::TableFlow<'_>,
        font: f32,
        width: u32,
        settings: Settings,
        borders: Option<&crate::table_borders::Borders>,
        stock_native: bool,
        image_widths: &std::collections::HashMap<usize, u32>,
        mut measure: impl FnMut(&Block) -> (u32, u32),
    ) -> BTreeMap<usize, Self> {
        let mut groups: BTreeMap<usize, Vec<(&Block, Cell)>> = BTreeMap::new();
        for block in &source.blocks {
            if !styles[block.element].flow.suppressed
                && let Some(cell) = flow.block_cell(block)
                && matches!(cell.table, TableKey::Native(_))
                && let Some(table) = tables[block.element]
            {
                groups.entry(table).or_default().push((block, cell));
            }
        }
        let mut column_styles = BTreeMap::<usize, Vec<&Style>>::new();
        if stock_native {
            for (index, element) in source.elements.iter().enumerate() {
                if (element.tag == "col"
                    || styles[index].display == crate::book_style::flow::Display::TableColumn)
                    && !styles[index].flow.suppressed
                    && let Some(table) = tables[index]
                {
                    column_styles.entry(table).or_default().push(&styles[index]);
                }
            }
        }
        let mut out = BTreeMap::new();
        let mut bytes = MAX_MEASURED_BYTES;
        let mut count = MAX_MEASURED_BLOCKS;
        // A nested table's intrinsic width is a demand on its host cell, as in
        // CREngine. Nested tables follow their host in source order, so size
        // the innermost first and hand each result to the host table.
        let mut nested_demands: BTreeMap<usize, Vec<(usize, u32, u32)>> = BTreeMap::new();
        for (table, blocks) in groups.into_iter().rev() {
            let nowrap = blocks.iter().any(|(block, _)| {
                styles[block.element].inline_nowrap
                    || block
                        .styled_text
                        .iter()
                        .any(|run| styles[run.element].inline_nowrap)
            });
            if !stock_native
                && !nowrap
                && !styles[table].border_collapse
                && !blocks
                    .iter()
                    .filter_map(|(b, _)| owners[b.element])
                    .any(|i| {
                        styles[i]
                            .image_width
                            .and_then(ImageLength::css_length)
                            .is_some()
                    })
            {
                continue;
            }
            let text_bytes = blocks.iter().map(|(b, _)| b.text.len()).sum::<usize>();
            // Pictures in cells are measured only when their widths are fixed
            // (they then join the cell's demand), or when the table declares a
            // width for every column (as `<col>` widths, which then set the
            // tracks, as in CREngine). Other illustrated tables keep the
            // bounded fallback.
            let declared_columns = column_styles.get(&table).is_some_and(|columns| {
                let grid = blocks
                    .iter()
                    .map(|(_, cell)| {
                        usize::from(cell.columns)
                            .max(usize::from(cell.column).saturating_add(usize::from(cell.span)))
                    })
                    .max()
                    .unwrap_or(0);
                grid > 0
                    && columns.len() >= grid
                    && columns.iter().take(grid).all(|style| {
                        !matches!(
                            style.image_width,
                            None | Some(ImageLength::Auto | ImageLength::FitContent)
                        )
                    })
            });
            if blocks.len() > count
                || text_bytes > bytes
                || blocks.iter().any(|(block, cell)| {
                    (!stock_native && cell.has_column_tracks())
                        || (!stock_native && !nowrap && cell.span != 1)
                        || !block.images.is_empty()
                            && !declared_columns
                            && !simple_sized_image_block(block, styles)
                            && !simple_sized_inline_images(block, styles)
                            && !block.images.iter().all(|image| {
                                image_widths.contains_key(&image.element)
                                    || styles.get(image.element).is_some_and(|style| {
                                        fixed_sized_table_image(image, style)
                                    })
                            })
                })
            {
                continue;
            }
            count -= blocks.len();
            bytes -= text_bytes;
            let mut demands: BTreeMap<usize, (u32, u32)> = BTreeMap::new();
            // Nested native tables can expose a stale column count on the
            // first source cell even though a later cell occupies a farther
            // track. Size from the widest declared grid or retained cell edge
            // so the width probe remains bounded and cannot index past it.
            let columns = blocks
                .iter()
                .map(|(_, cell)| {
                    usize::from(cell.columns)
                        .max(usize::from(cell.column).saturating_add(usize::from(cell.span)))
                })
                .max()
                .unwrap_or(0);
            if !(1..=crate::table_layout::MAX_COLUMNS).contains(&columns)
                || blocks.iter().any(|(_, cell)| cell.span == 0)
            {
                continue;
            }
            for (block, _) in blocks {
                if let Some(owner) = owners[block.element] {
                    let (mut min, mut max) = measure(block);
                    // Fixed-width pictures: an image-only block stacks them,
                    // inline pictures share the line with the text.
                    let pictures = block.images.iter().filter_map(|image| {
                        if let Some(&natural) = image_widths.get(&image.element) {
                            return Some(natural.min(width));
                        }
                        let style = styles.get(image.element)?;
                        fixed_sized_table_image(image, style).then(|| {
                            match style.image_width {
                                Some(length) => length
                                    .pixels(width, style.font_pixels(settings))
                                    .unwrap_or(0.0),
                                None => image.width.unwrap_or(0.0),
                            }
                            .max(0.0)
                            .ceil() as u32
                        })
                    });
                    if block.text.is_empty() {
                        let widest = pictures.max().unwrap_or(0);
                        min = min.max(widest);
                        max = max.max(widest);
                    } else {
                        let pictures: Vec<u32> = pictures.collect();
                        min = min.max(pictures.iter().copied().max().unwrap_or(0));
                        max = max.saturating_add(pictures.iter().sum::<u32>());
                    }
                    let demand = demands.entry(owner).or_default();
                    demand.0 = demand.0.max(min);
                    demand.1 = demand.1.max(max);
                }
            }
            for (owner, min, max) in nested_demands.remove(&table).unwrap_or_default() {
                let demand = demands.entry(owner).or_default();
                demand.0 = demand.0.max(min);
                demand.1 = demand.1.max(max);
            }
            let mut tracks: Vec<_> = (0..columns).map(|_| Column::default()).collect();
            if let Some(columns) = column_styles.get(&table) {
                for (track, style) in tracks.iter_mut().zip(columns) {
                    track.prefer_hint(style, settings, width, true);
                }
            }
            let mut spanning = Vec::new();
            for (owner, (min, max)) in demands {
                let Some(cell) = cells[owner] else { continue };
                let style = &styles[owner];
                let stroke = borders.and_then(|b| b.cells.get(&cell)).map_or_else(
                    || {
                        if stock_native && !styles[table].border_collapse {
                            2 * (font * 0.22).round() as u32
                        } else {
                            0
                        }
                    },
                    |c| c.edges[3].width + c.edges[1].width,
                );
                let min = min.saturating_add(stroke);
                let max = max.saturating_add(stroke);
                if cell.span == 1 {
                    let track = &mut tracks[usize::from(cell.column)];
                    track.observe(style, min, max, settings);
                    track.prefer_hint(style, settings, width, stock_native);
                } else {
                    spanning.push((cell, style, min, max));
                }
            }
            // A merged cell contributes only the width its existing tracks cannot supply.
            spanning.sort_by_key(|(cell, ..)| cell.span);
            for (cell, style, min, max) in spanning {
                let start = usize::from(cell.column);
                let span = usize::from(cell.span);
                let tracks = &mut tracks[start..start + span];
                let min = intrinsic_width(min, style, settings);
                let max = intrinsic_width(max, style, settings);
                let occupied_min = tracks.iter().fold(0u32, |sum, c| sum.saturating_add(c.min));
                let occupied_max = tracks.iter().fold(0u32, |sum, c| sum.saturating_add(c.max));
                let mut short_min = min.saturating_sub(occupied_min);
                let mut short_max = max.saturating_sub(occupied_max);
                for (idx, track) in tracks.iter_mut().enumerate() {
                    let remaining = (span - idx) as u32;
                    let extra_min = short_min.div_ceil(remaining);
                    let extra_max = short_max.div_ceil(remaining);
                    short_min -= extra_min;
                    short_max -= extra_max;
                    track.min += extra_min;
                    track.max = (track.max + extra_max).max(track.min);
                }
            }
            if let Some(host) = owners[table]
                && let Some(parent) = source.elements[table].parent.and_then(|p| tables[p])
            {
                let (space, gaps) = borders.map_or((0, 0), |b| b.spacing_for_table(table));
                let spacing = space.saturating_mul(gaps);
                let min = tracks
                    .iter()
                    .fold(spacing, |sum, c| sum.saturating_add(c.min.max(1)));
                let max = tracks.iter().fold(spacing, |sum, c| {
                    sum.saturating_add(c.max.max(c.fixed).max(1))
                });
                nested_demands
                    .entry(parent)
                    .or_default()
                    .push((host, min, max));
            }
            out.insert(
                table,
                Self {
                    columns: tracks,
                    edges: Vec::new(),
                    has_nowrap: nowrap,
                },
            );
        }
        out
    }

    /// Size the whole native table before applying cell spacing and track edges.
    /// Book keeps normal explicitly sized tables at container width. The
    /// surrounding float establishes an explicit width even in Book mode.
    pub(super) fn native_width(
        tracks: Option<&Self>,
        style: &Style,
        available: u32,
        settings: Settings,
        border_width: u32,
        spacing: u32,
        mode: NativeMode,
    ) -> u32 {
        let outer = |width: u32| {
            let width = width.saturating_add(border_width);
            if style.border_collapse {
                width
            } else {
                intrinsic_width(width, style, settings)
            }
        };
        let min = tracks.map_or(1, |t| {
            let text = t
                .columns
                .iter()
                .fold(0u32, |sum, c| sum.saturating_add(c.min.max(1)));
            outer(text.saturating_add(spacing))
        });
        let declared = style
            .image_width
            .and_then(|width| width.pixels(available, style.font_pixels(settings)));
        let enforce_width = mode != NativeMode::Book;
        let preferred = match declared {
            Some(width) if enforce_width => {
                let width = width.max(0.0) as u32;
                if style.box_sizing == crate::book_style::BoxSizing::BorderBox
                    || (mode == NativeMode::Float && !style.box_sizing_explicit)
                {
                    width
                } else {
                    outer(width)
                }
            }
            Some(_) => available,
            None => tracks.map_or(available, |t| {
                let content = available.saturating_sub(border_width.saturating_add(spacing));
                let natural = t.columns.iter().fold(spacing, |sum, col| {
                    let percent = (u64::from(content) * u64::from(col.percent) / 100) as u32;
                    sum.saturating_add(col.max.max(col.fixed).max(percent).max(1))
                });
                outer(natural)
            }),
        };
        let bound = if enforce_width {
            let maximum = style
                .image_max_width
                .and_then(|width| width.pixels(available, style.font_pixels(settings)))
                .map_or(available, |width| width.max(0.0) as u32);
            let minimum = style.min_width.map_or(0, |width| {
                width.box_pixels_with_settings(available, &settings) as u32
            });
            preferred.min(maximum).max(minimum)
        } else {
            preferred
        };
        if enforce_width
            && declared.is_some_and(|width| width > 0.)
            && tracks.is_some_and(|t| t.has_nowrap)
        {
            // A publisher-sized table stays constrained; a nowrap cell can
            // fall back to natural breaks when the tracks cannot honor its min.
            bound.min(available)
        } else {
            bound.max(min).min(available)
        }
    }

    /// Simple CSS grids use the same measured column tracks as HTML tables.
    /// The elements are already classified, including repaired anonymous rows.
    pub(super) fn collect_css(
        source: &Source,
        styles: &[Style],
        flow: &crate::table_layout::TableFlow<'_>,
        font: f32,
        width: u32,
        settings: Settings,
        mut measure: impl FnMut(&Block) -> (u32, u32),
    ) -> BTreeMap<usize, Self> {
        Self::collect_css_with_ranges(
            source,
            styles,
            flow,
            font,
            width,
            settings,
            |block, _range, _cell| measure(block),
        )
    }

    pub(super) fn collect_css_with_ranges(
        source: &Source,
        styles: &[Style],
        flow: &crate::table_layout::TableFlow<'_>,
        font: f32,
        width: u32,
        settings: Settings,
        mut measure: impl FnMut(&Block, Option<&std::ops::Range<usize>>, Cell) -> (u32, u32),
    ) -> BTreeMap<usize, Self> {
        if !flow.has_repaired_css() {
            return BTreeMap::new();
        }
        let anonymous_cell_style = Style::default();
        let mut groups =
            BTreeMap::<usize, Vec<(&Block, Cell, usize, Option<std::ops::Range<usize>>)>>::new();
        let mut column_counts = BTreeMap::<usize, usize>::new();
        for &(_, cell) in flow.cells() {
            if let TableKey::Css(key) = cell.table {
                groups.entry(key).or_default();
                column_counts.insert(key, usize::from(cell.columns));
            }
        }
        for (block_index, block) in source.blocks.iter().enumerate() {
            if styles[block.element].flow.suppressed {
                continue;
            }
            if let Some(spans) = block
                .flow_origins
                .source_text_spans_with_boundaries(&block.text)
                .or_else(|| block.flow_origins.source_text_spans(&block.text))
            {
                let mut mapped = Vec::new();
                for (text_owner, range) in &spans {
                    let cell = flow
                        .css_text_cell(block_index, *text_owner, range)
                        .or_else(|| {
                            flow.css_owner(*text_owner)
                                .and_then(|owner| flow.cell(owner))
                        });
                    if let Some(cell) = cell
                        && let TableKey::Css(key) = cell.table
                    {
                        let owner = flow.css_owner(*text_owner).unwrap_or(*text_owner);
                        mapped.push((key, owner, range.clone(), cell));
                    }
                }
                if !mapped.is_empty() {
                    let mapped_image_ranges: Vec<_> = mapped
                        .iter()
                        .map(|(key, _, range, cell)| (*key, range.clone(), *cell))
                        .collect();
                    let same_cell = mapped.len() == spans.len()
                        && mapped.iter().all(|(_, _, _, cell)| *cell == mapped[0].3)
                        && block.images.iter().all(|image| {
                            flow.css_owner(image.element)
                                .and_then(|owner| flow.cell(owner))
                                == Some(mapped[0].3)
                        });
                    if same_cell {
                        let (key, owner, _, cell) = &mapped[0];
                        let owner = flow.css_owner(block.element).unwrap_or(*owner);
                        groups
                            .entry(*key)
                            .or_default()
                            .push((block, *cell, owner, None));
                    } else {
                        let mut contiguous =
                            Vec::<(usize, usize, std::ops::Range<usize>, Cell)>::new();
                        for (key, owner, range, cell) in mapped {
                            if let Some((previous_key, _, previous_range, previous_cell)) =
                                contiguous.last_mut()
                                && *previous_key == key
                                && *previous_cell == cell
                            {
                                if previous_range.end == range.start {
                                    previous_range.end = range.end;
                                    continue;
                                }
                                if range.start < previous_range.end {
                                    let overlap = range.start..previous_range.end.min(range.end);
                                    if block
                                        .text
                                        .get(overlap)
                                        .is_some_and(|text| text.chars().all(char::is_whitespace))
                                    {
                                        previous_range.end = previous_range.end.max(range.end);
                                        continue;
                                    }
                                }
                            }
                            contiguous.push((key, owner, range, cell));
                        }
                        for (key, owner, range, cell) in contiguous {
                            groups
                                .entry(key)
                                .or_default()
                                .push((block, cell, owner, Some(range)));
                        }
                    }
                    for image in &block.images {
                        let Some(image_owner) = flow.css_owner(image.element) else {
                            continue;
                        };
                        let Some(image_cell) = flow.cell(image_owner) else {
                            continue;
                        };
                        let TableKey::Css(image_key) = image_cell.table else {
                            continue;
                        };
                        let represented = mapped_image_ranges.iter().any(|(key, range, cell)| {
                            *key == image_key
                                && *cell == image_cell
                                && range.start <= image.offset
                                && image.offset <= range.end
                        });
                        if !represented {
                            groups.entry(image_key).or_default().push((
                                block,
                                image_cell,
                                image_owner,
                                Some(image.offset..image.offset),
                            ));
                        }
                    }
                    continue;
                }
            }
            let Some(owner) = flow.css_owner(block.element) else {
                continue;
            };
            let Some(cell) = flow.cell(owner) else {
                continue;
            };
            if let TableKey::Css(key) = cell.table {
                groups
                    .entry(key)
                    .or_default()
                    .push((block, cell, owner, None));
            }
        }
        let mut out = BTreeMap::new();
        let mut nested_demands = BTreeMap::<usize, HashMap<Cell, (usize, u32, u32)>>::new();
        let mut remaining_bytes = MAX_MEASURED_BYTES;
        let mut remaining_blocks = MAX_MEASURED_BLOCKS;
        let mut keys: Vec<_> = groups.keys().copied().collect();
        keys.sort_by(|left, right| {
            element_depth(source, *right).cmp(&element_depth(source, *left))
        });
        for key in keys {
            let blocks = groups.remove(&key).unwrap_or_default();
            if blocks.iter().any(|(block, cell, _, range)| {
                table_image_widths_in_cell(
                    block,
                    styles,
                    width,
                    settings,
                    flow,
                    *cell,
                    range.as_ref(),
                )
                .is_none()
            }) {
                continue;
            }
            let bytes = blocks
                .iter()
                .map(|(block, _, _, range)| range.as_ref().map_or(block.text.len(), |r| r.len()))
                .sum::<usize>();
            if blocks.len() > remaining_blocks || bytes > remaining_bytes {
                continue;
            }
            remaining_bytes -= bytes;
            remaining_blocks -= blocks.len();
            let columns = column_counts.get(&key).copied().unwrap_or(0);
            if columns == 0 {
                continue;
            }
            let mut demands = nested_demands.remove(&key).unwrap_or_default();
            for (block, cell, owner, range) in blocks {
                let (mut min, mut max) = measure(block, range.as_ref(), cell);
                if let Some((image_minimum, image_maximum)) = table_image_widths_in_cell(
                    block,
                    styles,
                    width,
                    settings,
                    flow,
                    cell,
                    range.as_ref(),
                ) {
                    min = min.max(image_minimum);
                    max = max.saturating_add(image_maximum).max(min);
                }
                let demand = demands.entry(cell).or_insert((owner, 0, 0));
                demand.1 = demand.1.max(min);
                demand.2 = demand.2.max(max);
            }
            let mut tracks: Vec<_> = (0..columns).map(|_| Column::default()).collect();
            let mut grouped_columns = BTreeMap::<usize, Vec<usize>>::new();
            if let Some(column_styles) = flow.css_column_styles(key) {
                for (index, (hint, track)) in column_styles.iter().zip(&mut tracks).enumerate() {
                    for &element in &hint.group_elements {
                        grouped_columns.entry(element).or_default().push(index);
                    }
                    if let Some(element) = hint.element {
                        track.prefer_hint(&styles[element], settings, width, false);
                    }
                }
            }
            let mut spanning = Vec::new();
            for (cell, (owner, min, max)) in demands {
                let style = if cell.anonymous
                    && matches!(
                        styles[owner].display,
                        crate::book_style::flow::Display::Table
                            | crate::book_style::flow::Display::InlineTable
                            | crate::book_style::flow::Display::TableRow
                            | crate::book_style::flow::Display::TableRowGroup
                            | crate::book_style::flow::Display::TableHeaderGroup
                            | crate::book_style::flow::Display::TableFooterGroup
                    ) {
                    &anonymous_cell_style
                } else {
                    &styles[owner]
                };
                if cell.span == 1 {
                    let track = &mut tracks[usize::from(cell.column)];
                    track.observe(style, min, max, settings);
                    track.prefer_hint(style, settings, width, false);
                } else {
                    spanning.push((cell, style, min, max));
                }
            }
            spanning.sort_by_key(|(cell, ..)| cell.span);
            for (cell, style, min, max) in spanning {
                let start = usize::from(cell.column);
                let end = start + usize::from(cell.span);
                let Some(span_tracks) = tracks.get_mut(start..end) else {
                    continue;
                };
                let min = intrinsic_width(min, style, settings);
                let max = intrinsic_width(max, style, settings);
                let occupied_min = span_tracks
                    .iter()
                    .fold(0u32, |sum, track| sum.saturating_add(track.min));
                let occupied_max = span_tracks
                    .iter()
                    .fold(0u32, |sum, track| sum.saturating_add(track.max));
                let mut short_min = min.saturating_sub(occupied_min);
                let mut short_max = max.saturating_sub(occupied_max);
                let span_count = span_tracks.len();
                for (index, track) in span_tracks.iter_mut().enumerate() {
                    let remaining = (span_count - index) as u32;
                    let extra_min = short_min.div_ceil(remaining);
                    let extra_max = short_max.div_ceil(remaining);
                    short_min -= extra_min;
                    short_max -= extra_max;
                    track.min = track.min.saturating_add(extra_min);
                    track.max = track.max.saturating_add(extra_max).max(track.min);
                }
            }
            for (element, indices) in grouped_columns {
                Column::prefer_group_minimum(
                    &mut tracks,
                    &indices,
                    &styles[element],
                    settings,
                    width,
                );
            }
            let table = Self {
                columns: tracks,
                edges: Vec::new(),
                has_nowrap: false,
            };
            let (nested_min, nested_max) = table.intrinsic_range(&styles[key], width, settings);
            out.insert(key, table);

            if let Some((parent_key, parent_cell_element, parent_cell)) =
                nested_css_parent(source, flow, key)
            {
                let demand = nested_demands
                    .entry(parent_key)
                    .or_default()
                    .entry(parent_cell)
                    .or_insert((parent_cell_element, 0, 0));
                demand.1 = demand.1.max(nested_min);
                demand.2 = demand.2.max(nested_max);
            }
        }
        out
    }

    fn intrinsic_range(&self, root: &Style, width: u32, settings: Settings) -> (u32, u32) {
        let columns = self.columns.len() as u32;
        let min = self.columns.iter().fold(columns, |sum, column| {
            sum.saturating_add(column.min.max(column.fixed))
        });
        let max = self.columns.iter().fold(columns, |sum, column| {
            sum.saturating_add(column.max.max(column.fixed))
        });
        css_root_intrinsic_range(min, max, root, width, settings, columns)
    }

    pub(super) fn resolve_css(&mut self, available: u32, explicit: bool) -> u32 {
        let natural = self
            .columns
            .iter()
            .fold(0u32, |width, col| width.saturating_add(col.max));
        let hinted = self.columns.iter().any(|c| c.percent > 0 || c.fixed > 0);
        let width = if explicit || hinted {
            available
        } else {
            natural.max(self.columns.len() as u32).min(available)
        };
        if self.edges.last() != Some(&width) {
            self.resolve(width);
        }
        width
    }

    /// Allocate the publisher's fixed and percentage widths first. Unspecified
    /// columns share the available space in proportion to their average cell
    /// width. A wide unbreakable word may displace even a specified column.
    pub(super) fn resolve(&mut self, width: u32) {
        let tracks = &self.columns;
        let autos = tracks
            .iter()
            .filter(|c| c.fixed == 0 && c.percent == 0)
            .count() as u32;
        let total_pct = tracks.iter().map(|c| c.percent).sum::<u32>();
        let total_fixed = tracks
            .iter()
            .filter(|c| c.percent == 0)
            .map(|c| c.fixed)
            .sum::<u32>();
        let scale_fixed = total_pct + 100 * total_fixed / width + 5 * autos > 100;
        let percents: Vec<_> = tracks
            .iter()
            .map(|c| {
                if c.percent > 0 {
                    c.percent
                } else if scale_fixed {
                    100 * c.fixed / width
                } else {
                    0
                }
            })
            .collect();
        let total = percents.iter().sum::<u32>();
        let limit = 100 - 3 * autos;
        let mut sizes: Vec<_> = tracks
            .iter()
            .zip(percents)
            .map(|(c, mut p)| {
                if total > limit && total > 0 {
                    p = p * limit / total;
                }
                if p > 0 {
                    width * p / 100
                } else if !scale_fixed {
                    c.fixed
                } else {
                    0
                }
            })
            .collect();
        let remaining = width.saturating_sub(sizes.iter().sum());
        let mut sum_max = 0u64;
        let mut sum_weight = 0u64;
        for (c, &size) in tracks.iter().zip(&sizes) {
            if size == 0 {
                sum_max += u64::from(c.max);
                sum_weight += c.sum / u64::from(c.count.max(1));
            }
        }
        for (c, size) in tracks.iter().zip(&mut sizes) {
            if *size == 0 {
                *size = if sum_max <= u64::from(remaining) {
                    c.max
                } else if sum_weight > 0 {
                    ((c.sum / u64::from(c.count.max(1))) * u64::from(remaining) / sum_weight) as u32
                } else {
                    0
                };
            }
            *size = (*size).max(c.min);
        }
        let total = sizes.iter().map(|&size| u64::from(size)).sum::<u64>();
        if total > u64::from(width) {
            for size in &mut sizes {
                *size = (u64::from(*size) * u64::from(width) / total) as u32;
            }
        }
        let fit_min = tracks.iter().map(|c| u64::from(c.min)).sum::<u64>() <= u64::from(width);
        let mut eligible = vec![false; sizes.len()];
        for (i, (c, size)) in tracks.iter().zip(&mut sizes).enumerate() {
            let auto = c.percent == 0 && c.fixed == 0;
            if auto && *size > c.max {
                *size = c.max;
            } else if fit_min && *size < c.min {
                *size = c.min;
            } else if auto && c.min > 0 {
                eligible[i] = true;
            }
        }
        if !eligible.iter().any(|e| *e) {
            for (idx, c) in tracks.iter().enumerate() {
                eligible[idx] = c.count > 0;
            }
        }
        // When preferred widths exceed the available width, take the deficit
        // only from columns with spare space above their unbreakable minimum.
        // Repeat if a narrow column hits its minimum before its share is spent.
        if fit_min {
            let mut excess = sizes.iter().sum::<u32>().saturating_sub(width);
            while excess > 0 {
                let available = tracks
                    .iter()
                    .zip(&sizes)
                    .filter(|(c, size)| **size > c.min.max(1))
                    .count() as u32;
                if available == 0 {
                    break;
                }
                let share = excess.div_ceil(available);
                for (c, size) in tracks.iter().zip(&mut sizes) {
                    let take = size.saturating_sub(c.min.max(1)).min(share).min(excess);
                    *size -= take;
                    excess -= take;
                }
            }
        }
        let mut delta = i64::from(width) - sizes.iter().map(|&n| i64::from(n)).sum::<i64>();
        let mut n = eligible.iter().filter(|&&e| e).count() as i64;
        for (size, eligible) in sizes.iter_mut().zip(eligible) {
            if eligible {
                let adjustment = (delta / n + (delta % n).signum()).max(1 - i64::from(*size));
                *size = (i64::from(*size) + adjustment) as u32;
                delta -= adjustment;
                n -= 1;
            }
        }
        self.edges.clear();
        self.edges.push(0);
        let mut x = 0;
        let columns = sizes.len();
        for (i, w) in sizes.into_iter().enumerate() {
            // Keep every column selectable even if the source gives one of them
            // an extreme width. The layout caller already verifies width >= columns.
            x = (x + w).clamp(x + 1, width - (columns - i - 1) as u32);
            self.edges.push(x);
        }
        *self.edges.last_mut().unwrap() = width;
    }
    pub(super) fn bounds(&self, cell: Cell, width: u32, gutter: u32) -> Option<(u32, u32)> {
        if self.edges.len() != usize::from(cell.columns) + 1 || self.edges.last() != Some(&width) {
            return None;
        }
        let index = usize::from(cell.column);
        let (l, r) = (
            self.edges[index],
            self.edges[index + usize::from(cell.span)],
        );
        let left = if cell.rtl { width - r } else { l };
        let inset = gutter.min((r - l - 1) / 2);
        Some((left + inset, r - l - 2 * inset))
    }
}

fn element_depth(source: &Source, element: usize) -> usize {
    let mut depth = 0;
    let mut parent = source
        .elements
        .get(element)
        .and_then(|element| element.parent);
    while let Some(index) = parent {
        depth += 1;
        parent = source
            .elements
            .get(index)
            .and_then(|element| element.parent);
    }
    depth
}

fn nested_css_parent(
    source: &Source,
    flow: &crate::table_layout::TableFlow<'_>,
    child_root: usize,
) -> Option<(usize, usize, Cell)> {
    let (owner, cell) = flow.parent_cell_for_table(source, TableKey::Css(child_root))?;
    match cell.table {
        TableKey::Css(parent_root) if parent_root != child_root => Some((parent_root, owner, cell)),
        _ => None,
    }
}

fn css_root_intrinsic_range(
    min: u32,
    max: u32,
    root: &Style,
    available: u32,
    settings: Settings,
    columns: u32,
) -> (u32, u32) {
    use crate::book_style::{BoxMargin, ImageLength, borders::Pattern};

    let border = root.borders.as_ref().map_or(0, |edges| {
        [edges[1], edges[3]]
            .into_iter()
            .filter(|edge| !matches!(edge.pattern, Pattern::None | Pattern::Hidden))
            .fold(0u32, |sum, edge| {
                sum.saturating_add(
                        edge.width.box_pixels_with_settings(0, &settings).max(0.0) as u32
                    )
            })
    });
    let spacing = if root.border_collapse {
        0
    } else {
        (root.border_spacing[0]
            .box_pixels_with_settings(available, &settings)
            .max(0.0) as u32)
            .saturating_mul(columns.saturating_add(1))
    };
    // For an auto-sized nested table, root padding and percentage margins are
    // based on the containing cell's width. Solve them together as a bounded
    // intrinsic contribution instead of resolving the percentage against the
    // full reading viewport. Collapsed-border tables ignore table-owned
    // padding, as the painter does.
    let mut fixed = border.saturating_add(spacing);
    let mut percentage = 0.0_f32;
    let mut percentage_terms = 0u32;
    if !root.border_collapse {
        for edge in root.padding {
            match edge {
                crate::book_style::CssLength::Fraction(ratio) if ratio > 0.0 => {
                    percentage += (ratio * 25_600.0).round() / 25_600.0;
                    percentage_terms += 1;
                }
                _ => {
                    fixed = fixed
                        .saturating_add(edge.box_pixels_with_settings(0, &settings).max(0.0) as u32)
                }
            }
        }
    }
    for margin in root.horizontal_margin {
        let BoxMargin::Length(length) = margin else {
            continue;
        };
        match length {
            crate::book_style::CssLength::Fraction(ratio) if ratio > 0.0 => {
                percentage += (ratio * 25_600.0).round() / 25_600.0;
                percentage_terms += 1;
            }
            _ => {
                fixed = fixed.saturating_add(
                    length
                        .box_pixels_with_settings(available, &settings)
                        .max(0.0) as u32,
                )
            }
        }
    }
    let with_root_box = |content: u32| {
        let width = content.saturating_add(fixed);
        if percentage > 0.0 && percentage < 1.0 {
            width
                .saturating_add(
                    (width as f64 * f64::from(percentage) / (1.0 - f64::from(percentage))) as u32,
                )
                .saturating_add(percentage_terms)
        } else {
            width
        }
    };
    let content_min = min;
    let content_max = max.max(content_min);
    let mut min = with_root_box(content_min);
    let mut max = with_root_box(content_max).max(min);

    if let Some(hint) = root.image_width
        && !matches!(
            hint,
            ImageLength::Auto | ImageLength::Fraction(_) | ImageLength::FitContent
        )
        && let Some(declared) = hint.pixels(available, root.font_pixels(settings))
        && declared.is_finite()
        && declared > 0.0
    {
        let declared = declared.ceil().min(u32::MAX as f32) as u32;
        min = min.max(declared);
        max = max.max(declared);
    }
    (min, max.max(min))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn column(min: u32, max: u32, percent: u32, fixed: u32) -> Column {
        Column {
            min,
            max,
            sum: u64::from(max),
            count: 1,
            percent,
            fixed,
        }
    }

    #[test]
    fn automatic_columns_use_content_and_honor_an_unbreakable_neighbor() {
        let mut table = TableWidths {
            columns: vec![column(25, 50, 0, 0), column(40, 220, 0, 0)],
            edges: vec![],
            has_nowrap: false,
        };
        table.resolve(200);
        assert_eq!(&table.edges, [0, 38, 200].as_slice());
        table.columns[0].percent = 50;
        table.columns[1].percent = 50;
        table.columns[1].min = 125;
        table.resolve(200);
        assert_eq!(&table.edges, [0, 75, 200].as_slice());
    }

    #[test]
    fn inline_track_widths_preserve_resolved_columns_when_bounded() {
        let table = TableWidths {
            columns: vec![column(20, 40, 0, 0), column(50, 80, 0, 0)],
            edges: vec![0, 37, 100],
            has_nowrap: false,
        };
        let (columns, widths) = table.inline_track_widths().unwrap();
        assert_eq!(columns, 2);
        assert_eq!(&widths[..columns], &[37, 63]);
        assert!(widths[columns..].iter().all(|&width| width == 0));
    }

    #[test]
    fn inline_track_widths_support_the_shared_limit_and_reject_overflow() {
        for count in [9_usize, 16, 17, crate::table_layout::MAX_COLUMNS] {
            let table = TableWidths {
                columns: (0..count).map(|_| column(1, 1, 0, 0)).collect(),
                edges: (0..=count as u32).collect(),
                has_nowrap: false,
            };
            let (columns, widths) = table.inline_track_widths().unwrap();
            assert_eq!(columns, count);
            assert!(widths[..columns].iter().all(|&width| width == 1));
        }
        let overflow = crate::table_layout::MAX_COLUMNS + 1;
        let table = TableWidths {
            columns: (0..overflow).map(|_| column(1, 1, 0, 0)).collect(),
            edges: (0..=overflow as u32).collect(),
            has_nowrap: false,
        };
        assert_eq!(table.inline_track_widths(), None);
    }

    #[test]
    fn constrained_fixed_and_automatic_columns_preserve_the_readable_width() {
        let mut table = TableWidths {
            columns: vec![
                column(20, 90, 0, 730),
                column(10, 80, 67, 0),
                column(25, 140, 0, 0),
            ],
            edges: vec![],
            has_nowrap: false,
        };
        for width in [81, 270, 840, 1264] {
            table.resolve(width);
            assert_eq!(table.edges[0], 0);
            assert_eq!(table.edges.last(), Some(&width));
            assert!(table.edges.windows(2).all(|pair| pair[1] > pair[0]));
        }
    }

    #[test]
    fn percentage_cell_padding_is_measured_against_its_own_outer_width() {
        let style = Style {
            padding: [
                crate::book_style::CssLength::Fraction(0.1),
                crate::book_style::CssLength::Fraction(0.1),
            ],
            ..Default::default()
        };
        assert_eq!(intrinsic_width(100, &style, Settings::default()), 127);
        assert_eq!(intrinsic_width(200, &style, Settings::default()), 252);
    }

    #[test]
    fn nested_separate_table_padding_is_applied_once_to_each_intrinsic_bound() {
        let style = Style {
            padding: [
                crate::book_style::CssLength::Fraction(0.25),
                crate::book_style::CssLength::Fraction(0.25),
            ],
            border_spacing: [crate::book_style::CssLength::Pixels(0.0); 2],
            ..Default::default()
        };
        assert_eq!(
            css_root_intrinsic_range(20, 20, &style, 600, Settings::default(), 1),
            (42, 42)
        );
    }

    #[test]
    fn collapsed_nested_table_padding_does_not_increase_its_intrinsic_width() {
        let style = Style {
            border_collapse: true,
            padding: [
                crate::book_style::CssLength::Pixels(40.0),
                crate::book_style::CssLength::Pixels(60.0),
            ],
            ..Default::default()
        };
        assert_eq!(
            css_root_intrinsic_range(20, 30, &style, 600, Settings::default(), 1),
            (20, 30)
        );
    }

    #[test]
    fn nested_table_padding_and_percentage_margins_use_the_parent_cell_width() {
        let style = Style {
            padding: [
                crate::book_style::CssLength::Fraction(0.25),
                crate::book_style::CssLength::Fraction(0.25),
            ],
            border_spacing: [crate::book_style::CssLength::Pixels(0.0); 2],
            horizontal_margin: [
                crate::book_style::BoxMargin::Length(crate::book_style::CssLength::Fraction(0.1)),
                crate::book_style::BoxMargin::Length(crate::book_style::CssLength::Fraction(0.1)),
            ],
            ..Default::default()
        };
        assert_eq!(
            css_root_intrinsic_range(20, 20, &style, 600, Settings::default(), 1),
            (70, 70)
        );
    }

    #[test]
    fn explicitly_sized_image_only_blocks_have_a_bounded_track_width() {
        let source = Source::parse(
            "<html><body><p><img src='plate.png' width='72' height='48'/></p></body></html>",
        )
        .unwrap();
        let block = source
            .blocks
            .iter()
            .find(|block| !block.images.is_empty())
            .unwrap();
        assert!(block.text.is_empty());
        let mut styles = vec![Style::default(); source.elements.len()];
        styles[block.images[0].element].display = crate::book_style::flow::Display::Inline;

        assert!(simple_sized_image_block(block, &styles));
        assert_eq!(
            image_only_block_width(block, &styles, 600, Settings::default()),
            Some(72)
        );
    }

    #[test]
    fn trailing_inline_image_whitespace_affects_maximum_but_not_minimum_width() {
        let markup = concat!(
            "<html><body><p>before",
            "<img src='plate.png' width='72' height='48'/> after</p></body></html>"
        );
        let source = Source::parse(markup).unwrap();
        let block = source
            .blocks
            .iter()
            .find(|block| !block.images.is_empty())
            .unwrap();
        let mut styles = vec![Style::default(); source.elements.len()];
        styles[block.images[0].element].display = crate::book_style::flow::Display::Inline;
        assert!(!block.text.is_empty());
        assert!(block.images[0].space_after);

        let settings = Settings {
            render_dpi: 96,
            ..Settings::default()
        };
        let (minimum, maximum) =
            table_image_widths(block, &styles, 600, settings).expect("bounded inline image");
        let gap = (settings.font_size * 0.25).ceil().max(0.0) as u32;
        assert_eq!(minimum, 72);
        assert_eq!(maximum, 72 + gap);
    }
}
