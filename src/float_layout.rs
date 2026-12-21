//! Source-owned float footprints for the opt-in horizontal Parley provider.
pub(crate) mod tables;

use crate::{
    BlockMarginMode, FloatMode, Settings,
    book_style::{BoxMargin, BoxSizing, CssLength, ImageLength, Style, WritingMode, flow::Display},
    source::Source,
    table_borders::Stroke,
};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use std::collections::HashMap;

const MAX_NATURAL_FLOAT_PROBES: usize = 32;
const MAX_NATURAL_FLOAT_BYTES: usize = 4 * 1024 * 1024;
const MAX_FLOAT_CONTENT_BLOCKS: usize = 64;
const MAX_FLOAT_CONTENT_BYTES: usize = 32 * 1024;
pub(crate) const MAX_FLOAT_CONTENT_IMAGES: usize = 64;
pub(crate) const MAX_FLOAT_CONTENT_IMAGES_TOTAL: usize = 2_048;
pub(crate) const MAX_FLOAT_CONTENT_RUBY: usize = 256;
pub(crate) const MAX_FLOAT_CONTENT_RUBY_BYTES: usize = 64 * 1024;
// Keep decorated wrapper traversal bounded while admitting deeper publisher
// trees than the multi-block content limit requires.
const MAX_FLOAT_INNER_WRAPPERS: usize = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Side {
    Left = 0,
    Right = 1,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FloatSide {
    Left,
    Right,
    InlineStart,
    InlineEnd,
}

impl FloatSide {
    pub(crate) fn resolve(self, direction: parley::BaseDirection) -> Side {
        match (self, direction == parley::BaseDirection::Rtl) {
            (Self::Left, _) => Side::Left,
            (Self::Right, _) => Side::Right,
            (Self::InlineStart, false) | (Self::InlineEnd, true) => Side::Left,
            (Self::InlineStart, true) | (Self::InlineEnd, false) => Side::Right,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Clear(u8);

impl Clear {
    pub(crate) const BOTH: Self = Self(3);
    const INLINE_START: Self = Self(4);
    const INLINE_END: Self = Self(8);

    pub(crate) fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "none" | "initial" | "unset" => Self::default(),
            "left" => Self(1),
            "right" => Self(2),
            "both" => Self::BOTH,
            "inline-start" => Self::INLINE_START,
            "inline-end" => Self::INLINE_END,
            _ => return None,
        })
    }

    pub(crate) fn resolve(self, direction: parley::BaseDirection) -> Self {
        let mut physical = self.0 & Self::BOTH.0;
        let rtl = direction == parley::BaseDirection::Rtl;
        if self.0 & Self::INLINE_START.0 != 0 {
            physical |= if rtl { 2 } else { 1 };
        }
        if self.0 & Self::INLINE_END.0 != 0 {
            physical |= if rtl { 1 } else { 2 };
        }
        Self(physical)
    }

    fn applies(self, side: Side) -> bool {
        self.0 & (1 << side as usize) != 0
    }

    fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Spec {
    pub owner: usize,
    /// Source block that owns a nested image float. Top-level floats have no
    /// nested source block; `Some` lets the renderer place a child float at
    /// its paragraph anchor inside a composed multi-block float.
    pub source_block: Option<usize>,
    pub side: Side,
    /// Outer footprint used by float placement and following text.
    pub width: u32,
    /// Border-box width; the outer footprint also includes margins.
    pub box_width: u32,
    /// Content width used to shape the float's text and images.
    pub content_width: u32,
    pub edges: BoxEdges,
    /// Collapsed first/last child and plain-wrapper margins retained inside a
    /// multi-block text float.
    pub child_margin_before: f32,
    pub child_margin_after: f32,
    pub publisher_height: Option<f32>,
    /// Intrinsic source dimensions used when a nested float is recomposed.
    pub intrinsic_size: Option<(f32, f32)>,
    /// A percentage image height is resolvable only when its containing block
    /// has an explicit height. Keep that CSS basis separate from the viewport
    /// bounds used by the raster target.
    pub percentage_height: Option<u32>,
    pub gray: Option<u8>,
    /// First source-block index after the float's own content. Multi-block
    /// text/image floats use this to keep all child content in the float box.
    pub content_end: usize,
    scope_end: usize,
    /// A text float with no declared width (CSS shrink-to-fit, such as a chat
    /// bubble with only `max-width`). The planner admits it at its widest;
    /// layout narrows it to its text before placing it.
    pub shrink_to_fit: bool,
    /// The widest picture in a shrink-to-fit float: layout never narrows it
    /// below this.
    pub shrink_floor: u32,
    /// Width of the pictures that share the widest line with text, added to
    /// the measured text width when the float shrinks.
    pub shrink_inline_extra: u32,
}

impl Spec {
    /// The same float with its content no wider than `content`; the border
    /// box and outer footprint shrink by the same amount.
    pub(crate) fn narrowed(self, content: u32) -> Spec {
        let content = content.clamp(1, self.content_width);
        let delta = self.content_width - content;
        Spec {
            content_width: content,
            box_width: self.box_width - delta,
            width: self.width - delta,
            ..self
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct InnerWrapper {
    pub owner: usize,
    pub box_width: u32,
    pub content_width: u32,
    pub edges: BoxEdges,
    pub gray: Option<u8>,
    pub child_margin_before: f32,
    pub child_margin_after: f32,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct BoxEdges {
    /// Signed margin in top, right, bottom, left order. Auto margins resolve
    /// to zero for floats.
    pub margin: [i32; 4],
    /// Padding in top, right, bottom, left order.
    pub padding: [u32; 4],
    /// Borders in top, right, bottom, left order.
    pub borders: [Stroke; 4],
}

impl BoxEdges {
    pub(crate) fn inset(self, side: usize) -> u32 {
        self.padding[side].saturating_add(self.borders[side].width)
    }

    pub(crate) fn horizontal(self) -> u32 {
        self.inset(1).saturating_add(self.inset(3))
    }

    pub(crate) fn vertical(self) -> u32 {
        self.inset(0).saturating_add(self.inset(2))
    }

    pub(crate) fn horizontal_margins(self) -> i32 {
        self.margin[1].saturating_add(self.margin[3])
    }

    pub(crate) fn vertical_margins(self) -> i32 {
        self.margin[0].saturating_add(self.margin[2])
    }

    pub(crate) fn content_left(self, outer_left: u32) -> u32 {
        let position = i64::from(outer_left) + i64::from(self.margin[3]) + i64::from(self.inset(3));
        position.clamp(0, i64::from(u32::MAX)) as u32
    }

    pub(crate) fn content_left_signed(self, outer_left: i32) -> i32 {
        let position = i64::from(outer_left) + i64::from(self.margin[3]) + i64::from(self.inset(3));
        position.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
    }
}

pub(crate) fn fills(
    spec: Spec,
    left: u32,
    top: f32,
    bottom: f32,
) -> Vec<crate::vertical_padding::Fill> {
    fills_signed(spec, left.min(i32::MAX as u32) as i32, top, bottom)
}

pub(crate) fn fills_signed(
    spec: Spec,
    left: i32,
    top: f32,
    bottom: f32,
) -> Vec<crate::vertical_padding::Fill> {
    fills_for_box(
        spec.owner,
        spec.edges,
        spec.box_width,
        spec.gray,
        left,
        top,
        bottom,
    )
}

pub(crate) fn inner_wrapper_fills(
    wrapper: InnerWrapper,
    left: u32,
    top: f32,
    bottom: f32,
) -> Vec<crate::vertical_padding::Fill> {
    fills_for_box(
        wrapper.owner,
        wrapper.edges,
        wrapper.box_width,
        wrapper.gray,
        left.min(i32::MAX as u32) as i32,
        top,
        bottom,
    )
}

fn fills_for_box(
    owner: usize,
    edges: BoxEdges,
    box_width: u32,
    gray: Option<u8>,
    left: i32,
    top: f32,
    bottom: f32,
) -> Vec<crate::vertical_padding::Fill> {
    use crate::book_style::borders::Pattern;
    use crate::vertical_padding::Fill;

    let box_left = (i64::from(left) + i64::from(edges.margin[3]))
        .clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
    let right = (i64::from(left) + i64::from(edges.margin[3]) + i64::from(box_width))
        .clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
    let box_top = top + edges.margin[0] as f32;
    let box_bottom = (bottom - edges.margin[2] as f32).max(box_top);
    let mut fills = Vec::with_capacity(5);
    if let Some(gray) = gray {
        fills.push(Fill::rectangle_signed(
            owner,
            box_left..right,
            box_top,
            box_bottom,
            gray,
        ));
    }
    for (side, edge) in edges.borders.iter().copied().enumerate() {
        let Some((gray, alpha)) = edge.gray else {
            continue;
        };
        if edge.width == 0 || matches!(edge.pattern, Pattern::None | Pattern::Hidden) {
            continue;
        }
        let width = edge.width.min(box_width).min(i32::MAX as u32) as i32;
        let (columns, y0, y1, vertical) = match side {
            0 => (
                box_left..right,
                box_top,
                (box_top + edge.width as f32).min(box_bottom),
                false,
            ),
            1 => (
                right.saturating_sub(width)..right,
                box_top,
                box_bottom,
                true,
            ),
            2 => (
                box_left..right,
                (box_bottom - edge.width as f32).max(box_top),
                box_bottom,
                false,
            ),
            _ => (
                box_left..box_left.saturating_add(width).min(right),
                box_top,
                box_bottom,
                true,
            ),
        };
        if columns.start < columns.end && y0 < y1 {
            fills.push(Fill::patterned_rectangle_signed(
                owner,
                columns,
                y0,
                y1,
                gray,
                edge.pattern,
                alpha,
                vertical,
                side as u8,
            ));
        }
    }
    fills
}

pub(crate) struct Plan {
    pub floats: Vec<Option<Spec>>,
    /// Decorated wrappers shared by every source paragraph in a joined float,
    /// keyed by the float's first block. Kept separate from `Spec` so ordinary
    /// float records stay compact for large chapters.
    pub inner_wrappers: HashMap<usize, Vec<InnerWrapper>>,
    /// Leading floated raster images inside bounded text floats.
    pub nested_images: Vec<Vec<Spec>>,
    pub clears: Vec<Clear>,
    pub tables: tables::Candidates,
}

impl Plan {
    pub(crate) fn prepare(source: &Source, styles: &[Style], settings: Settings) -> Option<Self> {
        Self::prepare_with_natural_sizes(source, styles, settings, &HashMap::new())
    }

    pub(crate) fn prepare_for_book(
        book: &mut crate::Book,
        chapter_href: &str,
        source: &Source,
        styles: &[Style],
        settings: Settings,
    ) -> Option<Self> {
        if settings.float_mode == FloatMode::Ignore
            || !styles.iter().any(|style| style.float_side.is_some())
        {
            return None;
        }
        let natural_sizes =
            natural_standalone_image_sizes(book, chapter_href, source, styles, settings);
        Self::prepare_with_natural_sizes(source, styles, settings, &natural_sizes)
    }

    fn prepare_with_natural_sizes(
        source: &Source,
        styles: &[Style],
        settings: Settings,
        natural_sizes: &HashMap<usize, (f32, f32)>,
    ) -> Option<Self> {
        if settings.float_mode == FloatMode::Ignore
            || !styles.iter().any(|style| style.float_side.is_some())
        {
            return None;
        }
        let mut spans = vec![None; source.elements.len()];
        for (index, block) in source.blocks.iter().enumerate() {
            if !styles[block.element].flow.suppressed {
                let (first, last) = spans[block.element].get_or_insert((index, index));
                *last = index;
                debug_assert!(*first <= *last);
            }
        }
        for (index, node) in source.elements.iter().enumerate().rev() {
            if let (Some((first, last)), Some(parent)) = (spans[index], node.parent) {
                let span = spans[parent].get_or_insert((first, last));
                span.0 = span.0.min(first);
                span.1 = span.1.max(last);
            }
        }

        let width = settings.text_width();
        // Keep tall floats in the pagination flow; only reject heights beyond
        // the chapter safety bound, not merely because they exceed one page.
        let float_limit = settings.chapter_height_limit();
        let tables = tables::Candidates::new(source, styles, &spans);
        let mut floats = vec![None; source.blocks.len()];
        let mut nested_images = vec![Vec::new(); source.blocks.len()];
        let mut inner_wrapper_map = HashMap::new();
        let mut clears = vec![Clear::default(); source.blocks.len()];
        for (owner, ((node, style), span)) in
            source.elements.iter().zip(styles).zip(&spans).enumerate()
        {
            let Some((first, last)) = *span else { continue };
            let plain_item = floated_plain_list_item(style);
            if node.selector_only
                || node.anonymous
                || !matches!(style.display, Display::Block | Display::Table) && !plain_item
            {
                continue;
            }
            let direction = node
                .parent
                .map_or(style.direction, |parent| styles[parent].direction);
            clears[first].0 |= style.clear.resolve(direction).0;
            if style.display != Display::Block && !plain_item {
                continue;
            }
            let Some(parent) = node.parent else { continue };
            let Some(side) = style
                .float_side
                .map(|side| side.resolve(styles[parent].direction))
            else {
                continue;
            };
            let block = &source.blocks[first];
            let font = settings.styled_font(style.size_scale);
            let percentage_height =
                definite_image_percentage_height(source, styles, owner, width, settings);
            let Some(edges) = float_box_edges_with_settings(style, width, settings) else {
                continue;
            };
            // A text-only float with no width shrinks to fit its text, as in
            // CSS and CREngine: admit it at its max-width (or the column).
            // Pictures alone on their lines shrink it to the widest picture.
            let auto_width = matches!(
                style.image_width,
                None | Some(ImageLength::Auto | ImageLength::FitContent)
            );
            let pictures = auto_width
                .then(|| {
                    float_picture_floor(
                        source,
                        styles,
                        &source.blocks[first..=last],
                        natural_sizes,
                        settings,
                    )
                })
                .flatten();
            let picture_floor = pictures.map(|(floor, _)| floor);
            let inline_extra = pictures.map_or(0.0, |(_, extra)| extra);
            let shrink_cap = (picture_floor.is_some()
                && source.blocks[first..=last]
                    .iter()
                    .all(|block| block.ruby.is_empty()))
            .then(|| width as f32 - edges.horizontal() as f32 - edges.horizontal_margins() as f32)
            .filter(|cap| *cap >= font * 2.0);
            let picture_floor = picture_floor
                .filter(|_| shrink_cap.is_some())
                .unwrap_or(0.0);
            let pictures_only = picture_floor > 0.0
                && source.blocks[first..=last]
                    .iter()
                    .all(|block| block.text.is_empty());
            let Some((mut content_width, mut box_width, mut float_width)) =
                float_dimensions(style, width, font, edges, shrink_cap, None, None)
            else {
                continue;
            };
            if pictures_only {
                // Only pictures: the float is as wide as the widest one plus
                // any decorated wrapper around it.
                let wrappers = common_float_wrappers(
                    source,
                    styles,
                    owner,
                    first,
                    last,
                    content_width,
                    settings,
                );
                let inner = wrappers
                    .as_ref()
                    .and_then(|wrappers| wrappers.last())
                    .map_or(content_width, |wrapper| wrapper.content_width);
                let mut target = picture_floor + content_width.saturating_sub(inner) as f32;
                if style.box_sizing == BoxSizing::BorderBox {
                    target += edges.horizontal() as f32;
                }
                let Some(dimensions) = float_dimensions(
                    style,
                    width,
                    font,
                    edges,
                    Some(target.ceil().min(box_width as f32)),
                    None,
                    None,
                ) else {
                    continue;
                };
                (content_width, box_width, float_width) = dimensions;
            }
            if (content_width as f32) < font * 2.0 {
                continue;
            }
            let outer_content_width = content_width;
            let image_only_children = block.text.is_empty()
                && !block.images.is_empty()
                && block.images.iter().all(|image| {
                    let image_node = &source.elements[image.element];
                    let image_style = &styles[image.element];
                    supported_float_graphic(image_node, image)
                        && image_node.parent == Some(block.element)
                        && !image_style.flow.suppressed
                        && (image_style.float_side.is_none()
                            || simple_nested_image_candidate(
                                source,
                                styles,
                                image,
                                block,
                                outer_content_width,
                                settings,
                                natural_sizes.get(&image.element).copied(),
                            ))
                        && simple_box(image_style, outer_content_width, settings)
                });
            let common_wrappers = common_float_wrappers(
                source,
                styles,
                owner,
                first,
                last,
                outer_content_width,
                settings,
            );
            let joined_content_width = common_wrappers
                .as_ref()
                .and_then(|wrappers| wrappers.last())
                .map_or(outer_content_width, |wrapper| wrapper.content_width);
            let composed_float_contents = (first < last
                || common_wrappers
                    .as_ref()
                    .is_some_and(|wrappers| !wrappers.is_empty()))
                && simple_float_contents(
                    source,
                    styles,
                    owner,
                    first,
                    last,
                    joined_content_width,
                    settings,
                    natural_sizes,
                    settings.block_margins,
                    (settings.text_height() as f32).max(1.0),
                    common_wrappers.as_deref(),
                );
            let mut inner_wrappers = composed_float_contents.then_some(common_wrappers).flatten();
            let content_width = if composed_float_contents {
                joined_content_width
            } else {
                outer_content_width
            };
            let simple_child_box = block.element == owner
                || inner_wrappers
                    .as_ref()
                    .is_some_and(|wrappers| wrappers.iter().any(|w| w.owner == block.element))
                || if composed_float_contents {
                    simple_float_child_box(
                        &styles[block.element],
                        content_width,
                        settings,
                        settings.block_margins,
                        (settings.text_height() as f32).max(1.0),
                    )
                } else {
                    simple_box(&styles[block.element], content_width, settings)
                };
            if (first != last && !composed_float_contents)
                || block.table_cell.is_some()
                || block.list_item.is_some_and(|item| !(plain_item && item.element == owner))
                    && !composed_float_contents
                || (block.text.is_empty() && !image_only_children && !composed_float_contents)
                || (first == last && block.text.len() > 512)
                || block
                    .images
                    .iter()
                    .filter(|image| !styles[image.element].flow.suppressed)
                    .any(|image| {
                        let image_style = &styles[image.element];
                        let nested_float = image_style.float_side.is_some()
                            && simple_nested_image_candidate(
                                source,
                                styles,
                                image,
                                block,
                                content_width,
                                settings,
                                natural_sizes.get(&image.element).copied(),
                            );
                        !supported_float_graphic(&source.elements[image.element], image)
                            || image_style.float_side.is_some() && !nested_float
                            || !nested_float && !simple_box(image_style, content_width, settings)
                    })
                || !simple_float_ancestor_chain(
                    source,
                    styles,
                    block.element,
                    owner,
                    content_width,
                    settings,
                    settings.block_margins,
                    (settings.text_height() as f32).max(1.0),
                    composed_float_contents,
                    false,
                    inner_wrappers.as_deref(),
                )
                || block.element != owner && styles[block.element].float_side.is_some()
                || !simple_child_box
            {
                continue;
            }
            let publisher_height = match (settings.float_mode, style.image_height) {
                (FloatMode::PublisherHeight, Some(ImageLength::Fraction(_)))
                    if percentage_height.is_none() =>
                {
                    None
                }
                (FloatMode::PublisherHeight, Some(height)) => height
                    .pixels(percentage_height.unwrap_or(0), font)
                    .map(|height| {
                        if style.box_sizing == BoxSizing::BorderBox {
                            (height - edges.vertical() as f32).max(0.0)
                        } else {
                            height
                        }
                    }),
                _ => None,
            };
            if publisher_height.is_some_and(|height| {
                let max_content_height = (float_limit
                    - edges.vertical() as f32
                    - edges.vertical_margins().max(0) as f32)
                    .max(0.0);
                !(0.0..=max_content_height).contains(&height)
            }) {
                continue;
            }
            let (mut child_margin_before, mut child_margin_after) = if composed_float_contents {
                let Some(first_visible) = (first..=last)
                    .find(|&index| !styles[source.blocks[index].element].flow.suppressed)
                else {
                    continue;
                };
                let Some(last_visible) = (first..=last)
                    .rev()
                    .find(|&index| !styles[source.blocks[index].element].flow.suppressed)
                else {
                    continue;
                };
                let margin_limit = (settings.text_height() as f32).max(1.0);
                if let Some(wrappers) = inner_wrappers.as_mut() {
                    for index in 0..wrappers.len() {
                        let wrapper = wrappers[index];
                        let (first_child, last_child) = if let Some(child) = wrappers.get(index + 1)
                        {
                            (child.owner, child.owner)
                        } else {
                            (
                                source.blocks[first_visible].element,
                                source.blocks[last_visible].element,
                            )
                        };
                        wrappers[index].child_margin_before = float_child_edge_margin(
                            source,
                            styles,
                            first_child,
                            wrapper.owner,
                            0,
                            wrapper.content_width,
                            settings,
                            settings.block_margins,
                            margin_limit,
                        );
                        wrappers[index].child_margin_after = float_child_edge_margin(
                            source,
                            styles,
                            last_child,
                            wrapper.owner,
                            1,
                            wrapper.content_width,
                            settings,
                            settings.block_margins,
                            margin_limit,
                        );
                    }
                    let outer = wrappers[0];
                    let mut outer_before = float_child_edge_margin(
                        source,
                        styles,
                        outer.owner,
                        owner,
                        0,
                        outer_content_width,
                        settings,
                        settings.block_margins,
                        margin_limit,
                    );
                    let mut outer_after = float_child_edge_margin(
                        source,
                        styles,
                        outer.owner,
                        owner,
                        1,
                        outer_content_width,
                        settings,
                        settings.block_margins,
                        margin_limit,
                    );
                    if matches!(
                        settings.block_margins,
                        BlockMarginMode::Collapse | BlockMarginMode::CollapseNegative
                    ) {
                        // Parent/first-child and last-child/parent margins
                        // collapse through undecorated wrappers. Move the
                        // combined edge to the outer slot so the renderer does
                        // not add each side of the same collapsed boundary.
                        for index in (0..wrappers.len()).rev() {
                            if wrappers[index].edges.inset(0) == 0 {
                                let child = wrappers[index].child_margin_before;
                                if index == 0 {
                                    outer_before = collapse_float_margins(
                                        outer_before,
                                        child,
                                        settings.block_margins,
                                    );
                                } else {
                                    let parent = wrappers[index - 1].child_margin_before;
                                    wrappers[index - 1].child_margin_before =
                                        collapse_float_margins(
                                            parent,
                                            child,
                                            settings.block_margins,
                                        );
                                }
                                wrappers[index].child_margin_before = 0.0;
                            }
                            if wrappers[index].edges.inset(2) == 0 {
                                let child = wrappers[index].child_margin_after;
                                if index == 0 {
                                    outer_after = collapse_float_margins(
                                        outer_after,
                                        child,
                                        settings.block_margins,
                                    );
                                } else {
                                    let parent = wrappers[index - 1].child_margin_after;
                                    wrappers[index - 1].child_margin_after = collapse_float_margins(
                                        parent,
                                        child,
                                        settings.block_margins,
                                    );
                                }
                                wrappers[index].child_margin_after = 0.0;
                            }
                        }
                    }
                    (outer_before, outer_after)
                } else {
                    (
                        float_child_edge_margin(
                            source,
                            styles,
                            source.blocks[first_visible].element,
                            owner,
                            0,
                            content_width,
                            settings,
                            settings.block_margins,
                            margin_limit,
                        ),
                        float_child_edge_margin(
                            source,
                            styles,
                            source.blocks[last_visible].element,
                            owner,
                            1,
                            content_width,
                            settings,
                            settings.block_margins,
                            margin_limit,
                        ),
                    )
                }
            } else {
                (0.0, 0.0)
            };
            let mut floated_images = Vec::new();
            for source_block in first..=last {
                let child = &source.blocks[source_block];
                for image in &child.images {
                    if !styles[image.element].flow.suppressed
                        && styles[image.element].float_side.is_some()
                    {
                        floated_images.push((source_block, child, image));
                    }
                }
            }
            if floated_images.len() > MAX_FLOAT_CONTENT_IMAGES
                || !floated_images.is_empty() && first != last && !composed_float_contents
            {
                continue;
            }
            let Some(nested) = floated_images
                .into_iter()
                .map(|(source_block, block, image)| {
                    nested_image_spec(
                        source,
                        styles,
                        image,
                        block,
                        content_width,
                        settings,
                        last,
                        natural_sizes.get(&image.element).copied(),
                        source_block,
                    )
                })
                .collect::<Option<Vec<_>>>()
            else {
                continue;
            };
            floats[first] = Some(Spec {
                owner,
                source_block: None,
                side,
                width: float_width,
                box_width,
                content_width,
                edges,
                child_margin_before,
                child_margin_after,
                publisher_height: publisher_height.map(f32::floor),
                intrinsic_size: None,
                percentage_height: None,
                gray: style.flow.painted.then_some(style.background).flatten(),
                content_end: last + 1,
                scope_end: spans[parent].map_or(last, |span| span.1),
                // Inner decorated wrappers (a framed box of text) shrink with
                // the float; layout narrows them by the same amount.
                shrink_to_fit: shrink_cap.is_some() && !pictures_only,
                shrink_floor: picture_floor.ceil() as u32,
                shrink_inline_extra: inline_extra.ceil() as u32,
            });
            if let Some(wrappers) = inner_wrappers {
                inner_wrapper_map.insert(first, wrappers);
            }
            nested_images[first] = nested;
        }
        // A standalone floated image has no text block of its own in Source:
        // it is attached to its containing paragraph. Give the image's CSS
        // box the same bounded contour path as a text float, while leaving
        // mixed text/image blocks on the ordinary inline-image path.
        for (block_index, block) in source.blocks.iter().enumerate() {
            if !block.text.is_empty()
                || block.images.len() != 1
                || !block.ruby.is_empty()
                || block.table_cell.is_some()
                || block.list_item.is_some()
                || !styles[block.element].flow.painted
            {
                continue;
            }
            let Some((first, last)) = spans[block.element] else {
                continue;
            };
            if first != block_index || first != last {
                continue;
            }
            let image = &block.images[0];
            let owner = image.element;
            let node = &source.elements[owner];
            let style = &styles[owner];
            let Some(parent) = source.elements[block.element].parent else {
                continue;
            };
            let Some(side) = style
                .float_side
                .map(|side| side.resolve(styles[block.element].direction))
            else {
                continue;
            };
            let font = settings.styled_font(style.size_scale);
            let Some(edges) = float_box_edges_with_settings(style, width, settings) else {
                continue;
            };
            if !supported_float_graphic(node, image)
                || style.flow.suppressed
                || floats[first].is_some()
                || !simple_box(&styles[block.element], width, settings)
            {
                continue;
            }
            let natural_size = natural_sizes.get(&owner).copied();
            let percentage_height =
                definite_image_percentage_height(source, styles, owner, width, settings);
            if !simple_float_image_width_constraints(style, image, natural_size, percentage_height)
            {
                continue;
            }
            let shared_target_width =
                if image_has_height_constraint(style, Some(image), percentage_height) {
                    simple_shared_image_target_width(
                        image,
                        style,
                        width,
                        settings,
                        natural_size,
                        percentage_height,
                    )
                } else {
                    None
                };
            if image_has_height_constraint(style, Some(image), percentage_height)
                && shared_target_width.is_none()
            {
                continue;
            }
            let image_metadata_width = image.width.map(|pixels| {
                let dpi_scale = if settings.render_dpi == 0 {
                    1.0
                } else {
                    f32::from(settings.render_dpi) / 96.0
                };
                pixels * dpi_scale
            });
            let Some((content_width, box_width, float_width)) = float_dimensions(
                style,
                width,
                font,
                edges,
                image_metadata_width.or_else(|| natural_size.map(|size| size.0)),
                image_min_width(style, width, settings, percentage_height),
                shared_target_width,
            ) else {
                continue;
            };
            if (content_width as f32) < font * 2.0 {
                continue;
            }
            let publisher_height = match (settings.float_mode, style.image_height) {
                (FloatMode::PublisherHeight, Some(ImageLength::Fraction(_))) => None,
                (FloatMode::PublisherHeight, Some(height)) => {
                    height.pixels(0, font).map(|height| {
                        if style.box_sizing == BoxSizing::BorderBox {
                            (height - edges.vertical() as f32).max(0.0)
                        } else {
                            height
                        }
                    })
                }
                _ => None,
            };
            if publisher_height.is_some_and(|height| {
                let max_content_height = (float_limit
                    - edges.vertical() as f32
                    - edges.vertical_margins().max(0) as f32)
                    .max(0.0);
                !(0.0..=max_content_height).contains(&height)
            }) {
                continue;
            }
            clears[first].0 |= style.clear.resolve(styles[block.element].direction).0;
            floats[first] = Some(Spec {
                owner,
                source_block: None,
                side,
                width: float_width,
                box_width,
                content_width,
                edges,
                child_margin_before: 0.0,
                child_margin_after: 0.0,
                publisher_height: publisher_height.map(f32::floor),
                intrinsic_size: natural_size,
                percentage_height,
                gray: style.flow.painted.then_some(style.background).flatten(),
                content_end: first + 1,
                // Keep the image float within the flow of its containing block.
                scope_end: spans[parent].map_or(last, |span| span.1),
                shrink_to_fit: false,
                shrink_floor: 0,
                shrink_inline_extra: 0,
            });
        }
        // A floated raster image inside a table cell belongs to that cell's
        // compact flow. Preserve it as a nested image spec so the table layout
        // can place it beside the host text and carry cell margin shifts with
        // the float. The ordinary block-float pass intentionally skips these
        // source blocks because a cell, rather than the document column, owns
        // their geometry.
        for (block_index, block) in source.blocks.iter().enumerate() {
            for image in &block.images {
                if styles[image.element].float_side.is_none()
                    || styles[image.element].flow.suppressed
                {
                    continue;
                }
                // Outside table cells, a floated picture inside a paragraph of
                // text floats within that paragraph's container, as in
                // CREngine (pictures floated beside running text are common).
                // An image-only block holding several floated pictures (a
                // left and a right picture side by side) uses the same path.
                let floated_pictures = block.text.is_empty()
                    && block.images.len() > 1
                    && block
                        .images
                        .iter()
                        .all(|image| styles[image.element].float_side.is_some());
                let paragraph_scope = || {
                    ((!block.text.is_empty() || floated_pictures)
                        && block.list_item.is_none()
                        && block.ruby.is_empty()
                        && floats[block_index].is_none())
                    .then(|| {
                        source.elements[block.element]
                            .parent
                            .and_then(|parent| spans[parent])
                            .map_or(block_index, |span| span.1)
                    })
                };
                let Some(scope_end) =
                    table_cell_scope_end(source, styles, &spans, block_index, block, image.element)
                        .or_else(paragraph_scope)
                else {
                    continue;
                };
                let spec = nested_image_spec(
                    source,
                    styles,
                    image,
                    block,
                    width,
                    settings,
                    scope_end,
                    natural_sizes.get(&image.element).copied(),
                    block_index,
                );
                if let Some(spec) = spec {
                    nested_images[block_index].push(spec);
                }
            }
        }
        (floats.iter().any(Option::is_some)
            || nested_images.iter().any(|images| !images.is_empty())
            || !tables.is_empty())
        .then_some(Self {
            floats,
            inner_wrappers: inner_wrapper_map,
            nested_images,
            clears,
            tables,
        })
    }
}

pub(crate) fn has_text_float_ancestor(source: &Source, styles: &[Style], block: usize) -> bool {
    let mut current = Some(block);
    while let Some(element) = current {
        let Some(style) = styles.get(element) else {
            return false;
        };
        if style.display == Display::Block && style.float_side.is_some() {
            return true;
        }
        current = source.elements.get(element).and_then(|node| node.parent);
    }
    false
}

/// The widest picture in a float with no width, for CSS shrink-to-fit: every
/// picture sits alone on its line (an image-only block), is not floated, and has
/// a known width (an absolute CSS width, its metadata width or its probed
/// natural width). `Some(0.0)` when the float holds no pictures; `None` when a
/// picture's width is unknown or it shares a line with text.
fn float_picture_floor(
    source: &Source,
    styles: &[Style],
    blocks: &[crate::source::Block],
    natural_sizes: &HashMap<usize, (f32, f32)>,
    settings: Settings,
) -> Option<(f32, f32)> {
    let width = settings.text_width();
    let dpi_scale = if settings.render_dpi == 0 {
        1.0
    } else {
        f32::from(settings.render_dpi) / 96.0
    };
    let mut floor = 0.0_f32;
    // Pictures sharing a line with text widen that line by their width.
    let mut inline_extra = 0.0_f32;
    for block in blocks {
        let mut line_pictures = 0.0_f32;
        for image in &block.images {
            let style = &styles[image.element];
            if style.flow.suppressed {
                continue;
            }
            if style.float_side.is_some()
                || image.mathml.is_some()
                || !supported_float_graphic(&source.elements[image.element], image)
                || image_has_height_constraint(style, Some(image), None)
            {
                return None;
            }
            let font = settings.styled_font(style.size_scale);
            let picture = match style.image_width {
                None | Some(ImageLength::Auto | ImageLength::FitContent) => image
                    .width
                    .map(|pixels| pixels * dpi_scale)
                    .or_else(|| natural_sizes.get(&image.element).map(|size| size.0))?,
                Some(ImageLength::Fraction(_)) => return None,
                Some(length) => length.pixels(width, font)?,
            };
            let edges = float_box_edges_with_settings(style, width, settings)?;
            let outer = picture + edges.horizontal() as f32 + edges.horizontal_margins() as f32;
            if !outer.is_finite() || outer <= 0.0 {
                return None;
            }
            floor = floor.max(outer);
            if !block.text.is_empty() {
                line_pictures += outer;
            }
        }
        inline_extra = inline_extra.max(line_pictures);
    }
    Some((floor, inline_extra))
}

pub(crate) fn has_table_cell_ancestor(source: &Source, styles: &[Style], element: usize) -> bool {
    let mut current = Some(element);
    let mut depth = 0;
    while let Some(element) = current {
        let Some(style) = styles.get(element) else {
            return false;
        };
        if style.display == Display::TableCell {
            return true;
        }
        depth += 1;
        if depth > MAX_FLOAT_INNER_WRAPPERS {
            return false;
        }
        current = source.elements.get(element).and_then(|node| node.parent);
    }
    false
}

fn table_cell_scope_end(
    source: &Source,
    styles: &[Style],
    spans: &[Option<(usize, usize)>],
    block_index: usize,
    block: &crate::source::Block,
    image_element: usize,
) -> Option<usize> {
    if let Some(cell) = block.table_cell {
        return source
            .blocks
            .iter()
            .enumerate()
            .filter_map(|(index, candidate)| (candidate.table_cell == Some(cell)).then_some(index))
            .max()
            .or(Some(block_index));
    }
    let mut current = Some(image_element);
    let mut depth = 0;
    while let Some(element) = current {
        if styles.get(element)?.display == Display::TableCell {
            // Inline tables can place a CSS cell inside a source block whose
            // owner is outside that cell. Such a cell has no block span of
            // its own; its float is composed with that source block instead.
            return Some(
                spans
                    .get(element)
                    .and_then(|span| span.as_ref())
                    .map_or(block_index, |span| span.1),
            );
        }
        depth += 1;
        if depth > MAX_FLOAT_INNER_WRAPPERS {
            return None;
        }
        current = source.elements.get(element)?.parent;
    }
    None
}

fn natural_standalone_image_sizes(
    book: &mut crate::Book,
    chapter_href: &str,
    source: &Source,
    styles: &[Style],
    settings: Settings,
) -> HashMap<usize, (f32, f32)> {
    let mut sizes = HashMap::new();
    let mut paths = HashMap::<String, Option<(f32, f32)>>::new();
    let mut probes = 0;
    let mut bytes_left = MAX_NATURAL_FLOAT_BYTES;
    let mut candidates = Vec::new();
    let width = settings.text_width();

    for block in &source.blocks {
        let standalone = block.text.is_empty()
            && block.images.len() == 1
            && block.ruby.is_empty()
            && block.table_cell.is_none()
            && block.list_item.is_none()
            && styles[block.element].flow.painted;
        if standalone {
            let image = &block.images[0];
            let style = &styles[image.element];
            if supported_float_graphic(&source.elements[image.element], image)
                && !style.flow.suppressed
                && style.float_side.is_some()
            {
                candidates.push(image);
            }
        }
        if block.text.is_empty()
            && block.ruby.is_empty()
            && block.table_cell.is_none()
            && block.list_item.is_none()
            && has_text_float_ancestor(source, styles, block.element)
        {
            // Pictures on their own lines in a float with no width: the float
            // shrinks to the widest one, so it needs their natural widths.
            candidates.extend(block.images.iter().filter(|image| {
                supported_float_graphic(&source.elements[image.element], image)
                    && !styles[image.element].flow.suppressed
                    && styles[image.element].float_side.is_none()
                    && image.mathml.is_none()
            }));
        } else if !block.text.is_empty()
            && block.ruby.is_empty()
            && block.list_item.is_none()
            && (block.table_cell.is_some()
                || block
                    .images
                    .iter()
                    .any(|image| has_table_cell_ancestor(source, styles, image.element))
                || has_text_float_ancestor(source, styles, block.element)
                // A picture floated inside an ordinary paragraph (an image
                // drop cap sized by its height) needs its natural size too.
                || block
                    .images
                    .iter()
                    .any(|image| styles[image.element].float_side.is_some()))
        {
            // A text float or table cell may contain explicitly positioned
            // image floats. Probe images at valid source positions when their
            // intervening inline or reclassified-block wrappers satisfy the
            // same bounded ancestry guard used by the float planner.
            candidates.extend(block.images.iter().filter(|image| {
                image.offset <= block.text.len()
                    && block.text.is_char_boundary(image.offset)
                    && nested_image_ancestry_supported(
                        source,
                        styles,
                        image,
                        block,
                        settings.text_width(),
                        settings,
                    )
                    && supported_float_graphic(&source.elements[image.element], image)
                    && !styles[image.element].flow.suppressed
                    // A picture beside text inside a float with no width also
                    // needs its natural size, so the float can shrink to it.
                    && (styles[image.element].float_side.is_some()
                        || has_text_float_ancestor(source, styles, image.element))
                    && image.mathml.is_none()
            }));
        }
    }

    for image in candidates {
        let image_style = &styles[image.element];
        let needs_intrinsic_width = image.width.is_none()
            && image_style
                .image_width
                .is_none_or(|width| matches!(width, ImageLength::Auto | ImageLength::FitContent));
        let percentage_height =
            definite_image_percentage_height(source, styles, image.element, width, settings);
        let needs_intrinsic_height =
            image_has_height_constraint(image_style, Some(image), percentage_height);
        if image_style.flow.suppressed
            || image_style.float_side.is_none()
                && !has_text_float_ancestor(source, styles, image.element)
            || image.mathml.is_some()
            || !needs_intrinsic_width && !needs_intrinsic_height
        {
            continue;
        }

        if let Some(svg) = &image.inline_svg {
            if probes == MAX_NATURAL_FLOAT_PROBES || bytes_left == 0 || svg.len() > bytes_left {
                break;
            }
            probes += 1;
            bytes_left = bytes_left.saturating_sub(svg.len());
            if let Ok((width, height)) = crate::svg_image::intrinsic_dimensions(svg.as_bytes()) {
                sizes.insert(image.element, (width as f32, height as f32));
            }
            continue;
        }

        if image.href.starts_with("data:") {
            if probes == MAX_NATURAL_FLOAT_PROBES || bytes_left == 0 {
                break;
            }
            probes += 1;
            let Some((natural_size, resource_bytes)) =
                natural_data_uri_size(&image.href, bytes_left)
            else {
                // Invalid data URIs still consumed parsing and decode work. Charge
                // their encoded size so many malformed candidates cannot each
                // consume the entire decoded-resource budget.
                bytes_left = bytes_left.saturating_sub(image.href.len());
                continue;
            };
            bytes_left = bytes_left.saturating_sub(resource_bytes);
            sizes.insert(image.element, natural_size);
            continue;
        }

        let Ok(path) = crate::Book::resolve(chapter_href, &image.href) else {
            continue;
        };
        let natural_size = if let Some(cached) = paths.get(&path) {
            *cached
        } else {
            if probes == MAX_NATURAL_FLOAT_PROBES || bytes_left == 0 {
                break;
            }
            probes += 1;
            let cap = bytes_left.min(crate::comic::MAX_IMAGE_BYTES as usize);
            let resolved = book.resource_limited(&path, cap).ok().and_then(|bytes| {
                bytes_left = bytes_left.saturating_sub(bytes.len());
                if crate::svg_image::is_package_svg(&path) {
                    crate::svg_image::intrinsic_dimensions(&bytes)
                        .ok()
                        .map(|(width, height)| (width as f32, height as f32))
                } else {
                    natural_package_raster_size(&bytes, &path)
                }
            });
            paths.insert(path, resolved);
            resolved
        };
        if let Some((width, height)) = natural_size.filter(|(width, height)| {
            width.is_finite() && *width > 0.0 && height.is_finite() && *height > 0.0
        }) {
            sizes.insert(image.element, (width, height));
        }
    }
    sizes
}

/// Natural widths, at the render DPI, of unsized pictures inside table cells,
/// so a table's width pass can count them as CREngine does (an icon or figure
/// in a cell widens its column). Bounded like the float probes; pictures sized
/// by a height or a CSS width are left to the existing paths.
pub(crate) fn natural_table_image_widths(
    book: &mut crate::Book,
    chapter_href: &str,
    source: &Source,
    styles: &[Style],
    settings: Settings,
) -> HashMap<usize, u32> {
    let mut widths = HashMap::new();
    let mut paths = HashMap::<String, Option<(f32, f32)>>::new();
    let mut probes = 0;
    let mut bytes_left = MAX_NATURAL_FLOAT_BYTES;
    let scale = if settings.render_dpi == 0 {
        1.0
    } else {
        f32::from(settings.render_dpi) / 96.0
    };
    for block in &source.blocks {
        for image in &block.images {
            let style = &styles[image.element];
            if style.flow.suppressed
                || style.float_side.is_some()
                || image.mathml.is_some()
                || image.inline_svg.is_some()
                || image.width.is_some()
                || image.href.starts_with("data:")
                || !matches!(
                    style.image_width,
                    None | Some(ImageLength::Auto | ImageLength::FitContent)
                )
                || style.image_height.is_some()
                || !(block.table_cell.is_some()
                    || has_table_cell_ancestor(source, styles, image.element))
            {
                continue;
            }
            let Ok(path) = crate::Book::resolve(chapter_href, &image.href) else {
                continue;
            };
            let natural = if let Some(cached) = paths.get(&path) {
                *cached
            } else {
                if probes == MAX_NATURAL_FLOAT_PROBES || bytes_left == 0 {
                    return widths;
                }
                probes += 1;
                let cap = bytes_left.min(crate::comic::MAX_IMAGE_BYTES as usize);
                let resolved = book.resource_limited(&path, cap).ok().and_then(|bytes| {
                    bytes_left = bytes_left.saturating_sub(bytes.len());
                    if crate::svg_image::is_package_svg(&path) {
                        crate::svg_image::intrinsic_dimensions(&bytes)
                            .ok()
                            .map(|(width, height)| (width as f32, height as f32))
                    } else {
                        natural_package_raster_size(&bytes, &path)
                    }
                });
                paths.insert(path, resolved);
                resolved
            };
            if let Some((width, _)) = natural.filter(|(width, height)| {
                width.is_finite() && *width > 0.0 && height.is_finite() && *height > 0.0
            }) {
                widths.insert(image.element, (width * scale).ceil() as u32);
            }
        }
    }
    widths
}

/// Decode only the bounded raster data-URI subset used to infer a floated
/// image's natural dimensions. The image decoder still validates dimensions and
/// format after this MIME/signature and byte-budget check.
fn natural_data_uri_size(href: &str, byte_limit: usize) -> Option<((f32, f32), usize)> {
    if href.starts_with("data:image/svg+xml") {
        let svg = crate::svg_image::svg_data_document(href).ok()?;
        if svg.len() > byte_limit {
            return None;
        }
        let (width, height) = crate::svg_image::intrinsic_dimensions(&svg).ok()?;
        return Some(((width as f32, height as f32), svg.len()));
    }

    let (media_type, bytes) = decode_natural_raster_data_uri(href, byte_limit)?;
    let name = natural_raster_data_uri_name(media_type).unwrap_or("image.bin");
    Some((natural_package_raster_size(&bytes, name)?, bytes.len()))
}

/// Use the same bounded dimension probes and format fallbacks as Reader's image
/// renderer so package illustrations and data-URI illustrations size floats alike.
fn natural_package_raster_size(bytes: &[u8], name: &str) -> Option<(f32, f32)> {
    if let Ok((width, height)) = crate::comic::bounded_raster_dimensions(bytes) {
        return Some((width as f32, height as f32));
    }
    let png = crate::comic::ImagePage::additional_raster_as_png(bytes, name).ok()??;
    crate::epub_raster_dimensions(&png)
        .ok()
        .map(|(width, height)| (width as f32, height as f32))
}

fn image_has_height_constraint(
    style: &Style,
    image: Option<&crate::source::EmbeddedImage>,
    percentage_height: Option<u32>,
) -> bool {
    image.is_some_and(|image| image.height.is_some())
        || style.image_height.is_some_and(|height| {
            !matches!(height, ImageLength::Auto)
                && (!matches!(height, ImageLength::Fraction(_)) || percentage_height.is_some())
        })
        || style.image_max_height.is_some_and(|height| {
            !matches!(height, ImageLength::Auto)
                && (!matches!(height, ImageLength::Fraction(_)) || percentage_height.is_some())
        })
        || style.min_height.is_some_and(|height| {
            !matches!(height, ImageLength::Auto)
                && (!matches!(height, ImageLength::Fraction(_)) || percentage_height.is_some())
        })
}

/// Return the definite content height used by percentage-sized image
/// descendants. CSS percentages cannot use the page height as a substitute
/// when the containing block's own height is auto.
pub(crate) fn definite_image_percentage_height(
    source: &Source,
    styles: &[Style],
    image: usize,
    width: u32,
    settings: Settings,
) -> Option<u32> {
    let container = source.elements.get(image)?.parent?;
    definite_container_content_height(source, styles, container, width, settings)
}

/// Return an explicit block's usable content height for percentage-sized
/// descendants. `container` is the element that establishes the containing
/// block, unlike `definite_image_percentage_height`, which starts at an image's
/// parent.
pub(crate) fn definite_container_content_height(
    source: &Source,
    styles: &[Style],
    container: usize,
    width: u32,
    settings: Settings,
) -> Option<u32> {
    definite_container_content_height_bounded(
        source,
        styles,
        container,
        width,
        settings,
        MAX_FLOAT_CONTENT_BLOCKS,
    )
}

fn definite_container_content_height_bounded(
    source: &Source,
    styles: &[Style],
    container: usize,
    width: u32,
    settings: Settings,
    remaining_depth: usize,
) -> Option<u32> {
    if remaining_depth == 0 {
        return None;
    }
    let mut current = Some(container);
    for _ in 0..remaining_depth {
        let index = current?;
        let node = source.elements.get(index)?;
        let style = styles.get(index)?;
        if style.flow.suppressed {
            return None;
        }
        let establishes_block = style.float_side.is_some()
            || !matches!(
                style.display,
                Display::Inline | Display::RunIn | Display::Ruby
            );
        if establishes_block {
            let height = style.image_height?;
            let font = settings.styled_font(style.size_scale);
            let mut content_height = match height {
                ImageLength::Auto | ImageLength::FitContent => return None,
                ImageLength::Fraction(fraction) => {
                    let parent = node.parent?;
                    let basis = definite_container_content_height_bounded(
                        source,
                        styles,
                        parent,
                        width,
                        settings,
                        remaining_depth - 1,
                    )?;
                    CssLength::Fraction(fraction).box_pixels_with_settings(basis, &settings)
                }
                _ => height.pixels(0, font)?,
            };
            if style.box_sizing == BoxSizing::BorderBox {
                let edges = float_box_edges_with_settings(style, width, settings)?;
                content_height -= edges.vertical() as f32;
            }
            let limit = settings.chapter_height_limit() as f32;
            if !content_height.is_finite() || !(1.0..=limit).contains(&content_height) {
                return None;
            }
            return Some(content_height.floor() as u32);
        }
        current = node.parent;
    }
    None
}

fn has_requested_image_width(style: &Style, image: &crate::source::EmbeddedImage) -> bool {
    match style.image_width {
        None | Some(ImageLength::Auto) => image.width.is_some(),
        Some(ImageLength::FitContent) => false,
        Some(_) => true,
    }
}

fn simple_shared_image_target_width(
    image: &crate::source::EmbeddedImage,
    style: &Style,
    parent_width: u32,
    settings: Settings,
    natural_size: Option<(f32, f32)>,
    percentage_height: Option<u32>,
) -> Option<f32> {
    // When both authored image dimensions are present, they provide a complete
    // sizing basis for the shared resolver even if no raster probe was needed.
    // `ImageSizing` uses those definite axes directly; natural dimensions are
    // still required when only one axis can determine the other.
    let definite_css_width = style
        .image_width
        .is_some_and(|width| !matches!(width, ImageLength::Auto | ImageLength::FitContent));
    let definite_css_height = style.image_height.is_some_and(|height| {
        !matches!(height, ImageLength::Auto | ImageLength::FitContent)
            && (!matches!(height, ImageLength::Fraction(_)) || percentage_height.is_some())
    });
    // Placement follows the authored CSS box at subpixel precision. The
    // raster target rounds to pixels, which can make a 30%-wide float occupy
    // one extra column and disagree with stock Kindle layout.
    if definite_css_width && definite_css_height {
        let font = settings.styled_font(style.size_scale);
        return style
            .image_width?
            .pixels(parent_width, font)
            .filter(|width| width.is_finite() && *width > 0.0);
    }
    let (width, height) = natural_size.or_else(|| image.width.zip(image.height))?;
    if !width.is_finite()
        || !height.is_finite()
        || width < 1.0
        || height < 1.0
        || width > u32::MAX as f32
        || height > u32::MAX as f32
    {
        return None;
    }
    let edges = float_box_edges_with_settings(style, parent_width, settings)?;
    let (target_width, _) = crate::parley_layout::floated_image_target_size(
        image,
        settings,
        style,
        parent_width,
        (width.round() as u32, height.round() as u32),
        edges,
        percentage_height,
    )?;
    let box_width = target_width.saturating_add(if style.box_sizing == BoxSizing::BorderBox {
        edges.horizontal()
    } else {
        0
    });
    (box_width > 0).then_some(box_width as f32)
}

fn natural_raster_data_uri_name(media_type: &str) -> Option<&'static str> {
    Some(match media_type {
        "image/webp" => "image.webp",
        "image/tiff" | "image/x-tiff" => "image.tiff",
        "image/tga" | "image/x-tga" => "image.tga",
        "image/jxr" | "image/vnd.ms-photo" => "image.jxr",
        "image/jp2" | "image/jpeg2000" => "image.jp2",
        "image/j2k" | "image/x-j2k" => "image.j2k",
        "image/x-icon" | "image/vnd.microsoft.icon" => "image.ico",
        "image/x-qoi" => "image.qoi",
        "image/farbfeld" | "application/x-farbfeld" => "image.ff",
        _ => return None,
    })
}

fn decode_natural_raster_data_uri(
    href: &str,
    byte_limit: usize,
) -> Option<(&'static str, Vec<u8>)> {
    let (metadata, payload) = href.strip_prefix("data:")?.split_once(',')?;
    if payload.is_empty() || payload.contains('#') {
        return None;
    }
    // MIME types and data-URI parameter names are case-insensitive. Parameters
    // such as charset may precede the optional final `;base64` marker; the
    // payload remains bounded and signature-checked below regardless.
    let (metadata, base64) = metadata
        .rsplit_once(';')
        .map_or((metadata, false), |(head, tail)| {
            if tail.eq_ignore_ascii_case("base64") {
                (head, true)
            } else {
                (metadata, false)
            }
        });
    let media_type = metadata.split(';').next()?;
    let media_type = [
        "image/png",
        "image/jpeg",
        "image/gif",
        "image/bmp",
        "image/webp",
        "image/tiff",
        "image/x-tiff",
        "image/tga",
        "image/x-tga",
        "image/jxr",
        "image/vnd.ms-photo",
        "image/jp2",
        "image/jpeg2000",
        "image/j2k",
        "image/x-j2k",
        "image/x-icon",
        "image/vnd.microsoft.icon",
        "image/x-qoi",
        "image/farbfeld",
        "application/x-farbfeld",
    ]
    .into_iter()
    .find(|candidate| candidate.eq_ignore_ascii_case(media_type))?;
    let normalized_media_type = media_type.to_ascii_lowercase();

    let bytes = if base64 {
        let encoded_limit = byte_limit.div_ceil(3).saturating_mul(4);
        if payload.len() > encoded_limit {
            return None;
        }
        let bytes = STANDARD.decode(payload).ok()?;
        if bytes.len() > byte_limit || STANDARD.encode(&bytes) != payload {
            return None;
        }
        bytes
    } else {
        if payload.len() > byte_limit.saturating_mul(3) {
            return None;
        }
        let raw = payload.as_bytes();
        let mut offset = 0;
        while offset < raw.len() {
            if raw[offset] == b'%' {
                if !raw.get(offset + 1).is_some_and(u8::is_ascii_hexdigit)
                    || !raw.get(offset + 2).is_some_and(u8::is_ascii_hexdigit)
                {
                    return None;
                }
                offset += 3;
            } else {
                offset += 1;
            }
        }
        percent_encoding::percent_decode_str(payload).collect::<Vec<_>>()
    };

    if bytes.len() > byte_limit {
        return None;
    }
    let signature_matches = match normalized_media_type.as_str() {
        "image/png" => bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
        "image/jpeg" => bytes.starts_with(b"\xff\xd8\xff"),
        "image/gif" => crate::gif_image::has_signature(&bytes),
        "image/bmp" => bytes.starts_with(b"BM"),
        "image/webp" => bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP"),
        "image/tiff" | "image/x-tiff" => crate::tiff_image::has_signature(&bytes),
        "image/jxr" | "image/vnd.ms-photo" => crate::comic::has_jpeg_xr_signature(&bytes),
        "image/jp2" | "image/jpeg2000" | "image/j2k" | "image/x-j2k" => {
            crate::jpeg2000::has_signature(&bytes)
        }
        "image/x-icon" | "image/vnd.microsoft.icon" => bytes.starts_with(&[0, 0, 1, 0]),
        "image/x-qoi" => bytes.starts_with(b"qoif"),
        "image/farbfeld" | "application/x-farbfeld" => bytes.starts_with(b"farbfeld"),
        // TGA has no reliable leading signature; the bounded decoder validates
        // it using the declared media type's extension after this point.
        "image/tga" | "image/x-tga" => true,
        _ => false,
    };
    signature_matches.then_some((media_type, bytes))
}

pub(crate) fn simple_box(style: &Style, width: u32, settings: Settings) -> bool {
    style.writing_mode == WritingMode::Horizontal
        && !has_border_geometry(style, width, settings)
        && style.horizontal_margin.iter().all(|margin| match margin {
            BoxMargin::Auto => false,
            BoxMargin::Length(edge) => edge.box_pixels_with_settings(width, &settings) == 0.0,
        })
        && style
            .padding
            .iter()
            .chain(&style.vertical_padding)
            .chain(&style.vertical_margin)
            .all(|edge| edge.box_pixels_with_settings(width, &settings) == 0.0)
}

/// A block whose text can wrap beside chapter floats: margins only move or
/// indent it (indented text uses a contour in its own column), while a border
/// or padding gives it a box of its own, which keeps clearing the floats.
/// A floated list item that draws no marker (`list-style: none`), as in
/// two-column ingredient or keyword lists, floats like a block: CSS floats
/// blockify it and there is no marker box to place.
fn floated_plain_list_item(style: &Style) -> bool {
    matches!(style.display, Display::ListItem | Display::LegacyListItem)
        && style.float_side.is_some()
        && style.marker == crate::list_marker::MarkerKind::None
        && style.generated.is_none()
}

pub(crate) fn wraps_beside_floats(style: &Style, width: u32, settings: Settings) -> bool {
    style.writing_mode == WritingMode::Horizontal
        && !has_border_geometry(style, width, settings)
        && style
            .horizontal_margin
            .iter()
            .all(|margin| !matches!(margin, BoxMargin::Auto))
        && style
            .padding
            .iter()
            .chain(&style.vertical_padding)
            .all(|edge| edge.box_pixels_with_settings(width, &settings) == 0.0)
}

fn has_border_geometry(style: &Style, width: u32, settings: Settings) -> bool {
    style.borders.as_ref().is_some_and(|edges| {
        edges.iter().any(|edge| {
            crate::table_borders::Stroke::read_with_settings(*edge, &settings).width > 0
        })
    })
}

fn zero_length(length: CssLength) -> bool {
    length.is_zero()
}

/// A CSS block wrapper inside an extracted paragraph can retain its flow
/// boundary without changing float geometry only when its own box is inert.
fn simple_reclassified_float_wrapper(
    style: &Style,
    block_style: &Style,
    width: u32,
    settings: Settings,
) -> bool {
    style.display == Display::Block
        && style.flow.reclassified_block
        && style.flow.painted
        && style.generated.is_none()
        && style.first_letter.is_none()
        && style.first_line.is_none()
        && style.float_side.is_none()
        && style.page_breaks == Default::default()
        && style.direction == block_style.direction
        && style.writing_mode == block_style.writing_mode
        && style.alignment == block_style.alignment
        && style.last_line_alignment == block_style.last_line_alignment
        && style.orphans == block_style.orphans
        && style.widows == block_style.widows
        && !style.text_indent.hanging
        && style.text_indent.pixels_with_settings(width, &settings) == 0.0
        && style.image_width.is_none()
        && style.image_height.is_none()
        && style.image_max_width.is_none()
        && style.image_max_height.is_none()
        && style.image_min_width.is_none()
        && style.min_width.is_none()
        && style.min_height.is_none()
        // Common decorated wrappers are composed by `common_float_wrappers`
        // and rechecked by `simple_float_ancestor_chain`. Partial wrappers
        // still fall back because they do not enter that shared geometry map.
        && float_box_edges_with_settings(style, width, settings).is_some()
        && style.horizontal_margin.iter().all(|margin| match margin {
            BoxMargin::Auto => false,
            BoxMargin::Length(length) => zero_length(*length),
        })
        && simple_box(style, width, settings)
}

fn simple_float_child_box(
    style: &Style,
    width: u32,
    settings: Settings,
    margin_mode: BlockMarginMode,
    margin_limit: f32,
) -> bool {
    let margins_apply =
        margin_mode != BlockMarginMode::Ignore || style.paragraph_edges.iter().any(|&edge| edge);
    style.writing_mode == WritingMode::Horizontal
        && !has_border_geometry(style, width, settings)
        && style.horizontal_margin.iter().all(|margin| match margin {
            BoxMargin::Auto => false,
            BoxMargin::Length(edge) => edge.box_pixels_with_settings(width, &settings) == 0.0,
        })
        && style
            .padding
            .iter()
            .chain(&style.vertical_padding)
            .all(|edge| edge.box_pixels_with_settings(width, &settings) == 0.0)
        && (!margins_apply
            || style.vertical_margin.iter().all(|edge| {
                let pixels = edge.box_pixels_with_settings(width, &settings);
                pixels.is_finite() && (-margin_limit..=margin_limit).contains(&pixels)
            }))
}

/// Admit bounded decorated wrappers only when each encloses every source block
/// in the joined float. This gives the joined layout one stable nested width
/// chain; wrappers that start or end between paragraphs use the source-order
/// fallback.
fn common_float_wrappers(
    source: &Source,
    styles: &[Style],
    owner: usize,
    first: usize,
    last: usize,
    width: u32,
    settings: Settings,
) -> Option<Vec<InnerWrapper>> {
    let first_visible =
        (first..=last).find(|&index| !styles[source.blocks[index].element].flow.suppressed)?;
    let first_element = source.blocks[first_visible].element;
    // A decorated block that holds the float's content directly (a framed div
    // around a picture or text) is its own innermost wrapper.
    let own_wrapper = first_element != owner
        && (first..=last)
            .filter(|&index| !styles[source.blocks[index].element].flow.suppressed)
            .all(|index| source.blocks[index].element == first_element);
    let mut candidate = if own_wrapper {
        first_element
    } else {
        source.elements.get(first_element)?.parent?
    };
    let mut depth = 0usize;
    let mut common_wrappers = Vec::new();
    while candidate != owner {
        depth += 1;
        if depth > MAX_FLOAT_INNER_WRAPPERS {
            return None;
        }
        let node = source.elements.get(candidate)?;
        let parent = node.parent?;
        let style = styles.get(candidate)?;
        let common = (first..=last)
            .filter(|&index| !styles[source.blocks[index].element].flow.suppressed)
            .all(|index| {
                let mut child = source.blocks[index].element;
                let mut descendant_depth = 0usize;
                while child != candidate && child != owner {
                    descendant_depth += 1;
                    if descendant_depth > MAX_FLOAT_INNER_WRAPPERS {
                        return false;
                    }
                    let Some(parent) = source
                        .elements
                        .get(child)
                        .and_then(|element| element.parent)
                    else {
                        return false;
                    };
                    child = parent;
                }
                child == candidate
            });
        if common
            && (own_wrapper && candidate == first_element
                || !source.blocks[first..=last]
                    .iter()
                    .any(|block| block.element == candidate))
        {
            let has_geometry = has_border_geometry(style, width, settings)
                || style
                    .padding
                    .iter()
                    .chain(&style.vertical_padding)
                    .any(|edge| *edge != crate::book_style::CssLength::default())
                || style.flow.painted && style.background.is_some()
                || style.horizontal_margin.iter().any(|margin| match margin {
                    BoxMargin::Auto => false,
                    BoxMargin::Length(edge) => !edge.is_zero(),
                })
                || style.vertical_margin.iter().any(|edge| !edge.is_zero());
            let valid_style = !node.selector_only
                && !node.anonymous
                && style.display == Display::Block
                && style.writing_mode == WritingMode::Horizontal
                && style.float_side.is_none()
                && style.clear == Clear::default()
                && style
                    .generated
                    .as_ref()
                    .is_none_or(|_| simple_float_generated_text(style, width, settings))
                && style.first_letter.is_none()
                && style.first_line.is_none()
                && style.image_width.is_none()
                && style.image_height.is_none()
                && style.min_width.is_none()
                && style.image_max_width.is_none()
                && style.min_height.is_none()
                && style.image_max_height.is_none()
                && style.page_breaks == Default::default();
            if valid_style && has_geometry {
                common_wrappers.push((
                    candidate,
                    style.flow.painted.then_some(style.background).flatten(),
                ));
                if common_wrappers.len() > MAX_FLOAT_INNER_WRAPPERS {
                    return None;
                }
            }
        }
        candidate = parent;
    }
    if common_wrappers.is_empty() {
        return None;
    }
    common_wrappers.reverse();
    let mut available = width;
    let margin_limit = (settings.text_height() as f32).max(1.0);
    let mut wrappers = Vec::with_capacity(common_wrappers.len());
    for (owner, gray) in common_wrappers {
        let style = styles.get(owner)?;
        let font = settings.styled_font(style.size_scale);
        let mut edges = float_box_edges_with_settings(style, available, settings)?;
        if edges.margin[0].unsigned_abs() as f32 > margin_limit
            || edges.margin[2].unsigned_abs() as f32 > margin_limit
        {
            return None;
        }
        if edges.margin[1].unsigned_abs() > available || edges.margin[3].unsigned_abs() > available
        {
            return None;
        }
        let box_width = i64::from(available)
            .checked_sub(i64::from(edges.margin[1]))?
            .checked_sub(i64::from(edges.margin[3]))?;
        let box_width = u32::try_from(box_width).ok()?;
        let content_width = box_width.checked_sub(edges.horizontal())?;
        if (content_width as f32) < font * 2.0 {
            return None;
        }
        if edges.horizontal() > 0
            || edges.vertical() > 0
            || edges.margin.iter().any(|&margin| margin != 0)
            || gray.is_some()
        {
            // Vertical margins enter the nested margin policy through the
            // wrapper's parent/child edge values below. Keep them out of the
            // painter's border-box offset so they are applied exactly once.
            edges.margin[0] = 0;
            edges.margin[2] = 0;
            wrappers.push(InnerWrapper {
                owner,
                box_width,
                content_width,
                edges,
                gray,
                child_margin_before: 0.0,
                child_margin_after: 0.0,
            });
            available = content_width;
        }
    }
    (!wrappers.is_empty()).then_some(wrappers)
}

/// Source blocks inside a floated element may sit under plain block wrappers,
/// or decorated wrappers shared by the complete joined text. Partial wrappers
/// and flow-changing geometry still require a separate context.
fn simple_float_wrapper_box(
    tag: &str,
    style: &Style,
    width: u32,
    settings: Settings,
    margin_mode: BlockMarginMode,
    margin_limit: f32,
    allow_margins: bool,
    allow_box_geometry: bool,
) -> bool {
    let margins_apply =
        margin_mode != BlockMarginMode::Ignore || style.paragraph_edges.iter().any(|&edge| edge);
    let valid_margins = style.vertical_margin.iter().all(|edge| {
        let pixels = edge.box_pixels_with_settings(width, &settings);
        pixels.is_finite() && (!margins_apply || (-margin_limit..=margin_limit).contains(&pixels))
    });
    let has_vertical_margin = style.paragraph_edges.iter().any(|&edge| edge)
        || margins_apply
            && style
                .vertical_margin
                .iter()
                .any(|edge| edge.box_pixels_with_settings(width, &settings) != 0.0);
    let has_declared_vertical_margin = style
        .vertical_margin
        .iter()
        .any(|edge| edge.box_pixels_with_settings(width, &settings) != 0.0);
    let inside_list_item = matches!(style.display, Display::ListItem | Display::LegacyListItem)
        && style.marker_position == crate::list_marker::MarkerPosition::Inside;
    style.writing_mode == WritingMode::Horizontal
        && (style.display == Display::Block || inside_list_item)
        && (allow_box_geometry
            || (!has_border_geometry(style, width, settings) && style.background.is_none()))
        && (allow_box_geometry
            || style.horizontal_margin.iter().all(|margin| match margin {
                BoxMargin::Auto => false,
                BoxMargin::Length(edge) => edge.box_pixels_with_settings(width, &settings) == 0.0,
            }))
        && (allow_box_geometry
            || style
                .padding
                .iter()
                .chain(&style.vertical_padding)
                .all(|edge| edge.box_pixels_with_settings(width, &settings) == 0.0))
        && valid_margins
        && (allow_margins || !has_declared_vertical_margin)
        && (!has_vertical_margin
            || crate::block_margins::collapsible_wrapper(tag)
            || style.flow.reclassified_block)
}

fn float_child_edge_margin(
    source: &Source,
    styles: &[Style],
    block: usize,
    owner: usize,
    side: usize,
    width: u32,
    settings: Settings,
    margin_mode: BlockMarginMode,
    margin_limit: f32,
) -> f32 {
    if block == owner {
        return 0.0;
    }
    let mut element = block;
    let mut positive = 0.0_f32;
    let mut negative = 0.0_f32;
    let mut separate = 0.0_f32;
    loop {
        let Some(style) = styles.get(element) else {
            return 0.0;
        };
        if margin_mode != BlockMarginMode::Ignore || style.paragraph_edges[side] {
            let margin = style.vertical_margin[side]
                .box_pixels_with_settings(width, &settings)
                .clamp(-margin_limit, margin_limit);
            match margin_mode {
                BlockMarginMode::Collapse | BlockMarginMode::CollapseNegative => {
                    positive = positive.max(margin.max(0.0));
                    negative = negative.min(margin.min(0.0));
                }
                BlockMarginMode::Ignore | BlockMarginMode::Separate => {
                    separate += margin.max(0.0);
                }
            }
        }
        if element == owner {
            break;
        }
        let Some(parent) = source.elements.get(element).and_then(|node| node.parent) else {
            return 0.0;
        };
        if parent == owner {
            break;
        }
        element = parent;
    }
    match margin_mode {
        BlockMarginMode::CollapseNegative => positive + negative,
        BlockMarginMode::Collapse => (positive + negative).max(0.0),
        BlockMarginMode::Ignore | BlockMarginMode::Separate => separate,
    }
    .clamp(-margin_limit, margin_limit)
}

fn collapse_float_margins(first: f32, second: f32, mode: BlockMarginMode) -> f32 {
    let positive = first.max(0.0).max(second.max(0.0));
    let negative = first.min(0.0).min(second.min(0.0));
    match mode {
        BlockMarginMode::CollapseNegative => positive + negative,
        BlockMarginMode::Collapse => (positive + negative).max(0.0),
        BlockMarginMode::Ignore | BlockMarginMode::Separate => first + second,
    }
}

fn simple_float_ancestor_chain(
    source: &Source,
    styles: &[Style],
    block: usize,
    owner: usize,
    width: u32,
    settings: Settings,
    margin_mode: BlockMarginMode,
    margin_limit: f32,
    allow_margins: bool,
    allow_generated_text: bool,
    geometry_wrappers: Option<&[InnerWrapper]>,
) -> bool {
    let mut child = block;
    let mut depth = 0;
    while child != owner {
        depth += 1;
        if depth > MAX_FLOAT_INNER_WRAPPERS {
            return false;
        }
        let Some(wrapper) = source
            .elements
            .get(child)
            .and_then(|element| element.parent)
        else {
            return false;
        };
        if wrapper == owner {
            return true;
        }
        let Some(node) = source.elements.get(wrapper) else {
            return false;
        };
        let Some(style) = styles.get(wrapper) else {
            return false;
        };
        if node.selector_only
            || node.anonymous
            || style.display != Display::Block
                && !(matches!(style.display, Display::ListItem | Display::LegacyListItem)
                    && source
                        .blocks
                        .iter()
                        .find(|block| block.element == child)
                        .and_then(|block| block.list_item)
                        .is_some_and(|item| {
                            item.element == wrapper
                                && styles[item.element].marker_position
                                    == crate::list_marker::MarkerPosition::Inside
                        }))
            || style.float_side.is_some()
            || style.clear != Clear::default()
            || style.generated.is_some()
                && (!allow_generated_text
                    || !simple_float_generated_text(style, width, settings)
                    || style.first_letter.is_some()
                    || style.first_line.is_some()
                    || matches!(style.display, Display::ListItem | Display::LegacyListItem)
                        && style.marker_position != crate::list_marker::MarkerPosition::Inside)
            || style.image_width.is_some()
            || style.image_height.is_some()
            || style.min_width.is_some()
            || style.image_max_width.is_some()
            || style.min_height.is_some()
            || style.image_max_height.is_some()
            || style.page_breaks != Default::default()
            || !simple_float_wrapper_box(
                &node.tag,
                style,
                width,
                settings,
                margin_mode,
                margin_limit,
                allow_margins,
                geometry_wrappers.is_some_and(|wrappers| {
                    wrappers.iter().any(|candidate| candidate.owner == wrapper)
                }),
            )
        {
            return false;
        }
        child = wrapper;
    }
    true
}

/// Joined float fragments can carry simple inline, inline-block, and text-only
/// block pseudo boxes through the normal generated-text painter. Keep hidden,
/// media, out-of-flow, and flow-changing pseudo runs on fallback.
fn simple_float_generated_text(style: &Style, width: u32, settings: Settings) -> bool {
    let max_vertical_margin = (settings.text_height() as f32 / 2.0).max(1.0);
    let supported_inline_height = |height: Option<ImageLength>| {
        height.is_none_or(|height| {
            matches!(
                height,
                ImageLength::Auto
                    | ImageLength::Pixels(_)
                    | ImageLength::Physical(_)
                    | ImageLength::Em(_)
                    | ImageLength::RootEm(_)
            )
        })
    };
    style.generated.as_ref().is_none_or(|parts| {
        parts.iter().flatten().all(|part| {
            let generated = &part.style;
            let block_box = generated.display == Display::Block;
            let inline_block = generated.display == Display::InlineBlock;
            let atomic_box = block_box || inline_block;
            generated.flow.painted
                && matches!(
                    generated.display,
                    Display::Inline | Display::Block | Display::InlineBlock
                )
                && generated.writing_mode == WritingMode::Horizontal
                && generated.float_side.is_none()
                && generated.clear == Clear::default()
                && (!atomic_box
                    || part.margins.iter().flatten().all(|margin| {
                        let pixels = margin.box_pixels_with_settings(width, &settings);
                        pixels.is_finite() && pixels.abs() <= max_vertical_margin
                    }))
                && (generated.display != Display::Block
                    || generated
                        .horizontal_margin
                        .iter()
                        .all(|margin| match margin {
                            BoxMargin::Auto => false,
                            BoxMargin::Length(length) => length.is_zero(),
                        }))
                && generated
                    .horizontal_margin
                    .iter()
                    .all(|margin| match margin {
                        BoxMargin::Auto => false,
                        BoxMargin::Length(length) => {
                            let pixels = length.box_pixels_with_settings(width, &settings);
                            pixels.is_finite() && pixels >= 0.0
                        }
                    })
                && (!inline_block
                    || !part.text.is_empty()
                    || generated
                        .horizontal_margin
                        .iter()
                        .all(|margin| match margin {
                            BoxMargin::Auto => true,
                            BoxMargin::Length(length) => length.is_zero(),
                        }))
                && (atomic_box || generated.image_width.is_none())
                && (!atomic_box || !matches!(generated.image_width, Some(ImageLength::FitContent)))
                && (inline_block || generated.image_height.is_none())
                && (!inline_block
                    || supported_inline_height(generated.image_height)
                        && supported_inline_height(generated.min_height)
                        && supported_inline_height(generated.image_max_height))
                && (atomic_box || generated.image_max_width.is_none())
                && (!atomic_box
                    || !matches!(generated.image_max_width, Some(ImageLength::FitContent)))
                && (inline_block || generated.image_max_height.is_none())
                && (atomic_box || generated.min_width.is_none())
                && (atomic_box || generated.image_min_width.is_none())
                && (inline_block || generated.min_height.is_none())
                && generated.page_breaks == Default::default()
                && generated.first_letter.is_none()
                && generated.first_line.is_none()
                && !generated.preformatted_spaces
        })
    })
}

fn simple_float_contents(
    source: &Source,
    styles: &[Style],
    owner: usize,
    first: usize,
    last: usize,
    width: u32,
    settings: Settings,
    natural_sizes: &HashMap<usize, (f32, f32)>,
    margin_mode: BlockMarginMode,
    margin_limit: f32,
    geometry_wrappers: Option<&[InnerWrapper]>,
) -> bool {
    let Some(count) = last
        .checked_sub(first)
        .and_then(|count| count.checked_add(1))
    else {
        return false;
    };
    if count == 0 || count > MAX_FLOAT_CONTENT_BLOCKS {
        return false;
    }
    let mut text_bytes = 0usize;
    let mut visible_blocks = 0usize;
    let mut visible_images = 0usize;
    let mut visible_ruby = 0usize;
    let mut visible_ruby_bytes = 0usize;
    let owner_style = &styles[owner];
    let owner_is_list_item = matches!(
        owner_style.display,
        Display::ListItem | Display::LegacyListItem
    );
    let owner_list_item_is_joined = owner_is_list_item
        && owner_style.marker_position == crate::list_marker::MarkerPosition::Inside
        && source.blocks[first..=last]
            .iter()
            .any(|block| block.list_item.is_some_and(|item| item.element == owner));
    if (owner_style.generated.is_some()
        && (!simple_float_generated_text(owner_style, width, settings)
            || owner_is_list_item && !owner_list_item_is_joined))
        || owner_style.direction == parley::BaseDirection::Auto
            && !auto_float_paragraph_directions_agree(source, styles, first, last)
    {
        return false;
    }
    for block in &source.blocks[first..=last] {
        if styles[block.element].flow.suppressed {
            continue;
        }
        let Some(next_bytes) = text_bytes.checked_add(block.text.len()) else {
            return false;
        };
        text_bytes = next_bytes;
        let style = &styles[block.element];
        let image_count = block
            .images
            .iter()
            .filter(|image| !styles[image.element].flow.suppressed)
            .count();
        let Some(next_images) = visible_images.checked_add(image_count) else {
            return false;
        };
        visible_images = next_images;
        let Some(next_ruby) = visible_ruby.checked_add(block.ruby.len()) else {
            return false;
        };
        visible_ruby = next_ruby;
        let Some(block_ruby_bytes) = block.ruby.iter().try_fold(0usize, |total, ruby| {
            total.checked_add(ruby.annotation.len())
        }) else {
            return false;
        };
        let Some(next_ruby_bytes) = visible_ruby_bytes.checked_add(block_ruby_bytes) else {
            return false;
        };
        visible_ruby_bytes = next_ruby_bytes;
        let inside_list_marker = block.list_item.is_some_and(|item| {
            item.first
                && styles[item.element].marker_position
                    == crate::list_marker::MarkerPosition::Inside
                && styles[item.element].marker.label(item.ordinal).is_some()
        });
        if (block.text.is_empty() && image_count == 0 && !inside_list_marker)
            || visible_images > MAX_FLOAT_CONTENT_IMAGES
            || visible_ruby > MAX_FLOAT_CONTENT_RUBY
            || visible_ruby_bytes > MAX_FLOAT_CONTENT_RUBY_BYTES
            || block.table_cell.is_some()
            || block.list_item.is_some_and(|item| {
                styles[item.element].marker_position != crate::list_marker::MarkerPosition::Inside
            })
            || block.images.iter().any(|image| {
                let image_style = &styles[image.element];
                let image_node = &source.elements[image.element];
                if image_style.flow.suppressed {
                    return false;
                }
                let nested_float = image_style.float_side.is_some()
                    && simple_nested_image_candidate(
                        source,
                        styles,
                        image,
                        block,
                        width,
                        settings,
                        natural_sizes.get(&image.element).copied(),
                    );
                let simple_inline = image_style.float_side.is_none()
                    && simple_float_inline_image_chain(
                        source,
                        styles,
                        image.element,
                        block.element,
                        width,
                        settings,
                    )
                    && simple_box(image_style, width, settings);
                !supported_float_graphic(image_node, image) || !nested_float && !simple_inline
            })
            || style.preformatted_spaces
            || style.display != Display::Block
                && !(matches!(style.display, Display::ListItem | Display::LegacyListItem)
                    && block.list_item.is_some_and(|item| {
                        item.element == block.element
                            && styles[item.element].marker_position
                                == crate::list_marker::MarkerPosition::Inside
                    }))
            || style.direction != owner_style.direction
            || style.writing_mode != owner_style.writing_mode
            || style.alignment != owner_style.alignment
            || style.last_line_alignment != owner_style.last_line_alignment
            || style.generated.is_some() && !simple_float_generated_text(style, width, settings)
            || style.orphans != owner_style.orphans
            || style.widows != owner_style.widows
            || style.text_indent.hanging != owner_style.text_indent.hanging
            // Each joined paragraph may keep its own first-line indent (laid
            // out as a per-paragraph indent range), as CREngine indents each
            // paragraph of a float; hanging and negative indents still match.
            || style.text_indent.pixels_with_settings(width, &settings)
                != owner_style
                    .text_indent
                    .pixels_with_settings(width, &settings)
                && (style.text_indent.hanging
                    || style.text_indent.pixels_with_settings(width, &settings) < 0.0
                    || owner_style.text_indent.pixels_with_settings(width, &settings) < 0.0)
            || style.float_side.is_some() && block.element != owner
            || style.clear != Clear::default() && block.element != owner
            || style.image_width.is_some()
            || style.image_height.is_some()
            || style.min_width.is_some()
            || style.image_max_width.is_some()
            || style.min_height.is_some()
            || style.image_max_height.is_some()
            || style.page_breaks != Default::default()
            || block.element != owner
                && !geometry_wrappers
                    .is_some_and(|wrappers| wrappers.iter().any(|w| w.owner == block.element))
                && !simple_float_child_box(style, width, settings, margin_mode, margin_limit)
            || !simple_float_ancestor_chain(
                source,
                styles,
                block.element,
                owner,
                width,
                settings,
                margin_mode,
                margin_limit,
                true,
                true,
                geometry_wrappers,
            )
        {
            return false;
        }
        let mut ancestor = Some(block.element);
        let mut owned_by_float = false;
        while let Some(element) = ancestor {
            if element == owner {
                owned_by_float = true;
                break;
            }
            ancestor = source.elements.get(element).and_then(|node| node.parent);
        }
        if !owned_by_float {
            return false;
        }
        visible_blocks += 1;
    }
    let has_negative_child_margin = source.blocks[first..=last]
        .iter()
        .filter(|block| !styles[block.element].flow.suppressed)
        .any(|block| {
            let style = &styles[block.element];
            (0..2).any(|side| {
                (margin_mode != BlockMarginMode::Ignore || style.paragraph_edges[side])
                    && style.vertical_margin[side].box_pixels_with_settings(width, &settings) < 0.0
            })
        });
    if has_negative_child_margin
        && source.blocks[first..=last]
            .iter()
            .any(|block| !styles[block.element].flow.suppressed && block.text.is_empty())
    {
        // Negative spacing needs a following text-line anchor. Image-only
        // child blocks retain ordinary float fallback until their source
        // geometry can participate in the same bounded shift.
        return false;
    }
    visible_blocks >= count.min(2) && text_bytes <= MAX_FLOAT_CONTENT_BYTES
}

/// One joined auto-direction float must not combine LTR and RTL paragraphs.
/// CRE and Parley can shape a consistently RTL source sequence as one flow;
/// mixed base directions keep the ordinary source-order fallback.
fn auto_float_paragraph_directions_agree(
    source: &Source,
    styles: &[Style],
    first: usize,
    last: usize,
) -> bool {
    let mut direction = None;
    for block in source.blocks[first..=last]
        .iter()
        .filter(|block| !styles[block.element].flow.suppressed)
    {
        let rtl =
            crate::publisher_padding::paragraph_is_rtl(parley::BaseDirection::Auto, &block.text);
        if direction.is_some_and(|previous| previous != rtl) {
            return false;
        }
        direction = Some(rtl);
    }
    direction.is_some()
}

/// Admit inline ancestors whose styling remains represented by the source
/// text runs around the floated image. Their padding, margins, borders and
/// backgrounds are laid out by the inline renderer; the float keeps its
/// source byte position and uses the surrounding block as its containing
/// block. The parser carries an enclosing anchor's destination on the image
/// itself, so source-mapped float composition can preserve linked illustrations.
fn simple_float_inline_image_chain(
    source: &Source,
    styles: &[Style],
    image: usize,
    block: usize,
    width: u32,
    settings: Settings,
) -> bool {
    // An anonymous block wraps inline content that the source tree keeps on
    // the anonymous block's parent (an image directly inside a floated div).
    let anonymous_host = source
        .elements
        .get(block)
        .filter(|node| node.anonymous)
        .and_then(|node| node.parent);
    let mut child = image;
    loop {
        let Some(parent) = source.elements.get(child).and_then(|node| node.parent) else {
            return false;
        };
        if parent == block || Some(parent) == anonymous_host {
            return true;
        }
        let Some(node) = source.elements.get(parent) else {
            return false;
        };
        let Some(style) = styles.get(parent) else {
            return false;
        };
        if node.selector_only
            || node.anonymous
            || style.display != Display::Inline
            || style.float_side.is_some()
            || style.clear != Clear::default()
            || style.page_breaks != Default::default()
            || style.generated.is_some()
            || style.image_width.is_some()
            || style.image_height.is_some()
            || style.min_width.is_some()
            || style.image_max_width.is_some()
            || style.min_height.is_some()
            || style.image_max_height.is_some()
            || style.flow.painted && style.background.is_some()
            || style.direction != styles[block].direction
            || style.writing_mode != styles[block].writing_mode
            || !simple_box(style, width, settings)
        {
            return false;
        }
        child = parent;
    }
}

pub(crate) fn float_box_edges_with_settings(
    style: &Style,
    width: u32,
    settings: Settings,
) -> Option<BoxEdges> {
    float_box_edges_impl(style, width, settings)
}

fn float_box_edges_impl(style: &Style, width: u32, settings: Settings) -> Option<BoxEdges> {
    if style.writing_mode != WritingMode::Horizontal {
        return None;
    }
    let font = settings.styled_font(style.size_scale);
    let box_pixels = |length: CssLength| length.box_pixels_with_settings(width, &settings);
    let margin_lengths = [
        Some(style.vertical_margin[0]),
        match style.horizontal_margin[1] {
            BoxMargin::Auto => None,
            BoxMargin::Length(length) => Some(length),
        },
        Some(style.vertical_margin[1]),
        match style.horizontal_margin[0] {
            BoxMargin::Auto => None,
            BoxMargin::Length(length) => Some(length),
        },
    ];
    let mut margin = [0_i32; 4];
    for (index, (resolved, length)) in margin.iter_mut().zip(margin_lengths).enumerate() {
        let pixels = length.map_or(0.0, box_pixels);
        let limit = if matches!(index, 0 | 2) {
            settings.text_height().max(1) as f32
        } else {
            width as f32
        };
        if !pixels.is_finite() || pixels.abs() > limit {
            return None;
        }
        *resolved = if pixels < 0.0 {
            pixels.floor() as i32
        } else {
            pixels.ceil() as i32
        };
    }
    let padding = [
        style.vertical_padding[0],
        style.padding[1],
        style.vertical_padding[1],
        style.padding[0],
    ];
    let mut resolved_padding = [0; 4];
    for (resolved, length) in resolved_padding.iter_mut().zip(padding) {
        let pixels = box_pixels(length);
        if !pixels.is_finite() || pixels < 0.0 || pixels > width as f32 {
            return None;
        }
        *resolved = pixels.ceil() as u32;
    }
    let borders = style
        .borders
        .as_ref()
        .map_or([Stroke::default(); 4], |edges| {
            std::array::from_fn(|index| Stroke::read_with_settings(edges[index], &settings))
        });
    Some(BoxEdges {
        margin,
        padding: resolved_padding,
        borders,
    })
}

/// Build the placement footprint for a bounded text box that is floated inside
/// an already composed text float. Its content width is resolved by the text
/// compositor; this helper adds the same CSS edges used by ordinary floats.
pub(crate) fn nested_text_spec(
    owner: usize,
    source_block: usize,
    side: Side,
    content_width: u32,
    edges: BoxEdges,
    gray: Option<u8>,
) -> Option<Spec> {
    let box_width = content_width.checked_add(edges.horizontal())?;
    let outer_width = box_width as f32 + edges.horizontal_margins() as f32;
    if !outer_width.is_finite() || !(1.0..=u32::MAX as f32).contains(&outer_width) {
        return None;
    }
    Some(Spec {
        owner,
        source_block: Some(source_block),
        side,
        width: outer_width.ceil() as u32,
        box_width,
        content_width,
        edges,
        child_margin_before: 0.0,
        child_margin_after: 0.0,
        publisher_height: None,
        intrinsic_size: None,
        percentage_height: None,
        gray,
        content_end: source_block.saturating_add(1),
        // This local flow is scoped to the containing float and is consumed
        // before the renderer advances to another source block.
        scope_end: usize::MAX,
        shrink_to_fit: false,
        shrink_floor: 0,
                shrink_inline_extra: 0,
    })
}

fn float_dimensions(
    style: &Style,
    page_width: u32,
    font: f32,
    edges: BoxEdges,
    metadata_width: Option<f32>,
    minimum_width: Option<f32>,
    shared_target_width: Option<f32>,
) -> Option<(u32, u32, u32)> {
    float_dimensions_with_outer_limit(
        style,
        page_width,
        font,
        edges,
        metadata_width,
        minimum_width,
        shared_target_width,
        page_width,
    )
}

fn float_dimensions_with_outer_limit(
    style: &Style,
    page_width: u32,
    font: f32,
    edges: BoxEdges,
    metadata_width: Option<f32>,
    minimum_width: Option<f32>,
    shared_target_width: Option<f32>,
    outer_width_limit: u32,
) -> Option<(u32, u32, u32)> {
    let declared = shared_target_width.or_else(|| match style.image_width {
        None | Some(ImageLength::Auto | ImageLength::FitContent) => metadata_width,
        Some(width) => width.pixels(page_width, font),
    })?;
    if !declared.is_finite() || declared <= 0.0 {
        return None;
    }
    let maximum = style
        .image_max_width
        .and_then(|width| width.pixels(page_width, font))
        .filter(|width| width.is_finite() && *width > 0.0);
    let minimum = minimum_width.filter(|_| !image_has_height_constraint(style, None, None));
    // Apply the width floor before the maximum cap. A minimum that exceeds a
    // publisher maximum must not leave an image at its smaller intrinsic size.
    let declared = declared
        .max(minimum.unwrap_or(0.0))
        .min(maximum.unwrap_or(f32::INFINITY));
    let insets = edges.horizontal() as f32;
    let (content, box_width) = if style.box_sizing == BoxSizing::BorderBox {
        (declared - insets, declared.floor())
    } else {
        (declared.floor(), (declared + insets).floor())
    };
    let outer = box_width + edges.horizontal_margins() as f32;
    if content < 1.0 || box_width < 1.0 || !(1.0..=outer_width_limit as f32).contains(&outer) {
        return None;
    }
    Some((
        content.floor() as u32,
        box_width.ceil() as u32,
        outer.ceil() as u32,
    ))
}

fn image_min_width(
    style: &Style,
    page_width: u32,
    settings: Settings,
    percentage_height: Option<u32>,
) -> Option<f32> {
    style
        .image_min_width
        .map(|width| width.pixels(page_width, settings.font_size))
        .filter(|width| {
            width.is_finite()
                && *width > 0.0
                && !image_has_height_constraint(style, None, percentage_height)
        })
}

fn simple_float_image_width_constraints(
    style: &Style,
    image: &crate::source::EmbeddedImage,
    natural_size: Option<(f32, f32)>,
    percentage_height: Option<u32>,
) -> bool {
    let has_max_width = style
        .image_max_width
        .is_some_and(|width| !matches!(width, ImageLength::Auto));
    let has_max_height = style.image_max_height.is_some_and(|height| {
        !matches!(height, ImageLength::Auto)
            && (!matches!(height, ImageLength::Fraction(_)) || percentage_height.is_some())
    });
    let has_min_height = style.min_height.is_some_and(|height| {
        !matches!(height, ImageLength::Auto)
            && (!matches!(height, ImageLength::Fraction(_)) || percentage_height.is_some())
    });
    let cross_axis_constraints = (style.image_min_width.is_some() && has_max_height)
        || (has_min_height && has_max_width)
        || (style.image_min_width.is_some() && has_min_height);
    if cross_axis_constraints && natural_size.is_none() {
        return false;
    }
    has_requested_image_width(style, image)
        || natural_size.is_some()
        || !image_has_height_constraint(style, Some(image), percentage_height)
}

fn simple_nested_image_candidate(
    source: &Source,
    styles: &[Style],
    image: &crate::source::EmbeddedImage,
    block: &crate::source::Block,
    width: u32,
    settings: Settings,
    natural_size: Option<(f32, f32)>,
) -> bool {
    let Some(image_style) = styles.get(image.element) else {
        return false;
    };
    let percentage_height =
        definite_image_percentage_height(source, styles, image.element, width, settings);
    let offset_ok = image.offset <= block.text.len() && block.text.is_char_boundary(image.offset);
    let ancestry_ok =
        nested_image_ancestry_supported(source, styles, image, block, width, settings);
    let graphic_ok = supported_float_graphic(&source.elements[image.element], image);
    let dimensions_ok =
        simple_float_image_width_constraints(image_style, image, natural_size, percentage_height);
    let width_ok = image.width.is_some()
        || image_style
            .image_width
            .is_some_and(|width| !matches!(width, ImageLength::Auto | ImageLength::FitContent))
        || natural_size.is_some();
    let edges_ok = float_box_edges_with_settings(image_style, width, settings).is_some();
    offset_ok
        // A nested float may occupy an image-only block wrapper between text
        // blocks in a composed text float. Its zero-byte source anchor is
        // retained by the joined flow, so it does not need neighboring prose
        // in the same source block.
        && ancestry_ok
        && graphic_ok
        && image.mathml.is_none()
        && image_style.float_side.is_some()
        && !image_style.flow.suppressed
        && image_style.writing_mode == WritingMode::Horizontal
        && dimensions_ok
        && width_ok
        && image_style.min_width.is_none()
        && edges_ok
}

fn supported_float_graphic(
    node: &crate::source::Element,
    image: &crate::source::EmbeddedImage,
) -> bool {
    node.tag.eq_ignore_ascii_case("img")
        || image.inline_svg.is_some() && node.tag.eq_ignore_ascii_case("svg")
}

fn nested_image_ancestry_supported(
    source: &Source,
    styles: &[Style],
    image: &crate::source::EmbeddedImage,
    block: &crate::source::Block,
    width: u32,
    settings: Settings,
) -> bool {
    let mut current = image.element;
    let mut float_ancestors = 0;
    let mut ancestry_depth = 0;
    let mut float_container = None;
    let inside_css_cell = has_table_cell_ancestor(source, styles, image.element);
    // An anonymous block wraps inline content kept on its parent element.
    let anonymous_host = source
        .elements
        .get(block.element)
        .filter(|node| node.anonymous)
        .and_then(|node| node.parent);
    loop {
        ancestry_depth += 1;
        if ancestry_depth > MAX_FLOAT_CONTENT_BLOCKS {
            return false;
        }
        let Some(parent) = source
            .elements
            .get(current)
            .and_then(|element| element.parent)
        else {
            return false;
        };
        if parent == block.element || Some(parent) == anonymous_host {
            return float_container.is_none_or(|container| {
                block.styled_text.iter().any(|run| {
                    let mut element = run.element;
                    loop {
                        if element == container {
                            return true;
                        }
                        if element == block.element {
                            return false;
                        }
                        let Some(parent) = source
                            .elements
                            .get(element)
                            .and_then(|element| element.parent)
                        else {
                            return false;
                        };
                        element = parent;
                    }
                })
            });
        }
        let Some(style) = styles.get(parent) else {
            return false;
        };
        let Some(node) = source.elements.get(parent) else {
            return false;
        };
        if style.generated.is_some() && !simple_float_generated_text(style, width, settings) {
            return false;
        }
        if inside_css_cell && source_element_is_within(source, block.element, parent) {
            let common_box_supported = match style.display {
                Display::Table
                | Display::InlineTable
                | Display::TableRowGroup
                | Display::TableHeaderGroup
                | Display::TableFooterGroup
                | Display::TableRow
                | Display::TableColumnGroup
                | Display::TableColumn
                | Display::TableCell
                | Display::TableCaption => {
                    !style.flow.suppressed
                        && style.float_side.is_none()
                        && style.clear == Clear::default()
                        && style.writing_mode == styles[block.element].writing_mode
                }
                Display::InlineBlock => simple_nested_table_inline_block_wrapper(
                    style,
                    &styles[block.element],
                    width,
                    settings,
                ),
                Display::Inline => {
                    !style.flow.suppressed
                        && style.clear == Clear::default()
                        && style.page_breaks == Default::default()
                        && style.writing_mode == styles[block.element].writing_mode
                }
                _ => false,
            };
            if common_box_supported {
                return float_container.is_none_or(|container| {
                    block
                        .styled_text
                        .iter()
                        .any(|run| source_element_is_within(source, run.element, container))
                });
            }
        }
        if style.float_side.is_some() {
            float_ancestors += 1;
            if float_ancestors > MAX_FLOAT_CONTENT_BLOCKS {
                return false;
            }
            float_container.get_or_insert(parent);
        } else if matches!(
            style.display,
            Display::Table
                | Display::InlineTable
                | Display::TableRowGroup
                | Display::TableHeaderGroup
                | Display::TableFooterGroup
                | Display::TableRow
                | Display::TableColumnGroup
                | Display::TableColumn
                | Display::TableCell
                | Display::TableCaption
        ) && inside_css_cell
        {
            // The CSS table planner owns these structural boxes and bounds
            // the nested float to the cell. They do not contribute a second
            // block wrapper to the image's text flow.
            if style.flow.suppressed
                || style.float_side.is_some()
                || style.clear != Clear::default()
                || style.writing_mode != styles[block.element].writing_mode
            {
                return false;
            }
        } else if style.display == Display::Inline {
            if style.flow.suppressed
                || style.clear != Clear::default()
                || style.page_breaks != Default::default()
                || style.writing_mode != styles[block.element].writing_mode
            {
                return false;
            }
        } else if style.display == Display::InlineBlock && inside_css_cell {
            if !simple_nested_table_inline_block_wrapper(
                style,
                &styles[block.element],
                width,
                settings,
            ) {
                return false;
            }
        } else if node.selector_only
            || node.anonymous
            || style.flow.suppressed
            || !block.flow_origins.complete()
            || !block.flow_origins.boundaries_complete()
            || !simple_reclassified_float_wrapper(style, &styles[block.element], width, settings)
            || (style.clear != Clear::default()
                && clear_wrapper_nested_float_head(source, styles, block, parent).is_none()
                && !(block.table_cell.is_none()
                    && clear_wrapper_nested_float_metadata(source, styles, block, parent)
                        .is_some_and(|(_, _, visible_text)| visible_text)))
        {
            return false;
        }
        current = parent;
    }
}

fn simple_nested_table_inline_block_wrapper(
    style: &Style,
    block_style: &Style,
    width: u32,
    settings: Settings,
) -> bool {
    style.flow.painted
        && !style.flow.suppressed
        && style.generated.is_none()
        && style.first_letter.is_none()
        && style.first_line.is_none()
        && style.float_side.is_none()
        && style.clear == Clear::default()
        && style.page_breaks == Default::default()
        && style.direction == block_style.direction
        && style.writing_mode == block_style.writing_mode
        && style.alignment == block_style.alignment
        && style.last_line_alignment == block_style.last_line_alignment
        && style
            .image_width
            .is_some_and(|value| !matches!(value, ImageLength::Auto | ImageLength::FitContent))
        && style.image_height.is_none()
        && style.image_max_width.is_none()
        && style.image_min_width.is_none()
        && style.min_width.is_none()
        && style.min_height.is_none()
        && float_box_edges_with_settings(style, width, settings).is_some()
        && simple_box(style, width, settings)
}

/// A block wrapper's `clear` moves its whole contents. This helper returns
/// the first nested float only for whitespace-only wrappers, where applying
/// clear to that float alone is sufficient. Wrappers with visible text use a
/// source-positioned clear event in the ordinary reflow planner instead.
fn clear_wrapper_nested_float_head(
    source: &Source,
    styles: &[Style],
    block: &crate::source::Block,
    wrapper: usize,
) -> Option<usize> {
    let (first_float, _, visible_text) =
        clear_wrapper_nested_float_metadata(source, styles, block, wrapper)?;
    (!visible_text).then_some(first_float)
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct NestedClearEvent {
    pub(crate) source_offset: usize,
    pub(crate) element: usize,
    pub(crate) first_float: usize,
    pub(crate) clear: Clear,
}

/// Find block wrappers whose clear must move their visible text as well as
/// their first nested floated image. The caller inserts a source-positioned
/// block spacer at `source_offset`; later nested images still receive the same
/// clear through `nested_image_clear` so the float contour remains in source
/// order.
pub(crate) fn nested_text_clear_events(
    source: &Source,
    styles: &[Style],
    block: &crate::source::Block,
) -> Option<Vec<NestedClearEvent>> {
    if block.table_cell.is_some()
        || block
            .images
            .iter()
            .any(|image| has_table_cell_ancestor(source, styles, image.element))
    {
        return Some(Vec::new());
    }
    let has_clear_wrapper = block.images.iter().any(|image| {
        let mut current = source
            .elements
            .get(image.element)
            .and_then(|element| element.parent);
        let mut depth = 0;
        while let Some(element) = current {
            if element == block.element {
                break;
            }
            if styles.get(element).is_some_and(|style| {
                style.display != Display::Inline && style.clear != Clear::default()
            }) {
                return true;
            }
            depth += 1;
            if depth > MAX_FLOAT_CONTENT_BLOCKS {
                return false;
            }
            current = source
                .elements
                .get(element)
                .and_then(|element| element.parent);
        }
        false
    });
    if !has_clear_wrapper {
        return Some(Vec::new());
    }
    use crate::flow_projection::SourceFlowEvent;

    let events = block.flow_origins.source_flow_events(&block.text)?;
    let mut clear_events = Vec::new();
    let mut inspected = 0usize;
    for event in &events {
        let SourceFlowEvent::Boundary {
            element,
            at,
            entering,
        } = event
        else {
            continue;
        };
        if !*entering {
            continue;
        }
        let (element, at) = (*element, *at);
        let Some(style) = styles.get(element) else {
            continue;
        };
        if style.clear == Clear::default() || style.display == Display::Inline {
            continue;
        }
        if !block.images.iter().any(|image| {
            image.element != element
                && styles
                    .get(image.element)
                    .is_some_and(|style| style.float_side.is_some())
                && source_element_is_within(source, image.element, element)
        }) {
            continue;
        }
        inspected += 1;
        if inspected > MAX_FLOAT_CONTENT_IMAGES {
            return None;
        }
        let Some((first_float, source_offset, true)) =
            clear_wrapper_nested_float_metadata(source, styles, block, element)
        else {
            continue;
        };
        if source_offset != at {
            return None;
        }
        let Some(image) = block
            .images
            .iter()
            .find(|image| image.element == first_float)
        else {
            continue;
        };
        clear_events.push(NestedClearEvent {
            source_offset,
            element,
            first_float,
            clear: style
                .clear
                .resolve(nested_image_parent_direction(source, styles, image, block)),
        });
    }
    clear_events.sort_by_key(|event| (event.source_offset, event.element));
    Some(clear_events)
}

fn clear_wrapper_nested_float_metadata(
    source: &Source,
    styles: &[Style],
    block: &crate::source::Block,
    wrapper: usize,
) -> Option<(usize, usize, bool)> {
    use crate::flow_projection::SourceFlowEvent;

    let events = block.flow_origins.source_flow_events(&block.text)?;
    let mut first_float = None;
    let mut source_offset = None;
    let mut visible_text = false;
    for event in events {
        match event {
            SourceFlowEvent::Boundary {
                element,
                at,
                entering: true,
            } if element == wrapper => source_offset = Some(at),
            SourceFlowEvent::Text { element, bytes }
                if source_element_is_within(source, element, wrapper) =>
            {
                let mut covered = bytes.start;
                while covered < bytes.end {
                    let Some(end) = block
                        .styled_text
                        .iter()
                        .filter(|run| {
                            run.element == element
                                && run.bytes.start <= covered
                                && covered < run.bytes.end
                        })
                        .map(|run| run.bytes.end.min(bytes.end))
                        .max()
                    else {
                        break;
                    };
                    covered = end;
                }
                let text_is_mapped = covered >= bytes.end;
                let preserved = block.styled_text.iter().any(|run| {
                    run.element == element
                        && run.bytes.start < bytes.end
                        && bytes.start < run.bytes.end
                        && run.preserve_whitespace
                });
                let explicit_break = source
                    .elements
                    .get(element)
                    .is_some_and(|node| node.tag.eq_ignore_ascii_case("br"));
                let collapsible_whitespace = block.text.get(bytes.clone()).is_some_and(|text| {
                    text.bytes()
                        .all(|byte| matches!(byte, b' ' | b'\t' | b'\n' | b'\r' | 0x0C))
                });
                let inline_descendants_are_safe = element == wrapper
                    || styles.get(element).is_some_and(|style| {
                        style.display == Display::Inline
                            && style.float_side.is_none()
                            && !style.flow.suppressed
                            && style.clear == Clear::default()
                            && style.page_breaks == Default::default()
                    });
                if !text_is_mapped || preserved || explicit_break || !inline_descendants_are_safe {
                    return None;
                }
                visible_text |= !collapsible_whitespace;
            }
            SourceFlowEvent::Boundary { element, .. }
                if source_element_is_within(source, element, wrapper)
                    && element != wrapper
                    && !block.images.iter().any(|image| {
                        image.element == element
                            && styles
                                .get(element)
                                .is_some_and(|style| style.float_side.is_some())
                    })
                    && !styles.get(element).is_some_and(|style| {
                        style.display == Display::Inline
                            && style.float_side.is_none()
                            && !style.flow.suppressed
                            && style.clear == Clear::default()
                            && style.page_breaks == Default::default()
                    }) =>
            {
                return None;
            }
            SourceFlowEvent::Image { element, .. }
                if source_element_is_within(source, element, wrapper) =>
            {
                if styles.get(element)?.float_side.is_none() {
                    return None;
                }
                first_float.get_or_insert(element);
            }
            SourceFlowEvent::Boundary { .. }
            | SourceFlowEvent::Text { .. }
            | SourceFlowEvent::Image { .. } => {}
        }
    }
    Some((first_float?, source_offset?, visible_text))
}

fn source_element_is_within(source: &Source, element: usize, ancestor: usize) -> bool {
    let mut current = Some(element);
    let mut depth = 0;
    while let Some(element) = current {
        if element == ancestor {
            return true;
        }
        depth += 1;
        if depth > MAX_FLOAT_CONTENT_BLOCKS {
            return false;
        }
        current = source
            .elements
            .get(element)
            .and_then(|element| element.parent);
    }
    false
}

fn nested_image_parent_direction(
    source: &Source,
    styles: &[Style],
    image: &crate::source::EmbeddedImage,
    block: &crate::source::Block,
) -> parley::BaseDirection {
    let mut current = source
        .elements
        .get(image.element)
        .and_then(|element| element.parent);
    while let Some(element) = current {
        if element == block.element {
            break;
        }
        if styles
            .get(element)
            .is_some_and(|style| style.float_side.is_some())
        {
            return styles[element].direction;
        }
        current = source.elements.get(element).and_then(|node| node.parent);
    }
    styles[block.element].direction
}

pub(crate) fn nested_image_clear(
    source: &Source,
    styles: &[Style],
    image: &crate::source::EmbeddedImage,
    block: &crate::source::Block,
) -> Clear {
    let mut clear = styles[image.element].clear;
    let mut current = image.element;
    while current != block.element {
        let Some(parent) = source
            .elements
            .get(current)
            .and_then(|element| element.parent)
        else {
            break;
        };
        if parent == block.element {
            break;
        }
        if styles
            .get(parent)
            .is_some_and(|style| style.display != Display::Inline)
        {
            let clear_head = if block.table_cell.is_none() {
                clear_wrapper_nested_float_metadata(source, styles, block, parent)
                    .map(|(first, _, _)| first)
            } else {
                clear_wrapper_nested_float_head(source, styles, block, parent)
            };
            if styles[parent].clear != Clear::default() && clear_head == Some(image.element) {
                clear = clear.union(styles[parent].clear);
            }
        }
        current = parent;
    }
    clear.resolve(nested_image_parent_direction(source, styles, image, block))
}

pub(crate) fn nested_image_spec(
    source: &Source,
    styles: &[Style],
    image: &crate::source::EmbeddedImage,
    block: &crate::source::Block,
    parent_width: u32,
    settings: Settings,
    scope_end: usize,
    natural_size: Option<(f32, f32)>,
    source_block: usize,
) -> Option<Spec> {
    if !simple_nested_image_candidate(
        source,
        styles,
        image,
        block,
        parent_width,
        settings,
        natural_size,
    ) {
        return None;
    }
    let style = &styles[image.element];
    let font = settings.styled_font(style.size_scale);
    let parent_direction = nested_image_parent_direction(source, styles, image, block);
    let side = style.float_side?.resolve(parent_direction);
    let edges = float_box_edges_with_settings(style, parent_width, settings)?;
    let dpi_scale = if settings.render_dpi == 0 {
        1.0
    } else {
        f32::from(settings.render_dpi) / 96.0
    };
    let percentage_height =
        definite_image_percentage_height(source, styles, image.element, parent_width, settings);
    let shared_target_width = if image_has_height_constraint(style, Some(image), percentage_height)
    {
        simple_shared_image_target_width(
            image,
            style,
            parent_width,
            settings,
            natural_size,
            percentage_height,
        )
    } else {
        None
    };
    if image_has_height_constraint(style, Some(image), percentage_height)
        && shared_target_width.is_none()
    {
        return None;
    }
    let metadata_width = image
        .width
        .map(|width| width * dpi_scale)
        .or_else(|| natural_size.map(|size| size.0));
    let minimum_width = image_min_width(style, parent_width, settings, percentage_height);
    let allow_nested_overflow = has_text_float_ancestor(source, styles, image.element)
        && style
            .image_width
            .and_then(ImageLength::css_length)
            .is_some();
    let outer_width_limit = if allow_nested_overflow {
        crate::parley_layout::MAX_IMAGE_PIXELS.min(u32::MAX as usize) as u32
    } else {
        parent_width
    };
    let (content_width, box_width, width) = float_dimensions_with_outer_limit(
        style,
        parent_width,
        font,
        edges,
        metadata_width,
        minimum_width,
        shared_target_width,
        outer_width_limit,
    )?;
    Some(Spec {
        owner: image.element,
        source_block: Some(source_block),
        side,
        width,
        box_width,
        content_width,
        edges,
        child_margin_before: 0.0,
        child_margin_after: 0.0,
        publisher_height: None,
        intrinsic_size: natural_size,
        percentage_height,
        gray: style.flow.painted.then_some(style.background).flatten(),
        content_end: scope_end + 1,
        scope_end,
        shrink_to_fit: false,
        shrink_floor: 0,
                shrink_inline_extra: 0,
    })
}

// CREngine keeps up to five exact rectangles per text block. Keep the
// placement list separate: even when text uses merged contours, placement
// and clear still need each rectangle's actual coordinates.
const EXACT_CONTOURS: usize = 5;
const MAX_ACTIVE_FLOATS: usize = 64;

#[derive(Debug)]
pub(crate) struct TooManyFloats;

impl std::fmt::Display for TooManyFloats {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("The chapter has too many simultaneously placed floats")
    }
}

impl std::error::Error for TooManyFloats {}

#[derive(Clone, Copy)]
struct Footprint {
    side: Side,
    edge: u32,
    top: f32,
    bottom: f32,
    scope_end: usize,
}

#[derive(Default)]
pub(crate) struct Flow {
    boxes: Vec<Footprint>,
}

impl Flow {
    pub(crate) fn leave_closed_boxes(&mut self, index: usize, mut y: f32) -> f32 {
        self.boxes.retain(|rect| {
            if index > rect.scope_end {
                y = y.max(rect.bottom);
                false
            } else {
                true
            }
        });
        self.expire(y);
        y
    }

    fn expire(&mut self, y: f32) {
        self.boxes.retain(|rect| rect.bottom > y);
    }

    pub(crate) fn clear(&mut self, clear: Clear, mut y: f32) -> f32 {
        y = self.clear_top(clear, y);
        self.expire(y);
        y
    }

    /// Return the first block coordinate below every active float selected
    /// by `clear` without changing the contour. Source-positioned nested
    /// clearance uses this while earlier text still needs those rectangles
    /// for line fitting above the clear point.
    pub(crate) fn clear_top(&self, clear: Clear, mut y: f32) -> f32 {
        for rect in &self.boxes {
            if clear.applies(rect.side) {
                y = y.max(rect.bottom);
            }
        }
        y
    }

    pub(crate) fn place(&self, spec: Spec, clear: Clear, width: u32, y: f32) -> (u32, f32) {
        let (left, top) = self.place_nested(spec, clear, width, y);
        (left.max(0) as u32, top)
    }

    /// Place a float in a local text-float flow. Unlike top-level page floats,
    /// a right float can extend left of its containing block when its authored
    /// width is larger than that block.
    pub(crate) fn place_nested(
        &self,
        spec: Spec,
        clear: Clear,
        width: u32,
        mut y: f32,
    ) -> (i32, f32) {
        // Later floats cannot start above earlier ones. A float's own
        // clearance moves that float and leaves the main text cursor alone.
        for rect in &self.boxes {
            y = y.max(rect.top);
            if clear.applies(rect.side) {
                y = y.max(rect.bottom);
            }
        }
        loop {
            let (left, right, next) = bounds(self.boxes.iter(), y, 0.0, width);
            if right.saturating_sub(left) >= spec.width || next.is_none() {
                let x = match spec.side {
                    Side::Left => i64::from(left),
                    Side::Right => i64::from(right) - i64::from(spec.width),
                }
                .clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
                return (x, y);
            }
            // At this point every earlier float has already started.
            // The available interval can only grow as rectangles end.
            y = next.unwrap();
        }
    }

    pub(crate) fn record(
        &mut self,
        spec: Spec,
        left: u32,
        top: f32,
        bottom: f32,
    ) -> Result<(), TooManyFloats> {
        if self.boxes.len() == MAX_ACTIVE_FLOATS {
            return Err(TooManyFloats);
        }
        self.boxes.push(Footprint {
            side: spec.side,
            edge: if spec.side == Side::Left {
                left + spec.width
            } else {
                left
            },
            top,
            bottom,
            scope_end: spec.scope_end,
        });
        Ok(())
    }

    pub(crate) fn finish(&self, y: f32) -> f32 {
        self.boxes.iter().fold(y, |end, rect| end.max(rect.bottom))
    }

    /// This flow seen from a column starting at `left` with `width`: floats
    /// keep their place on the page, measured from the column's edge.
    fn shifted(&self, left: u32, width: u32) -> Flow {
        Flow {
            boxes: self
                .boxes
                .iter()
                .map(|rect| Footprint {
                    edge: match rect.side {
                        Side::Left => rect.edge.saturating_sub(left).min(width),
                        Side::Right => rect.edge.saturating_sub(left).min(width),
                    },
                    ..*rect
                })
                .collect(),
        }
    }

    /// The contour for text in an indented column (a blockquote), so it wraps
    /// beside chapter floats instead of clearing them, as in CREngine.
    pub(crate) fn contour_within(
        &self,
        origin: f32,
        left: u32,
        width: u32,
        min_width: f32,
    ) -> Option<Contour> {
        if left == 0 {
            return self.contour(origin, width, min_width);
        }
        self.shifted(left, width).contour(origin, width, min_width)
    }

    /// Place a float inside a containing block that starts at `left`, in
    /// page coordinates.
    pub(crate) fn place_within(
        &self,
        spec: Spec,
        clear: Clear,
        left: u32,
        width: u32,
        y: f32,
    ) -> (u32, f32) {
        if left == 0 {
            return self.place(spec, clear, width, y);
        }
        let (x, top) = self.shifted(left, width).place(spec, clear, width, y);
        (x.saturating_add(left), top)
    }

    /// Move this local flow's floats into `outer`, shifted by the local
    /// origin, so blocks after the owner keep wrapping beside them (CREngine
    /// lets a picture floated inside one paragraph reach into the next).
    pub(crate) fn carry_into(
        &self,
        outer: &mut Flow,
        left: u32,
        top: f32,
    ) -> Result<(), TooManyFloats> {
        for rect in &self.boxes {
            if outer.boxes.len() == MAX_ACTIVE_FLOATS {
                return Err(TooManyFloats);
            }
            outer.boxes.push(Footprint {
                edge: rect.edge.saturating_add(left),
                top: rect.top + top,
                bottom: rect.bottom + top,
                ..*rect
            });
        }
        Ok(())
    }

    pub(crate) fn contour(&self, origin: f32, width: u32, min_width: f32) -> Option<Contour> {
        let mut exact = [None; EXACT_CONTOURS];
        let mut count = 0;
        let mut merged: [Option<Footprint>; 2] = [None; 2];
        for &rect in self.boxes.iter().filter(|rect| rect.bottom > origin) {
            if let Some(slot) = exact.get_mut(count) {
                *slot = Some(rect);
            }
            count += 1;
            let edge = merged[rect.side as usize].get_or_insert(Footprint {
                top: origin,
                ..rect
            });
            edge.edge = match rect.side {
                Side::Left => edge.edge.max(rect.edge),
                Side::Right => edge.edge.min(rect.edge),
            };
            edge.bottom = edge.bottom.max(rect.bottom);
        }
        if count == 0 {
            return None;
        }
        if count > EXACT_CONTOURS {
            exact = [None; EXACT_CONTOURS];
            exact[..merged.len()].copy_from_slice(&merged);
        }
        Some(Contour {
            boxes: exact,
            origin,
            width,
            min_width,
        })
    }
}

fn bounds<'a>(
    footprints: impl Iterator<Item = &'a Footprint>,
    y: f32,
    strut: f32,
    width: u32,
) -> (u32, u32, Option<f32>) {
    let mut left = 0;
    let mut right = width;
    let mut next = None;
    for rect in footprints {
        if rect.bottom > y && rect.top <= y + strut {
            match rect.side {
                Side::Left => left = left.max(rect.edge),
                Side::Right => right = right.min(rect.edge),
            }
            next = Some(next.map_or(rect.bottom, |previous: f32| previous.min(rect.bottom)));
        }
    }
    (left, right, next)
}

#[derive(Clone, Copy)]
pub(crate) struct Contour {
    boxes: [Option<Footprint>; EXACT_CONTOURS],
    origin: f32,
    width: u32,
    min_width: f32,
}

impl Contour {
    pub(crate) fn left_initial(width: u32, edge: u32, height: f32) -> Self {
        Self::initial(width, Side::Left, edge, height)
    }

    pub(crate) fn right_initial(width: u32, edge: u32, height: f32) -> Self {
        Self::initial(width, Side::Right, edge, height)
    }

    /// Combine independent local exclusions, such as a detached initial and
    /// raster floats inside the same text box. When their exact rectangles do
    /// not fit the bounded contour table, retain a conservative per-side
    /// envelope so text never paints through either exclusion.
    pub(crate) fn combine(self, other: Self) -> Option<Self> {
        if self.width != other.width || (self.origin - other.origin).abs() > 0.001 {
            return None;
        }

        let mut footprints = [None; EXACT_CONTOURS * 2];
        let mut count = 0;
        for footprint in self.boxes.iter().chain(other.boxes.iter()).flatten() {
            footprints[count] = Some(*footprint);
            count += 1;
        }
        let mut boxes = [None; EXACT_CONTOURS];
        if count <= EXACT_CONTOURS {
            boxes[..count].copy_from_slice(&footprints[..count]);
        } else {
            let mut merged: [Option<Footprint>; 2] = [None; 2];
            for footprint in footprints[..count].iter().flatten().copied() {
                let edge = merged[footprint.side as usize].get_or_insert(Footprint {
                    top: self.origin,
                    ..footprint
                });
                edge.edge = match footprint.side {
                    Side::Left => edge.edge.max(footprint.edge),
                    Side::Right => edge.edge.min(footprint.edge),
                };
                edge.bottom = edge.bottom.max(footprint.bottom);
            }
            boxes[..merged.len()].copy_from_slice(&merged);
        }

        Some(Self {
            boxes,
            origin: self.origin,
            width: self.width,
            min_width: self.min_width.max(other.min_width),
        })
    }

    fn initial(width: u32, side: Side, inset: u32, height: f32) -> Self {
        let mut boxes = [None; EXACT_CONTOURS];
        boxes[0] = Some(Footprint {
            side,
            edge: match side {
                Side::Left => inset,
                Side::Right => width.saturating_sub(inset),
            },
            top: 0.0,
            bottom: height,
            scope_end: usize::MAX,
        });
        Self {
            boxes,
            origin: 0.0,
            width,
            min_width: 0.0,
        }
    }

    pub(crate) fn for_line(self, mut local_y: f64, strut: f32) -> (f64, f32, f32) {
        loop {
            let (start, end, next) = bounds(
                self.boxes.iter().flatten(),
                self.origin + local_y as f32,
                strut,
                self.width,
            );
            let span = end.saturating_sub(start) as f32;
            if span >= self.min_width || next.is_none() {
                return (local_y, start as f32, span);
            }
            local_y = f64::from(next.unwrap() - self.origin).max(local_y + 0.001);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Anchor, Engine, Probe, Renderer, selection::HighlightRect};
    use base64::Engine as _;

    #[test]
    fn floated_image_minimum_width_is_applied_before_the_maximum_cap() {
        let settings = Settings::default();
        let mut style = Style {
            image_min_width: Some(crate::book_style::CssLength::Pixels(120.0)),
            image_max_width: Some(ImageLength::Pixels(160.0)),
            ..Style::default()
        };
        let minimum = image_min_width(&style, 400, settings, None);
        assert_eq!(minimum, Some(120.0));
        assert_eq!(
            float_dimensions(
                &style,
                400,
                20.0,
                BoxEdges::default(),
                Some(96.0),
                minimum,
                None
            )
            .map(|(content, _, _)| content),
            Some(120)
        );

        style.image_max_width = Some(ImageLength::Pixels(100.0));
        let minimum = image_min_width(&style, 400, settings, None);
        assert_eq!(
            float_dimensions(
                &style,
                400,
                20.0,
                BoxEdges::default(),
                Some(96.0),
                minimum,
                None
            )
            .map(|(content, _, _)| content),
            Some(100),
            "a conflicting minimum must not override the renderer's maximum cap"
        );
    }

    #[test]
    fn intrinsic_image_constraints_resolve_float_width_and_box_geometry() {
        let source = crate::source::Source::parse(
            "<html><body><p>before <img id='float' src='page.png'/> after</p></body></html>",
        )
        .unwrap();
        let image = &source.blocks[0].images[0];
        let settings = Settings {
            height: 800,
            font_size: 40.0,
            ..Settings::default()
        };
        let style = Style {
            image_height: Some(ImageLength::Pixels(96.0)),
            ..Style::default()
        };
        assert!(simple_float_image_width_constraints(
            &style,
            image,
            Some((96.0, 48.0)),
            None,
        ));
        assert_eq!(
            simple_shared_image_target_width(
                image,
                &style,
                400,
                settings,
                Some((96.0, 48.0)),
                None,
            ),
            Some(192.0)
        );
        let padded_edges = BoxEdges {
            padding: [5, 8, 5, 8],
            ..BoxEdges::default()
        };
        assert_eq!(
            float_dimensions(&style, 400, 20.0, padded_edges, Some(192.0), None, None,),
            Some((192, 208, 208)),
            "content-box image width stays intrinsic while its padded border box shapes text"
        );

        let capped = Style {
            image_max_height: Some(ImageLength::Pixels(24.0)),
            ..Style::default()
        };
        assert_eq!(
            simple_shared_image_target_width(
                image,
                &capped,
                400,
                settings,
                Some((96.0, 48.0)),
                None,
            ),
            Some(48.0)
        );

        let percentage_height = Style {
            image_height: Some(ImageLength::Fraction(0.25)),
            ..Style::default()
        };
        assert!(!image_has_height_constraint(
            &percentage_height,
            Some(image),
            None,
        ));
        assert_eq!(
            simple_shared_image_target_width(
                image,
                &percentage_height,
                400,
                settings,
                Some((96.0, 48.0)),
                None,
            ),
            Some(96.0),
            "a float's percentage height is ignored without a definite containing height"
        );
        let percentage_height_bounds = Style {
            image_max_height: Some(ImageLength::Fraction(0.4)),
            min_height: Some(ImageLength::Fraction(0.2)),
            ..Style::default()
        };
        assert!(!image_has_height_constraint(
            &percentage_height_bounds,
            Some(image),
            None,
        ));

        let mut containing_styles = vec![Style::default(); source.elements.len()];
        let containing_block = source.elements[image.element].parent.unwrap();
        containing_styles[containing_block].display = Display::Block;
        containing_styles[containing_block].image_height = Some(ImageLength::Pixels(200.0));
        let containing_height = definite_image_percentage_height(
            &source,
            &containing_styles,
            image.element,
            400,
            settings,
        );
        assert_eq!(containing_height, Some(200));
        assert!(image_has_height_constraint(
            &percentage_height,
            Some(image),
            containing_height,
        ));
        assert_eq!(
            simple_shared_image_target_width(
                image,
                &percentage_height,
                400,
                settings,
                Some((96.0, 48.0)),
                containing_height,
            ),
            Some(100.0),
            "a float's percentage height resolves against its explicit containing-block height"
        );

        let metadata_source =
            Source::parse(r#"<html><body><p><img src="x" width="96"/></p></body></html>"#).unwrap();
        let metadata_image = &metadata_source.blocks[0].images[0];
        let width_floor_with_ignored_height_cap = Style {
            image_min_width: Some(crate::book_style::CssLength::Pixels(120.0)),
            image_max_height: Some(ImageLength::Fraction(0.4)),
            ..Style::default()
        };
        assert!(simple_float_image_width_constraints(
            &width_floor_with_ignored_height_cap,
            metadata_image,
            None,
            None,
        ));
        assert_eq!(
            float_dimensions(
                &width_floor_with_ignored_height_cap,
                400,
                20.0,
                BoxEdges::default(),
                metadata_image.width,
                image_min_width(&width_floor_with_ignored_height_cap, 400, settings, None),
                None,
            ),
            Some((120, 120, 120)),
            "an ignored percentage max-height does not block a resolved min-width"
        );
        let width_floor_with_ignored_min_height = Style {
            image_min_width: Some(crate::book_style::CssLength::Pixels(120.0)),
            min_height: Some(ImageLength::Fraction(0.2)),
            ..Style::default()
        };
        assert!(simple_float_image_width_constraints(
            &width_floor_with_ignored_min_height,
            metadata_image,
            None,
            None,
        ));
        assert_eq!(
            float_dimensions(
                &width_floor_with_ignored_min_height,
                400,
                20.0,
                BoxEdges::default(),
                metadata_image.width,
                image_min_width(&width_floor_with_ignored_min_height, 400, settings, None),
                None,
            ),
            Some((120, 120, 120)),
            "an ignored percentage min-height does not block a resolved min-width"
        );

        let raised = Style {
            min_height: Some(ImageLength::Pixels(96.0)),
            ..Style::default()
        };
        assert_eq!(
            simple_shared_image_target_width(
                image,
                &raised,
                400,
                settings,
                Some((96.0, 48.0)),
                None,
            ),
            Some(192.0)
        );

        let font_relative_minimum = Style {
            min_height: Some(ImageLength::Em(2.4)),
            ..Style::default()
        };
        assert_eq!(
            simple_shared_image_target_width(
                image,
                &font_relative_minimum,
                400,
                settings,
                Some((96.0, 48.0)),
                None,
            ),
            Some(192.0),
            "em min-height resolves against the image's computed font size"
        );

        let cross_axis = Style {
            image_min_width: Some(crate::book_style::CssLength::Pixels(120.0)),
            image_max_height: Some(ImageLength::Pixels(24.0)),
            ..Style::default()
        };
        assert!(simple_float_image_width_constraints(
            &cross_axis,
            image,
            Some((96.0, 48.0)),
            None,
        ));
        assert_eq!(
            simple_shared_image_target_width(
                image,
                &cross_axis,
                400,
                settings,
                Some((96.0, 48.0)),
                None,
            ),
            Some(120.0),
            "intrinsic sizing resolves the admitted minimum-width/maximum-height pair"
        );

        let authored_cross_axis = Style {
            image_width: Some(ImageLength::Pixels(80.0)),
            image_min_width: Some(crate::book_style::CssLength::Pixels(120.0)),
            image_max_height: Some(ImageLength::Pixels(24.0)),
            ..Style::default()
        };
        assert!(simple_float_image_width_constraints(
            &authored_cross_axis,
            image,
            Some((96.0, 48.0)),
            None,
        ));
        let target_width = simple_shared_image_target_width(
            image,
            &authored_cross_axis,
            400,
            settings,
            Some((96.0, 48.0)),
            None,
        );
        assert_eq!(target_width, Some(120.0));
        assert_eq!(
            float_dimensions(
                &authored_cross_axis,
                400,
                20.0,
                BoxEdges::default(),
                Some(80.0),
                Some(120.0),
                target_width,
            ),
            Some((120, 120, 120)),
            "the shared sizer's cross-axis width overrides the authored width floor"
        );

        let border_box = Style {
            box_sizing: BoxSizing::BorderBox,
            image_height: Some(ImageLength::Pixels(96.0)),
            padding: [crate::book_style::CssLength::Pixels(8.0); 2],
            vertical_padding: [crate::book_style::CssLength::Pixels(5.0); 2],
            ..Style::default()
        };
        assert_eq!(
            simple_shared_image_target_width(
                image,
                &border_box,
                400,
                settings,
                Some((96.0, 48.0)),
                None,
            ),
            Some(188.0),
            "border-box height resolves to content dimensions, then includes horizontal insets"
        );
        let border_edges = float_box_edges_with_settings(&border_box, 400, settings).unwrap();
        assert_eq!(
            crate::parley_layout::floated_image_target_size(
                image,
                settings,
                &border_box,
                400,
                (96, 48),
                border_edges,
                None,
            ),
            Some((172, 86)),
            "raster sizing uses the same border-box content dimensions as float placement"
        );
        assert_eq!(
            float_dimensions(
                &border_box,
                400,
                settings.styled_font(border_box.size_scale),
                border_edges,
                Some(96.0),
                None,
                Some(188.0),
            ),
            Some((172, 188, 188)),
            "float footprint retains CSS border-box width while image paints within its content box"
        );

        let border_box_cross_axis = Style {
            box_sizing: BoxSizing::BorderBox,
            image_min_width: Some(crate::book_style::CssLength::Pixels(120.0)),
            image_max_height: Some(ImageLength::Pixels(24.0)),
            padding: [crate::book_style::CssLength::Pixels(8.0); 2],
            vertical_padding: [crate::book_style::CssLength::Pixels(5.0); 2],
            ..Style::default()
        };
        let cross_edges =
            float_box_edges_with_settings(&border_box_cross_axis, 400, settings).unwrap();
        assert_eq!(
            crate::parley_layout::floated_image_target_size(
                image,
                settings,
                &border_box_cross_axis,
                400,
                (96, 48),
                cross_edges,
                None,
            ),
            Some((104, 14)),
            "cross-axis minimum and maximum constrain the image content box"
        );
        assert_eq!(
            simple_shared_image_target_width(
                image,
                &border_box_cross_axis,
                400,
                settings,
                Some((96.0, 48.0)),
                None,
            ),
            Some(120.0),
            "cross-axis target restores horizontal insets for the float border box"
        );
    }

    #[test]
    fn authored_image_dimensions_resolve_nested_fixed_size_without_probe() {
        let source = crate::source::Source::parse(
            "<html><body><p>before <img id='float' width='144' height='96' src='page.png'/> after</p></body></html>",
        )
        .unwrap();
        let image = &source.blocks[0].images[0];
        let settings = Settings {
            height: 800,
            font_size: 40.0,
            ..Settings::default()
        };
        let style = Style {
            image_width: Some(ImageLength::Pixels(84.0)),
            image_height: Some(ImageLength::Pixels(150.0)),
            ..Style::default()
        };

        assert!(image_has_height_constraint(&style, Some(image), None));
        assert!(simple_float_image_width_constraints(
            &style, image, None, None,
        ));
        let target_width =
            simple_shared_image_target_width(image, &style, 400, settings, None, None);
        assert_eq!(target_width, Some(84.0));
        assert_eq!(
            float_dimensions(
                &style,
                400,
                settings.font_size,
                BoxEdges::default(),
                image.width,
                None,
                target_width,
            ),
            Some((84, 84, 84)),
            "definite HTML and CSS axes do not need an intrinsic raster probe"
        );
    }

    #[test]
    fn logical_clear_sides_resolve_against_block_direction() {
        let start = Clear::parse("inline-start").unwrap();
        let end = Clear::parse("inline-end").unwrap();

        assert_eq!(start.resolve(parley::BaseDirection::Ltr).0, 1);
        assert_eq!(end.resolve(parley::BaseDirection::Ltr).0, 2);
        assert_eq!(start.resolve(parley::BaseDirection::Rtl).0, 2);
        assert_eq!(end.resolve(parley::BaseDirection::Rtl).0, 1);
        assert_eq!(start.resolve(parley::BaseDirection::Auto).0, 1);
        assert_eq!(end.resolve(parley::BaseDirection::Auto).0, 2);
    }

    #[test]
    fn logical_float_sides_resolve_against_block_direction() {
        use FloatSide::{InlineEnd, InlineStart, Left, Right};

        assert_eq!(Left.resolve(parley::BaseDirection::Rtl), Side::Left);
        assert_eq!(Right.resolve(parley::BaseDirection::Rtl), Side::Right);
        assert_eq!(InlineStart.resolve(parley::BaseDirection::Ltr), Side::Left);
        assert_eq!(InlineEnd.resolve(parley::BaseDirection::Ltr), Side::Right);
        assert_eq!(InlineStart.resolve(parley::BaseDirection::Rtl), Side::Right);
        assert_eq!(InlineEnd.resolve(parley::BaseDirection::Rtl), Side::Left);
    }

    #[test]
    fn combined_contours_keep_both_an_initial_and_a_raster_float_excluded() {
        let initial = Contour::left_initial(100, 20, 30.0);
        let float = Contour::right_initial(100, 30, 20.0);
        let combined = initial.combine(float).unwrap();

        assert_eq!(combined.for_line(0.0, 10.0), (0.0, 20.0, 50.0));
        assert_eq!(combined.for_line(30.0, 10.0), (30.0, 0.0, 100.0));
    }

    #[test]
    fn combined_contours_compact_more_than_five_boxes_by_side() {
        let make = |side, edge, bottom| {
            Some(Footprint {
                side,
                edge,
                top: 0.0,
                bottom,
                scope_end: usize::MAX,
            })
        };
        let contour = Contour {
            boxes: [
                make(Side::Left, 10, 10.0),
                make(Side::Right, 90, 12.0),
                make(Side::Left, 20, 16.0),
                make(Side::Right, 80, 18.0),
                make(Side::Left, 15, 20.0),
            ],
            origin: 0.0,
            width: 100,
            min_width: 0.0,
        };
        let other = Contour::right_initial(100, 25, 24.0);
        let combined = contour.combine(other).unwrap();

        assert_eq!(combined.for_line(0.0, 10.0), (0.0, 20.0, 55.0));
        assert_eq!(combined.for_line(24.0, 10.0), (24.0, 0.0, 100.0));
    }

    #[test]
    fn combined_contours_reject_different_local_widths() {
        assert!(
            Contour::left_initial(100, 20, 30.0)
                .combine(Contour::right_initial(99, 20, 30.0))
                .is_none()
        );
    }

    #[test]
    fn logical_clear_is_resolved_before_float_planning() {
        for (direction, expected) in [("ltr", "left"), ("rtl", "right")] {
            let source = crate::source::Source::parse(&format!(
                "<html><body style='direction:{direction}'><div style='float:left;width:30%;height:80px'>Float</div><p id='clear' style='direction:{};clear:inline-start'>Cleared text</p></body></html>",
                if direction == "ltr" { "rtl" } else { "ltr" }
            ))
            .unwrap();
            let mut book =
                crate::Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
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
            let plan = Plan::prepare(&source, &styles, settings(FloatMode::ContentHeight)).unwrap();
            let block = source
                .blocks
                .iter()
                .position(|block| block.text.contains("Cleared text"))
                .unwrap();
            assert_eq!(plan.clears[block], Clear::parse(expected).unwrap());
        }
    }

    #[test]
    fn logical_float_is_resolved_before_float_planning() {
        for (direction, expected) in [("ltr", Side::Left), ("rtl", Side::Right)] {
            let source = crate::source::Source::parse(&format!(
                "<html><body style='direction:{direction}'><div id='float' style='direction:{};float:inline-start;width:30%;height:80px'>Floating text</div><p>Neighbor text.</p></body></html>",
                if direction == "ltr" { "rtl" } else { "ltr" }
            ))
            .unwrap();
            let mut book =
                crate::Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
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
            let plan = Plan::prepare(&source, &styles, settings(FloatMode::ContentHeight)).unwrap();
            let block = source
                .blocks
                .iter()
                .position(|block| block.text.contains("Floating text"))
                .unwrap();
            assert_eq!(plan.floats[block].unwrap().side, expected);
        }
    }

    #[test]
    fn simple_float_boxes_reject_unmodeled_horizontal_margins() {
        let style = crate::book_style::Style {
            horizontal_margin: [
                BoxMargin::Length(crate::book_style::CssLength::Pixels(1.0)),
                BoxMargin::default(),
            ],
            ..crate::book_style::Style::default()
        };
        assert!(!simple_box(
            &style,
            600,
            Settings {
                font_size: 40.0,
                ..Settings::default()
            }
        ));
    }

    #[test]
    fn simple_text_float_candidates_are_not_limited_to_a_tag_allowlist() {
        let source = crate::source::Source::parse(
            "<html><body><article id='float' style='float:left;width:30%;height:80px;margin:0;padding:0;background:#ddd'>Floating label</article><p>Neighbor text wraps beside the article.</p></body></html>",
        )
        .unwrap();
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
        let plan = Plan::prepare(&source, &styles, settings(FloatMode::ContentHeight)).unwrap();
        let owner = source
            .elements
            .iter()
            .position(|element| element.id.as_deref() == Some("float"))
            .unwrap();
        let block = source
            .blocks
            .iter()
            .position(|block| block.text.contains("Floating label"))
            .unwrap();
        assert_eq!(plan.floats[block].unwrap().owner, owner);
    }

    #[test]
    fn single_block_text_float_can_wrap_multiple_leading_sized_nested_image_floats() {
        let source = crate::source::Source::parse(
            "<html><body><div id='outer' style='float:left;width:60%;margin:0;padding:0'><img id='inner-right' src='diagram-right.png' style='float:right;width:25%;margin:0;padding:0'/><img id='inner-left' src='diagram-left.png' style='float:left;width:20%;margin:0;padding:0'/>Opening text wraps beside the nested images.</div></body></html>",
        )
        .unwrap();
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
        let outer = source
            .elements
            .iter()
            .position(|element| element.id.as_deref() == Some("outer"))
            .unwrap();
        let inner_right = source
            .elements
            .iter()
            .position(|element| element.id.as_deref() == Some("inner-right"))
            .unwrap();
        let inner_left = source
            .elements
            .iter()
            .position(|element| element.id.as_deref() == Some("inner-left"))
            .unwrap();
        let block = source
            .blocks
            .iter()
            .position(|block| block.text.contains("Opening text"))
            .unwrap();
        let plan = Plan::prepare(&source, &styles, settings(FloatMode::ContentHeight))
            .expect("the outer text float should enter float planning");
        let outer_spec = plan.floats[block].expect("the text block should retain its outer float");
        let nested = &plan.nested_images[block];

        assert_eq!(outer_spec.owner, outer);
        assert_eq!(nested.len(), 2);
        assert_eq!(nested[0].owner, inner_right);
        assert_eq!(nested[0].side, Side::Right);
        assert_eq!(nested[1].owner, inner_left);
        assert_eq!(nested[1].side, Side::Left);
        assert!(nested[0].width < outer_spec.content_width);
        assert!(nested[1].width < outer_spec.content_width);
    }

    #[test]
    fn wide_text_and_image_floats_admit_full_line_contours() {
        let width = settings(FloatMode::ContentHeight).text_width();
        for (markup, text_float) in [
            (
                "<article id='wide' style='float:left;width:90%;height:80px;margin:0;padding:0'>Wide label</article><p>Following text wraps below the wide float.</p>",
                true,
            ),
            (
                "<p><img id='wide' src='diagram.png' style='float:right;width:90%;height:80px;margin:0;padding:0'/></p><p>Following text wraps below the wide image.</p>",
                false,
            ),
        ] {
            let source =
                crate::source::Source::parse(&format!("<html><body>{markup}</body></html>"))
                    .unwrap();
            let mut book =
                crate::Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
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
            let owner = source
                .elements
                .iter()
                .position(|element| element.id.as_deref() == Some("wide"))
                .unwrap();
            let plan = Plan::prepare(&source, &styles, settings(FloatMode::ContentHeight))
                .expect("the wide candidate should enter float planning");
            let block = source
                .blocks
                .iter()
                .position(|block| {
                    if text_float {
                        block.text.contains("Wide label")
                    } else {
                        block.images.iter().any(|image| image.element == owner)
                    }
                })
                .unwrap();
            let spec = plan.floats[block].expect("wide text and image floats are supported");
            assert!(spec.width > width * 3 / 4);
            assert!(spec.width <= width);

            let mut flow = Flow::default();
            let (left, top) = flow.place(spec, Clear::default(), width, 0.0);
            flow.record(spec, left, top, top + 80.0).unwrap();
            let contour = flow
                .contour(
                    0.0,
                    width,
                    settings(FloatMode::ContentHeight).font_size * 4.0,
                )
                .unwrap();
            let (line_y, available_x, available_width) = contour.for_line(0.0, 20.0);
            assert!(
                line_y >= 80.0,
                "the narrow residual column moves text below"
            );
            assert_eq!(available_x, 0.0);
            assert_eq!(available_width, width as f32);
        }
    }

    #[test]
    fn publisher_height_float_can_exceed_half_the_viewport() {
        let source = crate::source::Source::parse(
            "<html><body><article id='tall' style='float:left;width:30%;height:1000px;margin:0;padding:0'>Tall float</article><p>Following text.</p></body></html>",
        )
        .unwrap();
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
        let settings = settings(FloatMode::PublisherHeight);
        let plan = Plan::prepare(&source, &styles, settings)
            .expect("the tall float remains in the bounded plan");
        let block = source
            .blocks
            .iter()
            .position(|block| block.text.contains("Tall float"))
            .unwrap();
        let spec = plan.floats[block].expect("publisher height above half a page is retained");
        assert_eq!(spec.publisher_height, Some(1000.0));

        let mut flow = Flow::default();
        let (left, top) = flow.place(spec, Clear::default(), settings.text_width(), 0.0);
        flow.record(spec, left, top, top + spec.publisher_height.unwrap())
            .unwrap();
        assert_eq!(flow.finish(0.0), 1000.0);
    }

    #[test]
    fn bounded_text_float_includes_margin_padding_and_border_in_its_outer_box() {
        let source = crate::source::Source::parse(
            "<html><body><article id='float' style='float:left;width:30%;height:80px;margin:5px 7px 9px 11px;padding:4px 8px;border:2px solid;background-color:#ddd'>Floating label</article><p>Neighbor text wraps beside the article.</p></body></html>",
        )
        .unwrap();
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
        let plan = Plan::prepare(&source, &styles, settings(FloatMode::ContentHeight)).unwrap();
        let owner = source
            .elements
            .iter()
            .position(|element| element.id.as_deref() == Some("float"))
            .unwrap();
        let block = source
            .blocks
            .iter()
            .position(|block| block.text.contains("Floating label"))
            .unwrap();
        let spec = plan.floats[block].expect("the bounded text float should be admitted");
        assert_eq!(spec.owner, owner);
        assert_eq!(spec.edges.margin, [5, 7, 9, 11]);
        assert_eq!(spec.edges.padding, [4, 8, 4, 8]);
        assert_eq!(spec.edges.borders.map(|edge| edge.width), [2; 4]);
        assert!(spec.width > spec.content_width);
        assert!((20..=21).contains(&(spec.box_width - spec.content_width)));
        assert_eq!(spec.width - spec.box_width, 18);
        assert_eq!(fills(spec, 20, 10.0, 90.0).len(), 5);
    }

    #[test]
    fn bounded_text_float_keeps_signed_margins_in_the_margin_box() {
        let source = crate::source::Source::parse(
            "<html><body><article id='float' style='float:left;width:30%;height:80px;margin:-5px -7px -9px -11px;padding:4px 8px;border:2px solid;background-color:#ddd'>Floating label</article><p>Neighbor text wraps beside the article.</p></body></html>",
        )
        .unwrap();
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
        let plan = Plan::prepare(&source, &styles, settings(FloatMode::ContentHeight)).unwrap();
        let block = source
            .blocks
            .iter()
            .position(|block| block.text.contains("Floating label"))
            .unwrap();
        let spec = plan.floats[block].expect("signed margins stay on the bounded float path");
        assert_eq!(spec.edges.margin, [-5, -7, -9, -11]);
        assert!(spec.width < spec.box_width);
        assert_eq!(spec.edges.content_left(20), 19);
        assert_eq!(fills(spec, 20, 10.0, 90.0).len(), 5);
    }

    #[test]
    fn bounded_text_float_can_contain_multiple_simple_images() {
        let source = crate::source::Source::parse(
            "<html><body><section><div id='float' style='float:left;width:35%;height:90px;margin:0;padding:0'><p style='margin:0;padding:0'>A simple card with <img src='diagram-a.png' style='width:40%;margin:0;padding:0'/> two <img src='diagram-b.png' style='width:25%;margin:0;padding:0'/> illustrations.</p></div><p>Neighbor text follows the float.</p></section></body></html>",
        )
        .unwrap();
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
        let plan = Plan::prepare(&source, &styles, settings(FloatMode::ContentHeight)).unwrap();
        let owner = source
            .elements
            .iter()
            .position(|element| element.id.as_deref() == Some("float"))
            .unwrap();
        let block = source
            .blocks
            .iter()
            .position(|block| block.images.len() == 2 && !block.text.is_empty())
            .unwrap();
        assert_eq!(plan.floats[block].unwrap().owner, owner);
    }

    #[test]
    fn bounded_multi_block_text_float_keeps_simple_inline_images() {
        let source = crate::source::Source::parse(
            "<html><body><section><div id='float' style='float:left;width:35%;margin:0;padding:0'><p style='margin:0;padding:0'>A card with <a href='target.xhtml#figure'><span><img src='diagram-a.png' style='width:40%;margin:0;padding:0'/></span></a> one illustration.</p><p style='margin:0;padding:0'>The card continues in another paragraph.</p></div><p>Neighbor text follows the float.</p></section></body></html>",
        )
        .unwrap();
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
        let plan = Plan::prepare(&source, &styles, settings(FloatMode::ContentHeight)).unwrap();
        let owner = source
            .elements
            .iter()
            .position(|element| element.id.as_deref() == Some("float"))
            .unwrap();
        let first = source
            .blocks
            .iter()
            .position(|block| block.text.contains("A card with"))
            .unwrap();
        let spec =
            plan.floats[first].expect("simple multi-paragraph float with an image is admitted");
        assert_eq!(spec.owner, owner);
        assert_eq!(spec.content_end, first + 2);
        assert_eq!(source.blocks[first].images.len(), 1);
        let flow = crate::flow_view::ChapterFlow::from_styles(&source, &styles).unwrap();
        let contents =
            crate::parley_layout::note_inline::float_contents(&source, &styles, &flow, &plan)
                .unwrap();
        assert_eq!(contents[&first].images.len(), 1);
        assert_eq!(
            contents[&first].images[0].1.link.as_deref(),
            Some("target.xhtml#figure")
        );
        assert_eq!(contents[&first].end_index, first + 2);
    }

    #[test]
    fn bounded_multi_block_text_float_keeps_inside_list_markers() {
        let source = crate::source::Source::parse(
            "<html><body><section><div id='float' style='float:left;width:35%;margin:0;padding:0'><ul style='margin:0;padding:0;list-style-type:decimal'><li style='list-style-position:inside'>First list entry.</li><li style='list-style-position:inside'>Second list entry.</li></ul></div><p>Neighbor text follows the float.</p></section></body></html>",
        )
        .unwrap();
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
        let plan = Plan::prepare(&source, &styles, settings(FloatMode::ContentHeight)).unwrap();
        let first = source
            .blocks
            .iter()
            .position(|block| block.text.contains("First list entry"))
            .unwrap();
        let spec = plan.floats[first]
            .expect("inside-marker list items should remain in a simple text float");
        assert_eq!(spec.content_end, first + 2);

        let flow = crate::flow_view::ChapterFlow::from_styles(&source, &styles).unwrap();
        let contents =
            crate::parley_layout::note_inline::float_contents(&source, &styles, &flow, &plan)
                .unwrap();
        let fragment = &contents[&first];
        assert!(fragment.layout.text.contains("1.\u{a0}First list entry"));
        assert!(fragment.layout.text.contains("2.\u{a0}Second list entry"));
        assert_eq!(
            fragment
                .layout
                .source_location(0, crate::flow_projection::Affinity::After),
            None
        );
    }

    #[test]
    fn bounded_multi_block_text_float_keeps_source_mapped_ruby() {
        let source = crate::source::Source::parse(
            "<html><body><section><div id='float' style='float:left;width:40%;margin:0;padding:0'><p style='margin:0;padding:0'>A card with <ruby id='first'>Harbor<rt>port</rt></ruby> text.</p><p style='margin:0;padding:0'>The second <ruby id='second'>Beacon<rt>light</rt></ruby> paragraph.</p></div><p>Neighbor text follows the float.</p></section></body></html>",
        )
        .unwrap();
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
        let plan = Plan::prepare(&source, &styles, settings(FloatMode::ContentHeight)).unwrap();
        let first = source
            .blocks
            .iter()
            .position(|block| block.text.contains("Harbor"))
            .unwrap();
        let spec = plan.floats[first]
            .expect("bounded multi-paragraph text floats should admit inline ruby");
        assert_eq!(spec.content_end, first + 2);

        let flow = crate::flow_view::ChapterFlow::from_styles(&source, &styles).unwrap();
        let contents =
            crate::parley_layout::note_inline::float_contents(&source, &styles, &flow, &plan)
                .unwrap();
        let fragment = &contents[&first];
        assert_eq!(fragment.ruby.len(), 2);
        assert_eq!(fragment.block_breaks.len(), 1);
        let bases: Vec<_> = fragment
            .ruby
            .iter()
            .map(|ruby| fragment.layout.text.get(ruby.bytes.clone()).unwrap())
            .collect();
        assert!(bases[0].contains("Harbor"));
        assert!(bases[1].contains("Beacon"));
    }

    #[test]
    fn bounded_multi_block_text_float_keeps_child_generated_pseudo_text() {
        let source = crate::source::Source::parse(
            "<html><head><style>#note::before { content:'Note: '; font-weight:bold }</style></head><body><section><div id='float' style='float:left;width:40%;margin:0;padding:0'><p style='margin:0;padding:0'>A card with a first paragraph.</p><p id='note' style='margin:0;padding:0'>The second paragraph carries a generated label.</p></div><p>Neighbor text follows the float.</p></section></body></html>",
        )
        .unwrap();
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
        let plan = Plan::prepare(&source, &styles, settings(FloatMode::ContentHeight)).unwrap();
        let first = source
            .blocks
            .iter()
            .position(|block| block.text.contains("first paragraph"))
            .unwrap();
        let spec = plan.floats[first]
            .expect("bounded text floats should admit supported child pseudo text");
        assert_eq!(spec.content_end, first + 2);

        let flow = crate::flow_view::ChapterFlow::from_styles(&source, &styles).unwrap();
        let contents =
            crate::parley_layout::note_inline::float_contents(&source, &styles, &flow, &plan)
                .unwrap();
        let fragment = &contents[&first];
        assert!(fragment.layout.text.contains("Note:"));
        assert_eq!(fragment.generated.len(), 1);
        assert!(fragment.generated[0].bytes.end <= fragment.layout.text.len());
    }

    #[test]
    fn bounded_multi_block_text_float_keeps_child_and_wrapper_backgrounds() {
        let source = crate::source::Source::parse(
            "<html><body><section><div id='float' style='float:left;width:35%;margin:0;padding:0'><section style='margin:0;padding:0;background:#aaa'><p style='margin:0;padding:0;background:#ddd'>A shaded first paragraph.</p><p style='margin:0;padding:0;background:#bbb'>A second shaded paragraph.</p></section></div><p>Neighbor text follows the float.</p></section></body></html>",
        )
        .unwrap();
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
        let first = source
            .blocks
            .iter()
            .position(|block| block.text.contains("shaded first"))
            .unwrap();
        let plan = Plan::prepare(&source, &styles, settings(FloatMode::ContentHeight)).unwrap();
        assert!(plan.floats[first].is_some());

        let flow = crate::flow_view::ChapterFlow::from_styles(&source, &styles).unwrap();
        let contents =
            crate::parley_layout::note_inline::float_contents(&source, &styles, &flow, &plan)
                .unwrap();
        let backgrounds = &contents[&first].backgrounds;
        assert_eq!(backgrounds.len(), 4);
        assert!(
            backgrounds
                .iter()
                .all(|background| !background.bytes.is_empty())
        );
        assert_eq!(backgrounds[0].gray, backgrounds[2].gray);
        assert_ne!(backgrounds[1].gray, backgrounds[3].gray);
    }

    #[test]
    fn bounded_multi_block_text_float_preserves_deep_shared_padded_border_wrappers() {
        let mut markup = String::from(
            "<html><body><section><div id='float' style='float:left;width:65%;margin:0;padding:0'>",
        );
        markup.push_str(
            "<section style='margin:5px 2px -4px 1px;padding:3px 4px;border:1px solid #111;background:#aaa'>",
        );
        for _ in 1..96 {
            markup.push_str(
                "<section style='margin:-2px -1px 3px 2px;padding:1px;border:1px solid #222;background:#bbb'>",
            );
        }
        markup.push_str(
            "<p style='margin:0;padding:0'>A framed first paragraph.</p><p style='margin:0;padding:0'>A framed second paragraph.</p>",
        );
        for _ in 0..96 {
            markup.push_str("</section>");
        }
        markup.push_str("</div><p>Neighbor text follows the float.</p></section></body></html>");
        let source = crate::source::Source::parse(&markup).unwrap();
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
        let first = source
            .blocks
            .iter()
            .position(|block| block.text.contains("framed first"))
            .unwrap();
        let mut layout_settings = settings(FloatMode::ContentHeight);
        layout_settings.block_margins = BlockMarginMode::CollapseNegative;
        let plan = Plan::prepare(&source, &styles, layout_settings).unwrap();
        let spec = plan.floats[first].expect("shared decorated wrapper should be admitted");
        let wrappers = plan
            .inner_wrappers
            .get(&first)
            .expect("wrapper geometry should remain attached to the float");
        assert_eq!(wrappers.len(), 96);
        assert_eq!(spec.content_width, wrappers.last().unwrap().content_width);
        assert!(wrappers[0].box_width > wrappers[0].content_width);
        assert!(wrappers[1].box_width > wrappers[1].content_width);
        assert_eq!(wrappers[0].edges.margin, [0, 2, 0, 1]);
        assert_eq!(wrappers[1].edges.margin, [0, -1, 0, 2]);
        assert_eq!(wrappers[31].edges.margin, [0, -1, 0, 2]);
        assert_eq!(wrappers[95].edges.margin, [0, -1, 0, 2]);
        assert_eq!(spec.child_margin_before, 5.0);
        assert_eq!(spec.child_margin_after, -4.0);
        assert_eq!(wrappers[0].child_margin_before, -2.0);
        assert_eq!(wrappers[0].child_margin_after, 3.0);
        assert_eq!(
            i64::from(wrappers[1].box_width)
                + i64::from(wrappers[1].edges.margin[1])
                + i64::from(wrappers[1].edges.margin[3]),
            i64::from(wrappers[0].content_width)
        );
        assert!(wrappers.iter().all(|wrapper| wrapper.edges.vertical() > 0));
        assert!(
            wrappers.iter().all(|wrapper| wrapper
                .edges
                .borders
                .iter()
                .any(|border| border.width > 0))
        );
        assert!(
            wrappers
                .iter()
                .all(|&wrapper| inner_wrapper_fills(wrapper, 20, 10.0, 120.0).len() >= 5)
        );
    }

    #[test]
    fn single_block_text_float_preserves_its_complete_decorated_wrapper() {
        let source = crate::source::Source::parse(
            "<html><body><section><div id='float' style='float:left;width:65%;margin:0;padding:0'><span id='wrapper' style='display:block;margin:0;padding:6px 8px;border:2px solid #222;background:#aaa'><p style='margin:0;padding:0'>A single wrapped paragraph stays inside its decorated float content box.</p></span></div><p>Neighbor text follows the float.</p></section></body></html>",
        )
        .unwrap();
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
        let wrapper = source
            .elements
            .iter()
            .position(|element| element.id.as_deref() == Some("wrapper"))
            .unwrap();
        let paragraph = source
            .blocks
            .iter()
            .position(|block| block.text.contains("single wrapped paragraph"))
            .unwrap();
        let plan = Plan::prepare(&source, &styles, settings(FloatMode::ContentHeight))
            .expect("the text float should have a bounded plan");
        let spec = plan.floats[paragraph]
            .expect("a complete single-block wrapper should retain text-float layout");
        let wrappers = plan
            .inner_wrappers
            .get(&paragraph)
            .expect("the wrapper geometry should be attached to the float");

        assert_eq!(wrappers.len(), 1);
        assert_eq!(wrappers[0].owner, wrapper);
        assert_eq!(wrappers[0].edges.padding, [6, 8, 6, 8]);
        assert!(wrappers[0].edges.borders.iter().all(|edge| edge.width == 2));
        assert_eq!(wrappers[0].gray, Some(0xaa));
        assert_eq!(spec.content_width, wrappers[0].content_width);
        assert!(wrappers[0].box_width > wrappers[0].content_width);
    }

    #[test]
    fn bounded_multi_block_text_float_retains_first_and_last_child_margins() {
        let source = crate::source::Source::parse(
            "<html><body><section><div id='float' style='float:left;width:35%;margin:0;padding:0'><p style='margin:13px 0 5px'>First paragraph.</p><p style='margin:7px 0 17px'>Last paragraph.</p></div><p>Neighbor text follows the float.</p></section></body></html>",
        )
        .unwrap();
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
        let first = source
            .blocks
            .iter()
            .position(|block| block.text.contains("First paragraph"))
            .unwrap();
        let mut settings = settings(FloatMode::ContentHeight);
        settings.block_margins = BlockMarginMode::Collapse;

        let plan = Plan::prepare(&source, &styles, settings).unwrap();
        let spec = plan.floats[first].expect("the bounded multi-block float should be admitted");
        assert_eq!(spec.child_margin_before, 13.0);
        assert_eq!(spec.child_margin_after, 17.0);
    }

    #[test]
    fn bounded_multi_block_text_float_composes_plain_wrapper_edge_margins() {
        let source = crate::source::Source::parse(
            "<html><body><section><div id='float' style='float:left;width:35%;margin:0;padding:0'><section style='margin:9px 0 21px;padding:0'><p style='margin:13px 0 5px'>First paragraph.</p><p style='margin:7px 0 17px'>Last paragraph.</p></section></div><p>Neighbor text follows the float.</p></section></body></html>",
        )
        .unwrap();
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
        let first = source
            .blocks
            .iter()
            .position(|block| block.text.contains("First paragraph"))
            .unwrap();

        let mut collapse_settings = settings(FloatMode::ContentHeight);
        collapse_settings.block_margins = BlockMarginMode::Collapse;
        let collapsed_plan = Plan::prepare(&source, &styles, collapse_settings).unwrap();
        let collapsed = collapsed_plan.floats[first]
            .expect("eligible wrapper margins should stay inside the text float");
        assert_eq!(collapsed.child_margin_before, 13.0);
        assert_eq!(collapsed.child_margin_after, 21.0);
        let collapsed_wrapper = &collapsed_plan.inner_wrappers[&first][0];
        assert_eq!(collapsed_wrapper.child_margin_before, 0.0);
        assert_eq!(collapsed_wrapper.child_margin_after, 0.0);

        let mut separate_settings = settings(FloatMode::ContentHeight);
        separate_settings.block_margins = BlockMarginMode::Separate;
        let separate_plan = Plan::prepare(&source, &styles, separate_settings).unwrap();
        let separate = separate_plan.floats[first]
            .expect("separate wrapper margins should stay inside the text float");
        let separate_wrapper = &separate_plan.inner_wrappers[&first][0];
        assert_eq!(separate.child_margin_before, 9.0);
        assert_eq!(separate_wrapper.child_margin_before, 13.0);
        assert_eq!(
            separate.child_margin_before + separate_wrapper.child_margin_before,
            22.0
        );
        assert_eq!(separate.child_margin_after, 21.0);
        assert_eq!(separate_wrapper.child_margin_after, 17.0);
        assert_eq!(
            separate.child_margin_after + separate_wrapper.child_margin_after,
            38.0
        );
    }

    #[test]
    fn bounded_float_wrapper_margins_use_each_elements_computed_font() {
        let source = crate::source::Source::parse(
            "<html><body><div id='float' style='float:left;width:35%;margin:0;padding:0'><section style='font-size:2em;margin:1em 0 2em;padding:0'><p style='font-size:.5em;margin:1em 0 0'>First paragraph.</p><p style='font-size:.5em;margin:0 0 1em'>Last paragraph.</p></section></div><p>Neighbor text follows the float.</p></body></html>",
        )
        .unwrap();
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
        let first = source
            .blocks
            .iter()
            .position(|block| block.text.contains("First paragraph"))
            .unwrap();
        let last = source
            .blocks
            .iter()
            .position(|block| block.text.contains("Last paragraph"))
            .unwrap();
        let mut collapse_settings = settings(FloatMode::ContentHeight);
        collapse_settings.block_margins = BlockMarginMode::Collapse;
        let collapsed_plan = Plan::prepare(&source, &styles, collapse_settings).unwrap();
        let collapsed = collapsed_plan.floats[first]
            .expect("em-sized edge margins should retain the bounded float path");
        assert_eq!(collapsed.child_margin_before, 80.0);
        assert_eq!(collapsed.child_margin_after, 160.0);
        let collapsed_wrapper = &collapsed_plan.inner_wrappers[&first][0];
        assert_eq!(collapsed_wrapper.child_margin_before, 0.0);
        assert_eq!(collapsed_wrapper.child_margin_after, 0.0);

        let mut separate_settings = settings(FloatMode::ContentHeight);
        separate_settings.block_margins = BlockMarginMode::Separate;
        let separate_plan = Plan::prepare(&source, &styles, separate_settings).unwrap();
        let separate = separate_plan.floats[first]
            .expect("em-sized edge margins should retain the separate-margin path");
        let separate_wrapper = &separate_plan.inner_wrappers[&first][0];
        assert_eq!(separate.child_margin_before, 80.0);
        assert_eq!(separate_wrapper.child_margin_before, 40.0);
        assert_eq!(
            separate.child_margin_before + separate_wrapper.child_margin_before,
            120.0
        );
        assert_eq!(separate.child_margin_after, 160.0);
        assert_eq!(separate_wrapper.child_margin_after, 40.0);
        assert_eq!(
            separate.child_margin_after + separate_wrapper.child_margin_after,
            200.0
        );
        assert_eq!(separate.content_end, last + 1);
    }

    #[test]
    fn shared_float_wrappers_admit_vertical_margins_up_to_a_page_of_text() {
        let source = crate::source::Source::parse(
            "<html><body><div id='float' style='float:left;width:35%;margin:0;padding:0'><section style='margin:1000px 0 1200px;padding:1px;border:1px solid #111'><p style='margin:0;padding:0'>First paragraph.</p><p style='margin:0;padding:0'>Last paragraph.</p></section></div><p>Neighbor text follows the float.</p></body></html>",
        )
        .unwrap();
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
        let first = source
            .blocks
            .iter()
            .position(|block| block.text.contains("First paragraph"))
            .unwrap();
        let mut layout_settings = settings(FloatMode::ContentHeight);
        layout_settings.block_margins = BlockMarginMode::Collapse;
        let plan = Plan::prepare(&source, &styles, layout_settings).unwrap();
        let spec = plan.floats[first]
            .expect("bounded shared wrapper margins should retain the text-float path");
        assert_eq!(spec.child_margin_before, 1000.0);
        assert_eq!(spec.child_margin_after, 1200.0);
    }

    #[test]
    fn bounded_multi_block_text_float_admits_bounded_negative_interior_margins() {
        let source = crate::source::Source::parse(
            "<html><body><section><div id='float' style='float:left;width:35%;margin:0;padding:0'><p style='margin:0 0 -6px'>First paragraph.</p><p style='margin:3px 0 0'>Second paragraph.</p></div><p>Neighbor text follows the float.</p></section></body></html>",
        )
        .unwrap();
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
        let first = source
            .blocks
            .iter()
            .position(|block| block.text.contains("First paragraph"))
            .unwrap();
        let mut settings = settings(FloatMode::ContentHeight);
        settings.block_margins = BlockMarginMode::CollapseNegative;

        let plan = Plan::prepare(&source, &styles, settings).unwrap();
        let spec = plan.floats[first]
            .expect("a bounded negative margin between child paragraphs should be composed");
        assert_eq!(spec.content_end, first + 2);

        let flow = crate::flow_view::ChapterFlow::from_styles(&source, &styles).unwrap();
        let contents =
            crate::parley_layout::note_inline::float_contents(&source, &styles, &flow, &plan)
                .unwrap();
        assert_eq!(contents[&first].block_breaks.len(), 1);
        assert_eq!(contents[&first].block_break_slots, vec![(first, first + 1)]);
    }

    #[test]
    fn bounded_multi_block_text_float_keeps_bounded_negative_outer_edge_margins_inside() {
        let source = crate::source::Source::parse(
            "<html><body><section><div id='float' style='float:left;width:35%;margin:0;padding:0'><p style='margin:-4px 0 0'>First paragraph.</p><p style='margin:0 0 -8px'>Second paragraph.</p></div><p>Neighbor text follows the float.</p></section></body></html>",
        )
        .unwrap();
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
        let first = source
            .blocks
            .iter()
            .position(|block| block.text.contains("First paragraph"))
            .unwrap();
        let mut settings = settings(FloatMode::ContentHeight);
        settings.block_margins = BlockMarginMode::CollapseNegative;

        let plan = Plan::prepare(&source, &styles, settings).unwrap();
        let spec = plan.floats[first]
            .expect("bounded negative first and last child margins should remain inside");
        assert_eq!(spec.child_margin_before, -4.0);
        assert_eq!(spec.child_margin_after, -8.0);
    }

    #[test]
    fn bounded_multi_block_text_float_keeps_leading_nested_image_float() {
        let source = crate::source::Source::parse(
            "<html><body><section><div id='float' style='float:left;width:35%;margin:0;padding:0'><p style='margin:0;padding:0'><img id='nested' src='diagram-a.png' style='float:right;width:25%;margin:0;padding:0'/>The first paragraph wraps beside the nested image.</p><p style='margin:0;padding:0'>The card continues in another paragraph.</p></div><p>Neighbor text follows the float.</p></section></body></html>",
        )
        .unwrap();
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
        let owner = source
            .elements
            .iter()
            .position(|element| element.id.as_deref() == Some("float"))
            .unwrap();
        let nested_owner = source
            .elements
            .iter()
            .position(|element| element.id.as_deref() == Some("nested"))
            .unwrap();
        let first = source
            .blocks
            .iter()
            .position(|block| block.text.contains("first paragraph"))
            .unwrap();
        let plan = Plan::prepare(&source, &styles, settings(FloatMode::ContentHeight)).unwrap();
        let outer = plan.floats[first].expect("the multi-block float should be composed");
        assert_eq!(outer.owner, owner);
        assert_eq!(outer.content_end, first + 2);
        assert_eq!(plan.nested_images[first].len(), 1);
        assert_eq!(plan.nested_images[first][0].owner, nested_owner);
        assert_eq!(plan.nested_images[first][0].side, Side::Right);

        let flow = crate::flow_view::ChapterFlow::from_styles(&source, &styles).unwrap();
        let contents =
            crate::parley_layout::note_inline::float_contents(&source, &styles, &flow, &plan)
                .unwrap();
        assert_eq!(contents[&first].images.len(), 1);
        assert_eq!(contents[&first].images[0].1.element, nested_owner);
    }

    #[test]
    fn bounded_multi_block_text_float_keeps_one_later_leading_nested_image_float() {
        let source = crate::source::Source::parse(
            "<html><body><section><div id='float' style='float:left;width:35%;margin:0;padding:0'><p style='margin:0;padding:0'>The first paragraph has text before the later image.</p><p style='margin:0;padding:0'><img id='nested' src='diagram-a.png' style='float:right;width:25%;margin:0;padding:0'/>The second paragraph wraps beside it.</p></div><p>Neighbor text follows the float.</p></section></body></html>",
        )
        .unwrap();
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
        let nested_owner = source
            .elements
            .iter()
            .position(|element| element.id.as_deref() == Some("nested"))
            .unwrap();
        let first = source
            .blocks
            .iter()
            .position(|block| block.text.contains("first paragraph"))
            .unwrap();
        let second = source
            .blocks
            .iter()
            .position(|block| block.text.contains("second paragraph"))
            .unwrap();

        let plan = Plan::prepare(&source, &styles, settings(FloatMode::ContentHeight)).unwrap();
        let outer = plan.floats[first].expect("the multi-block float should be composed");
        assert_eq!(outer.content_end, second + 1);
        assert_eq!(plan.nested_images[first].len(), 1);
        assert_eq!(plan.nested_images[first][0].owner, nested_owner);
        assert_eq!(plan.nested_images[first][0].source_block, Some(second));

        let flow = crate::flow_view::ChapterFlow::from_styles(&source, &styles).unwrap();
        let contents =
            crate::parley_layout::note_inline::float_contents(&source, &styles, &flow, &plan)
                .unwrap();
        assert_eq!(contents[&first].images.len(), 1);
        assert_eq!(contents[&first].images[0].1.element, nested_owner);
        assert!(contents[&first].images[0].1.offset > source.blocks[first].text.len());
    }

    #[test]
    fn bounded_multi_block_text_float_keeps_source_positioned_image_groups() {
        let source = crate::source::Source::parse(
            "<html><body><section><div id='float' style='float:left;width:45%;margin:0;padding:0'><p style='margin:0;padding:0'>The first paragraph starts with words before its <img id='nested-first' src='diagram-b.png' style='float:left;width:12%;margin:0;padding:0'/> image.</p><p style='margin:0;padding:0'>The second paragraph starts before the first image <img id='nested-a' src='diagram-a.png' style='float:right;width:18%;margin:0;padding:0'/> and continues between the two <img id='nested-b' src='diagram-b.png' style='float:left;width:18%;margin:0;padding:0'/> images.</p><p style='margin:0;padding:0'>The third paragraph also begins before its image <img id='nested-c' src='diagram-a.png' style='float:right;width:18%;margin:0;padding:0'/> and continues after it.</p></div><p>Neighbor text follows the float.</p></section></body></html>",
        )
        .unwrap();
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
        let first = source
            .blocks
            .iter()
            .position(|block| block.text.contains("first paragraph"))
            .unwrap();
        let second = source
            .blocks
            .iter()
            .position(|block| block.text.contains("second paragraph"))
            .unwrap();
        let third = source
            .blocks
            .iter()
            .position(|block| block.text.contains("third paragraph"))
            .unwrap();

        let plan = Plan::prepare(&source, &styles, settings(FloatMode::ContentHeight)).unwrap();
        let outer = plan.floats[first].expect("the bounded multi-block float should be composed");
        assert_eq!(outer.content_end, third + 1);
        assert_eq!(plan.nested_images[first].len(), 4);
        assert_eq!(
            plan.nested_images[first]
                .iter()
                .map(|nested| nested.source_block)
                .collect::<Vec<_>>(),
            vec![Some(first), Some(second), Some(second), Some(third)]
        );
        assert!(source.blocks[first].images[0].offset > 0);
        assert!(source.blocks[second].images[0].offset > 0);
        assert!(source.blocks[second].images[0].offset < source.blocks[second].images[1].offset);
        assert!(source.blocks[third].images[0].offset > 0);

        let flow = crate::flow_view::ChapterFlow::from_styles(&source, &styles).unwrap();
        let contents =
            crate::parley_layout::note_inline::float_contents(&source, &styles, &flow, &plan)
                .unwrap();
        assert_eq!(contents[&first].images.len(), 4);
        assert_eq!(
            contents[&first].images[0].1.offset,
            source.blocks[first].images[0].offset
        );
        assert!(
            contents[&first].images[1..]
                .iter()
                .all(|image| image.1.offset > source.blocks[first].text.len())
        );
        assert!(contents[&first].images[1].1.offset < contents[&first].images[2].1.offset);
    }

    #[test]
    fn bounded_multi_block_rtl_text_float_keeps_consistent_direction() {
        let source = crate::source::Source::parse(
            "<html><body><section><div id='float' dir='rtl' style='direction:rtl;float:right;width:35%;margin:0;padding:0'><p style='margin:0;padding:0'>مرحبا بكم في هذا الكتاب</p><p style='margin:0;padding:0'>يستمر النص العربي في الفقرة الثانية</p></div><p>Neighbor text follows the float.</p></section></body></html>",
        )
        .unwrap();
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
        let plan = Plan::prepare(&source, &styles, settings(FloatMode::ContentHeight)).unwrap();
        let owner = source
            .elements
            .iter()
            .position(|element| element.id.as_deref() == Some("float"))
            .unwrap();
        let first = source
            .blocks
            .iter()
            .position(|block| block.text.contains("مرحبا"))
            .unwrap();
        let spec = plan.floats[first].expect("explicitly RTL multi-block float is admitted");
        assert_eq!(spec.owner, owner);
        assert_eq!(spec.side, Side::Right);
        assert_eq!(spec.content_end, first + 2);

        let flow = crate::flow_view::ChapterFlow::from_styles(&source, &styles).unwrap();
        let contents =
            crate::parley_layout::note_inline::float_contents(&source, &styles, &flow, &plan)
                .unwrap();
        let fragment = &contents[&first];
        assert_eq!(fragment.element, owner);
        assert!(fragment.layout.text.contains("مرحبا بكم في هذا الكتاب"));
        assert!(
            fragment
                .layout
                .text
                .contains("يستمر النص العربي في الفقرة الثانية")
        );
        assert_eq!(fragment.block_breaks.len(), 1);

        let auto_source = crate::source::Source::parse(
            "<html><body><section><div id='float' style='float:right;width:35%;margin:0;padding:0'><p style='margin:0;padding:0'>مرحبا بكم في هذا الكتاب</p><p style='margin:0;padding:0'>يستمر النص العربي في الفقرة الثانية</p></div><p>Neighbor text follows the float.</p></section></body></html>",
        )
        .unwrap();
        let auto_styles = crate::book_style::BookStyle::load_for_flow(
            &mut book,
            &href,
            &auto_source,
            true,
            &Default::default(),
        )
        .unwrap()
        .compute(&auto_source.elements);
        let auto_plan = Plan::prepare(
            &auto_source,
            &auto_styles,
            settings(FloatMode::ContentHeight),
        )
        .unwrap();
        let auto_owner = auto_source
            .elements
            .iter()
            .position(|element| element.id.as_deref() == Some("float"))
            .unwrap();
        let auto_first = auto_source
            .blocks
            .iter()
            .position(|block| block.text.contains("مرحبا"))
            .unwrap();
        let auto_spec = auto_plan.floats[auto_first]
            .expect("consistently auto-detected RTL paragraphs enter the joined float");
        assert_eq!(auto_spec.owner, auto_owner);
        assert_eq!(auto_spec.side, Side::Right);
        assert_eq!(auto_spec.content_end, auto_first + 2);
        let auto_flow =
            crate::flow_view::ChapterFlow::from_styles(&auto_source, &auto_styles).unwrap();
        let auto_contents = crate::parley_layout::note_inline::float_contents(
            &auto_source,
            &auto_styles,
            &auto_flow,
            &auto_plan,
        )
        .unwrap();
        assert!(
            auto_contents[&auto_first]
                .layout
                .text
                .contains("يستمر النص العربي في الفقرة الثانية")
        );

        let mixed_source = crate::source::Source::parse(
            "<html><body><section><div id='float' style='float:right;width:35%;margin:0;padding:0'><p style='margin:0;padding:0'>مرحبا بكم في هذا الكتاب</p><p style='margin:0;padding:0'>The second paragraph changes direction.</p></div><p>Neighbor text follows the float.</p></section></body></html>",
        )
        .unwrap();
        let mixed_styles = crate::book_style::BookStyle::load_for_flow(
            &mut book,
            &href,
            &mixed_source,
            true,
            &Default::default(),
        )
        .unwrap()
        .compute(&mixed_source.elements);
        let mixed_plan = Plan::prepare(
            &mixed_source,
            &mixed_styles,
            settings(FloatMode::ContentHeight),
        );
        let mixed_first = mixed_source
            .blocks
            .iter()
            .position(|block| block.text.contains("مرحبا"))
            .unwrap();
        assert!(
            mixed_plan
                .as_ref()
                .is_none_or(|plan| plan.floats[mixed_first].is_none())
        );
    }

    #[test]
    fn bounded_empty_float_can_stack_multiple_simple_image_children() {
        let source = crate::source::Source::parse(
            "<html><body><section><div id='float' style='float:left;width:35%;height:90px;margin:0;padding:0'><p style='margin:0;padding:0'><img src='diagram-a.png' style='width:40%;margin:0;padding:0'/><img src='diagram-b.png' style='width:35%;margin:0;padding:0'/></p></div><p>Neighbor text follows the float.</p></section></body></html>",
        )
        .unwrap();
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
        let plan = Plan::prepare(&source, &styles, settings(FloatMode::ContentHeight)).unwrap();
        let owner = source
            .elements
            .iter()
            .position(|element| element.id.as_deref() == Some("float"))
            .unwrap();
        let block = source
            .blocks
            .iter()
            .position(|block| block.text.is_empty() && block.images.len() == 2)
            .unwrap();
        let spec = plan.floats[block].expect("the image-only block should use bounded float flow");
        assert_eq!(spec.owner, owner);
        assert_eq!(spec.side, Side::Left);
    }

    #[test]
    fn bounded_standalone_images_can_own_float_contours() {
        let source = crate::source::Source::parse(
            "<html><body><section><p><img id='float' src='diagram.png' style='float:right;width:30%;height:80px;margin:0;padding:0'/></p><p>Text continues beside the floated image.</p></section></body></html>",
        )
        .unwrap();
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
        let plan = Plan::prepare(&source, &styles, settings(FloatMode::ContentHeight)).unwrap();
        let owner = source
            .elements
            .iter()
            .position(|element| element.id.as_deref() == Some("float"))
            .unwrap();
        let block = source
            .blocks
            .iter()
            .position(|block| block.images.len() == 1)
            .unwrap();
        let spec = plan.floats[block].expect("the bounded image should enter float flow");
        assert_eq!(spec.owner, owner);
        assert_eq!(spec.side, Side::Right);
        assert_eq!(
            spec.width,
            (settings(FloatMode::ContentHeight).text_width() as f32 * 0.3) as u32
        );
    }

    #[test]
    fn standalone_image_float_uses_imported_html_width_when_css_width_is_absent() {
        let source = crate::source::Source::parse(
            "<html><body><section><p><img id='float' src='diagram.png' width='120' style='float:right;margin:0;padding:0'/></p><p>Text continues beside the floated image.</p></section></body></html>",
        )
        .unwrap();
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
        let image = &source.blocks[0].images[0];
        assert_eq!(image.width, Some(120.0));
        assert!(styles[image.element].image_width.is_none());

        let plan = Plan::prepare(&source, &styles, settings(FloatMode::ContentHeight)).unwrap();
        let block = source
            .blocks
            .iter()
            .position(|block| block.images.len() == 1)
            .unwrap();
        let spec = plan.floats[block].expect("the HTML width should size the image float");
        assert_eq!(spec.width, 120);
        assert_eq!(spec.content_width, 120);
    }

    #[test]
    fn standalone_image_float_uses_bounded_natural_width_without_declared_widths() {
        let source = crate::source::Source::parse(
            "<html><body><section><p><img id='float' src='diagram.png' style='float:right;margin:0;padding:0'/></p><p>Text continues beside the floated image.</p></section></body></html>",
        )
        .unwrap();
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
        let image = &source.blocks[0].images[0];
        assert!(image.width.is_none());
        assert!(styles[image.element].image_width.is_none());

        let widths = HashMap::from([(image.element, (120.0, 80.0))]);
        let plan = Plan::prepare_with_natural_sizes(
            &source,
            &styles,
            settings(FloatMode::ContentHeight),
            &widths,
        )
        .unwrap();
        let block = source
            .blocks
            .iter()
            .position(|block| block.images.len() == 1)
            .unwrap();
        let spec = plan.floats[block].expect("natural raster width should size the image float");
        assert_eq!(spec.width, 120);
        assert_eq!(spec.content_width, 120);
    }

    #[test]
    fn standalone_package_svg_float_uses_bounded_natural_width() {
        let source = crate::source::Source::parse(
            "<html><body><section><p><img id='float' src='../images/beacon.svg' style='float:right;margin:0;padding:0'/></p><p>Text continues beside the vector illustration.</p></section></body></html>",
        )
        .unwrap();
        let mut book = crate::Book::open(&crate::test_fixture("signal-guide.epub")).unwrap();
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
        let image = &source.blocks[0].images[0];
        assert!(image.width.is_none());
        assert!(image.inline_svg.is_none());
        assert!(styles[image.element].image_width.is_none());

        let widths = natural_standalone_image_sizes(
            &mut book,
            &href,
            &source,
            &styles,
            settings(FloatMode::ContentHeight),
        );
        assert_eq!(widths.get(&image.element), Some(&(96.0, 96.0)));
        let plan = Plan::prepare_with_natural_sizes(
            &source,
            &styles,
            settings(FloatMode::ContentHeight),
            &widths,
        )
        .unwrap();
        let block = source
            .blocks
            .iter()
            .position(|block| block.images.len() == 1)
            .unwrap();
        let spec = plan.floats[block].expect("the natural SVG width should size the float");
        assert_eq!(spec.side, Side::Right);
        assert_eq!(spec.width, 96);
        assert_eq!(spec.content_width, 96);
    }

    #[test]
    fn text_float_can_wrap_a_later_nested_package_svg_with_natural_width() {
        let source = crate::source::Source::parse(
            "<html><body><div id='outer' style='float:left;width:60%;margin:0;padding:0'>Opening text begins before the <img id='inner' src='../images/beacon.svg' style='float:right;margin:0;padding:0'/> naturally sized vector and continues beside it.</div></body></html>",
        )
        .unwrap();
        let mut book = crate::Book::open(&crate::test_fixture("signal-guide.epub")).unwrap();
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
        let image = source
            .elements
            .iter()
            .position(|element| element.id.as_deref() == Some("inner"))
            .unwrap();
        assert!(source.blocks[0].images[0].offset > 0);
        let widths = natural_standalone_image_sizes(
            &mut book,
            &href,
            &source,
            &styles,
            settings(FloatMode::ContentHeight),
        );
        assert_eq!(widths.get(&image), Some(&(96.0, 96.0)));

        let plan = Plan::prepare_with_natural_sizes(
            &source,
            &styles,
            settings(FloatMode::ContentHeight),
            &widths,
        )
        .unwrap();
        let block = source
            .blocks
            .iter()
            .position(|block| block.text.contains("Opening text"))
            .unwrap();
        let outer = plan.floats[block].expect("the outer text float should be planned");
        assert_eq!(plan.nested_images[block].len(), 1);
        assert_eq!(plan.nested_images[block][0].owner, image);
        assert_eq!(plan.nested_images[block][0].width, 96);
        assert!(outer.content_width > plan.nested_images[block][0].width);
    }

    #[test]
    fn nested_image_float_clamps_its_geometry_to_css_max_width() {
        let source = crate::source::Source::parse(
            "<html><body><div id='outer' style='float:left;width:60%;margin:0;padding:0'>Text before the image <img id='inner' src='../images/beacon.svg' style='float:right;max-width:12%;margin:0;padding:0'/> and after it.</div></body></html>",
        )
        .unwrap();
        let mut book = crate::Book::open(&crate::test_fixture("signal-guide.epub")).unwrap();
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
        let image_element = source
            .elements
            .iter()
            .position(|element| element.id.as_deref() == Some("inner"))
            .unwrap();
        assert!(styles[image_element].image_max_width.is_some());

        let widths = natural_standalone_image_sizes(
            &mut book,
            &href,
            &source,
            &styles,
            settings(FloatMode::ContentHeight),
        );
        assert_eq!(widths.get(&image_element), Some(&(96.0, 96.0)));
        let plan = Plan::prepare_with_natural_sizes(
            &source,
            &styles,
            settings(FloatMode::ContentHeight),
            &widths,
        )
        .unwrap();
        let block = source
            .blocks
            .iter()
            .position(|block| block.text.contains("Text before the image"))
            .unwrap();
        let outer = plan.floats[block].expect("the enclosing text float should be planned");
        let nested = &plan.nested_images[block][0];
        let expected_content_width = (outer.content_width as f32 * 0.12).floor() as u32;
        assert_eq!(nested.owner, image_element);
        assert_eq!(nested.content_width, expected_content_width);
        assert!(nested.content_width < 96);
        assert!(outer.content_width > nested.width);
    }

    #[test]
    fn text_float_can_wrap_a_floated_inline_svg_at_its_source_position() {
        let source = crate::source::Source::parse(
            r#"<html><body><div id="outer" style="float:left;width:60%;margin:0;padding:0">Text before the vector <svg id="inner" xmlns="http://www.w3.org/2000/svg" width="96" height="48" viewBox="0 0 96 48" style="float:right;margin:0;padding:0"><rect width="96" height="48" fill="black"/></svg> and after it.</div></body></html>"#,
        )
        .unwrap();
        let mut book = crate::Book::open(&crate::test_fixture("signal-guide.epub")).unwrap();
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
        let image_element = source
            .elements
            .iter()
            .position(|element| element.id.as_deref() == Some("inner"))
            .unwrap();
        let nested = source.blocks[0]
            .images
            .iter()
            .find(|candidate| candidate.element == image_element)
            .unwrap();
        assert!(nested.offset > 0);
        assert!(nested.inline_svg.is_some());

        let plan = Plan::prepare(&source, &styles, settings(FloatMode::ContentHeight)).unwrap();
        let block = source
            .blocks
            .iter()
            .position(|block| block.text.contains("Text before the vector"))
            .unwrap();
        let outer = plan.floats[block].expect("the enclosing text float should be planned");
        assert_eq!(plan.nested_images[block].len(), 1);
        assert_eq!(plan.nested_images[block][0].owner, image_element);
        assert_eq!(plan.nested_images[block][0].source_block, Some(block));
        assert!(outer.content_width > plan.nested_images[block][0].width);

        // Single-block text floats keep their nested illustration on the
        // original source block. `float_contents` only composes multi-block
        // float fragments, so this path must remain source anchored.
        assert!(
            source.blocks[block]
                .images
                .iter()
                .any(|image| image.element == image_element)
        );
    }

    #[test]
    fn nested_inline_svg_float_probes_its_bounded_intrinsic_width() {
        let source = crate::source::Source::parse(
            r#"<html><body><div id="outer" style="float:left;width:60%;margin:0;padding:0">Text before the vector <svg id="inner" xmlns="http://www.w3.org/2000/svg" viewBox="0 0 96 48" style="float:right;margin:0;padding:0"><rect width="96" height="48" fill="black"/></svg> and after it.</div></body></html>"#,
        )
        .unwrap();
        let mut book = crate::Book::open(&crate::test_fixture("signal-guide.epub")).unwrap();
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
        let image_element = source
            .elements
            .iter()
            .position(|element| element.id.as_deref() == Some("inner"))
            .unwrap();
        let image = source.blocks[0]
            .images
            .iter()
            .find(|image| image.element == image_element)
            .unwrap();
        assert!(image.width.is_none());
        assert!(image.inline_svg.is_some());
        assert!(styles[image_element].image_width.is_none());

        let widths = natural_standalone_image_sizes(
            &mut book,
            &href,
            &source,
            &styles,
            settings(FloatMode::ContentHeight),
        );
        let width = *widths
            .get(&image_element)
            .expect("the bounded SVG viewBox should provide a natural width");
        assert!(width.0.is_finite() && width.0 > 0.0);
        assert!(width.1.is_finite() && width.1 > 0.0);

        let plan = Plan::prepare_with_natural_sizes(
            &source,
            &styles,
            settings(FloatMode::ContentHeight),
            &widths,
        )
        .unwrap();
        let block = source
            .blocks
            .iter()
            .position(|block| block.text.contains("Text before the vector"))
            .unwrap();
        assert!(plan.floats[block].is_some());
        assert_eq!(plan.nested_images[block].len(), 1);
        assert_eq!(plan.nested_images[block][0].owner, image_element);
        assert_eq!(plan.nested_images[block][0].width, width.0.ceil() as u32);
    }

    #[test]
    fn nested_inline_wrapper_image_float_probes_its_bounded_intrinsic_width() {
        let source = crate::source::Source::parse(
            r#"<html><body><div id="outer" style="float:left;width:60%;margin:0;padding:0">Text before the image <span><svg id="inner" xmlns="http://www.w3.org/2000/svg" viewBox="0 0 96 48" style="float:right;margin:0;padding:0"><rect width="96" height="48" fill="black"/></svg></span> and after it.</div></body></html>"#,
        )
        .unwrap();
        let mut book = crate::Book::open(&crate::test_fixture("signal-guide.epub")).unwrap();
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
        let image_element = source
            .elements
            .iter()
            .position(|element| element.id.as_deref() == Some("inner"))
            .unwrap();
        let block = source
            .blocks
            .iter()
            .position(|block| block.text.contains("Text before the image"))
            .unwrap();
        let image = source.blocks[block]
            .images
            .iter()
            .find(|image| image.element == image_element)
            .unwrap();
        assert!(image.offset > 0);
        assert_ne!(
            source.elements[image_element].parent,
            Some(source.blocks[block].element)
        );

        let widths = natural_standalone_image_sizes(
            &mut book,
            &href,
            &source,
            &styles,
            settings(FloatMode::ContentHeight),
        );
        let width = *widths
            .get(&image_element)
            .expect("the wrapped SVG viewBox should provide a natural width");
        let plan = Plan::prepare_with_natural_sizes(
            &source,
            &styles,
            settings(FloatMode::ContentHeight),
            &widths,
        )
        .unwrap();
        let outer = plan.floats[block].expect("the enclosing text float should be planned");
        assert_eq!(plan.nested_images[block].len(), 1);
        assert_eq!(plan.nested_images[block][0].owner, image_element);
        assert_eq!(plan.nested_images[block][0].source_block, Some(block));
        assert_eq!(plan.nested_images[block][0].width, width.0.ceil() as u32);
        assert!(outer.content_width > plan.nested_images[block][0].width);
    }

    #[test]
    fn multi_block_text_float_keeps_image_float_in_plain_block_wrapper() {
        let source = crate::source::Source::parse(
            r#"<html><body><div id="outer" style="float:left;width:60%;margin:0;padding:0"><p style="margin:0;padding:0">Text before <span id="wrapper" style="display:block;margin:0;padding:0"><img id="inner" src="../images/beacon.svg" style="float:right;margin:0;padding:0"/></span> text after.</p><p style="margin:0;padding:0">The next paragraph remains in the same text float.</p></div></body></html>"#,
        )
        .unwrap();
        let mut book = crate::Book::open(&crate::test_fixture("signal-guide.epub")).unwrap();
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
        let wrapper = source
            .elements
            .iter()
            .position(|element| element.id.as_deref() == Some("wrapper"))
            .unwrap();
        assert!(styles[wrapper].flow.reclassified_block);
        let image = source
            .elements
            .iter()
            .position(|element| element.id.as_deref() == Some("inner"))
            .unwrap();
        let paragraph = source
            .blocks
            .iter()
            .position(|block| block.text.contains("Text before"))
            .unwrap();

        let plan = Plan::prepare_for_book(
            &mut book,
            &href,
            &source,
            &styles,
            settings(FloatMode::ContentHeight),
        )
        .unwrap();
        assert!(plan.floats[paragraph].is_some());
        assert_eq!(plan.nested_images[paragraph].len(), 1);
        assert_eq!(plan.nested_images[paragraph][0].owner, image);
    }

    #[test]
    fn nested_image_float_in_block_wrapper_inherits_its_clear_side() {
        let source = crate::source::Source::parse(
            r#"<html><body><div id="outer" style="float:left;width:60%;margin:0;padding:0"><p style="margin:0;padding:0">Before <img id="first" src="../images/beacon.svg" style="float:right;width:24px;height:18px;margin:0;padding:0"/><span id="wrapper" style="display:block;clear:right;margin:0;padding:0"><img id="inner" src="../images/beacon.svg" style="float:left;width:20px;height:16px;margin:0;padding:0"/></span> After.</p></div></body></html>"#,
        )
        .unwrap();
        let mut book = crate::Book::open(&crate::test_fixture("signal-guide.epub")).unwrap();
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
        let wrapper = source
            .elements
            .iter()
            .position(|element| element.id.as_deref() == Some("wrapper"))
            .unwrap();
        assert!(styles[wrapper].flow.reclassified_block);
        let paragraph = source
            .blocks
            .iter()
            .position(|block| block.text.contains("Before"))
            .unwrap();
        let images = &source.blocks[paragraph].images;
        let inner = images
            .iter()
            .find(|image| source.elements[image.element].id.as_deref() == Some("inner"))
            .unwrap();

        let plan = Plan::prepare_for_book(
            &mut book,
            &href,
            &source,
            &styles,
            settings(FloatMode::ContentHeight),
        )
        .expect("the containing text float should be admitted");
        assert_eq!(plan.nested_images[paragraph].len(), 2);
        assert_eq!(
            nested_image_clear(&source, &styles, inner, &source.blocks[paragraph]),
            Clear::parse("right").unwrap()
        );

        let mut flow = Flow::default();
        assert!(
            flow.record(plan.nested_images[paragraph][0], 0, 0.0, 100.0)
                .is_ok()
        );
        let (_, cleared_top) = flow.place(
            plan.nested_images[paragraph][1],
            nested_image_clear(&source, &styles, inner, &source.blocks[paragraph]),
            200,
            0.0,
        );
        assert_eq!(cleared_top, 100.0);
    }

    #[test]
    fn clear_block_wrapper_with_text_does_not_partially_move_its_image() {
        let source = crate::source::Source::parse(
            r#"<html><body><div style="float:left"><p>Before <span id="wrapper" style="display:block;clear:right">Text before <img id="inner" src="../images/beacon.svg" style="float:left;width:20px;height:16px"/></span> after.</p></div></body></html>"#,
        )
        .unwrap();
        let wrapper = source
            .elements
            .iter()
            .position(|element| element.id.as_deref() == Some("wrapper"))
            .unwrap();
        let image_element = source
            .elements
            .iter()
            .position(|element| element.id.as_deref() == Some("inner"))
            .unwrap();
        let block = source
            .blocks
            .iter()
            .find(|block| {
                block
                    .images
                    .iter()
                    .any(|candidate| candidate.element == image_element)
            })
            .unwrap();

        assert!(clear_wrapper_nested_float_head(&source, &[], block, wrapper).is_none());
    }

    #[test]
    fn multi_block_text_float_can_probe_a_later_nested_image_width() {
        let source = crate::source::Source::parse(
            "<html><body><div id='outer' style='float:left;width:60%;margin:0;padding:0'><p style='margin:0;padding:0'>The first paragraph establishes the text float.</p><p style='margin:0;padding:0'>The second paragraph starts before <img id='inner' src='../images/beacon.svg' style='float:right;margin:0;padding:0'/> the naturally sized vector.</p></div></body></html>",
        )
        .unwrap();
        let mut book = crate::Book::open(&crate::test_fixture("signal-guide.epub")).unwrap();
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
        let image = source
            .elements
            .iter()
            .position(|element| element.id.as_deref() == Some("inner"))
            .unwrap();
        let widths = natural_standalone_image_sizes(
            &mut book,
            &href,
            &source,
            &styles,
            settings(FloatMode::ContentHeight),
        );
        assert_eq!(widths.get(&image), Some(&(96.0, 96.0)));

        let plan = Plan::prepare_with_natural_sizes(
            &source,
            &styles,
            settings(FloatMode::ContentHeight),
            &widths,
        )
        .unwrap();
        let first = source
            .blocks
            .iter()
            .position(|block| block.text.contains("first paragraph"))
            .unwrap();
        let second = source
            .blocks
            .iter()
            .position(|block| block.text.contains("second paragraph"))
            .unwrap();
        assert!(source.blocks[second].images[0].offset > 0);
        assert!(plan.floats[first].is_some());
        assert_eq!(plan.nested_images[first].len(), 1);
        assert_eq!(plan.nested_images[first][0].owner, image);
        assert_eq!(plan.nested_images[first][0].source_block, Some(second));
    }

    #[test]
    fn standalone_data_uri_raster_float_uses_bounded_natural_width() {
        let encoded = STANDARD.encode(include_bytes!("../icon.png"));
        let href = format!("data:image/png;base64,{encoded}");
        let source = crate::source::Source::parse(&format!(
            "<html><body><section><p><img id='float' src='{href}' style='float:right;margin:0;padding:0'/></p><p>Text continues beside the floated image.</p></section></body></html>"
        ))
        .unwrap();
        let mut book = crate::Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
        let chapter_href = book.chapters[0].href.clone();
        let styles = crate::book_style::BookStyle::load_for_flow(
            &mut book,
            &chapter_href,
            &source,
            true,
            &Default::default(),
        )
        .unwrap()
        .compute(&source.elements);
        let image = &source.blocks[0].images[0];
        assert!(image.width.is_none());

        let natural = natural_standalone_image_sizes(
            &mut book,
            &chapter_href,
            &source,
            &styles,
            settings(FloatMode::ContentHeight),
        );
        let expected = crate::epub_raster_dimensions(include_bytes!("../icon.png")).unwrap();
        assert_eq!(
            natural.get(&image.element),
            Some(&(expected.0 as f32, expected.1 as f32))
        );

        assert!(decode_natural_raster_data_uri(&href, 1).is_none());
        assert!(
            decode_natural_raster_data_uri(
                &href.replacen("image/png", "image/jpeg", 1),
                include_bytes!("../icon.png").len()
            )
            .is_none()
        );

        const TGA: &[u8] = &[
            0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2, 0, 1, 0, 24, 0, 0, 0, 0, 255, 255, 255,
        ];
        let tga = format!("data:image/x-tga;base64,{}", STANDARD.encode(TGA));
        assert_eq!(
            natural_data_uri_size(&tga, 1024),
            Some(((2.0, 1.0), TGA.len()))
        );

        let svg_markup = r#"<svg xmlns="http://www.w3.org/2000/svg" width="96" height="48"></svg>"#;
        let svg =
            percent_encoding::utf8_percent_encode(svg_markup, percent_encoding::NON_ALPHANUMERIC)
                .to_string();
        let svg = format!("data:image/svg+xml,{svg}");
        assert_eq!(
            natural_data_uri_size(&svg, 1024),
            Some(((96.0, 48.0), svg_markup.len()))
        );
    }

    #[test]
    fn package_float_width_uses_bounded_reader_raster_decoders() {
        const TGA: &[u8] = &[
            0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2, 0, 1, 0, 24, 0, 0, 0, 0, 255, 255, 255,
        ];
        const JXR: &[u8] = include_bytes!("../tests/fixtures/jpeg-xr-gray-lossless.jxr");

        // TGA uses Reader's bounded additional-raster conversion path; JPEG XR
        // uses its cheaper orientation-aware header probe.
        assert_eq!(
            natural_package_raster_size(TGA, "illustration.tga"),
            Some((2.0, 1.0))
        );
        assert_eq!(
            natural_package_raster_size(JXR, "illustration.jxr"),
            Some((47.0, 39.0))
        );
        assert_eq!(
            natural_package_raster_size(include_bytes!("../icon.png"), "illustration.png"),
            Some({
                let (width, height) =
                    crate::epub_raster_dimensions(include_bytes!("../icon.png")).unwrap();
                (width as f32, height as f32)
            })
        );
        let jp2 = include_bytes!("../tests/fixtures/harbor-beacon.jp2");
        assert_eq!(
            natural_package_raster_size(jp2, "illustration.jp2"),
            Some({
                let (width, height) = crate::jpeg2000::dimensions(jp2).unwrap();
                (width as f32, height as f32)
            })
        );
    }

    pub(super) fn settings(mode: FloatMode) -> Settings {
        Settings {
            height: 1606,
            font_size: 40.0,
            line_height: 1.2,
            float_mode: mode,
            ..Settings::default()
        }
    }

    pub(super) fn open(name: &str, mode: FloatMode, chapter: usize) -> Probe {
        Probe::open(
            &crate::test_fixture(name),
            Engine::Parley,
            &[crate::test_fixture("fonts/NotoSans-Regular.ttf")],
            settings(mode),
            chapter,
        )
        .unwrap()
    }

    pub(super) fn marker(probe: &Probe, text: &str) -> (Anchor, HighlightRect) {
        let start = probe.matches(text)[0].clone();
        let end = Anchor {
            raw_caret: None,
            offset: start.offset + text.len(),
            ..start.clone()
        };
        let page = probe.page_for(&start).unwrap();
        let rect = probe.selection_rects(page, &probe.select_range(&start, &end).unwrap())[0];
        (start, rect)
    }

    fn capture(probe: &mut Probe, mode: FloatMode, chapter: usize) -> Vec<u8> {
        let frame = probe.capture(0).unwrap();
        if let Some(dir) = std::env::var_os("READER_FLOAT_CAPTURE_DIR") {
            let path = std::path::PathBuf::from(dir).join(format!("{mode:?}-{chapter}.png"));
            let settings = settings(mode);
            image::GrayImage::from_raw(settings.width, settings.height, frame.clone())
                .unwrap()
                .save(path)
                .unwrap();
        }
        frame
    }

    #[test]
    fn physical_left_and_right_match_stock_offsets_and_keep_touch_and_link_anchors() {
        let book = "render-floats.epub";
        for (chapter, text, side, card_x, neighbor_x, color, band_x) in [
            (
                0,
                [
                    "Left card",
                    "Left neighbor",
                    "Left clearance",
                    "Left ordinary",
                ],
                Side::Left,
                54,
                470,
                204,
                454,
            ),
            (
                1,
                [
                    "Right card",
                    "Right neighbor",
                    "Right clearance",
                    "Right ordinary",
                ],
                Side::Right,
                794,
                54,
                221,
                1200,
            ),
        ] {
            let mut original = open(book, FloatMode::Ignore, chapter);
            let original_frame = original.capture(0).unwrap();
            let original_source = marker(&original, text[1]).0;
            let control_pitch = marker(&original, text[3]).1.y - marker(&original, text[2]).1.y;
            for mode in [FloatMode::ContentHeight, FloatMode::PublisherHeight] {
                let mut probe = open(book, mode, chapter);
                let [card, neighbor, clear, ordinary] = text.map(|part| marker(&probe, part));
                assert_eq!(card.1.x, card_x);
                assert_eq!(neighbor.1.x, neighbor_x);
                assert_eq!(card.1.y, neighbor.1.y);
                assert_eq!(clear.1.x, 54);
                let clearance = clear.1.y - neighbor.1.y;
                if mode == FloatMode::PublisherHeight {
                    assert_eq!(clearance, 80);
                } else {
                    assert!((clearance - control_pitch).abs() <= 1);
                }
                assert!((ordinary.1.y - clear.1.y - control_pitch).abs() <= 1);
                assert_eq!(neighbor.0, original_source);
                let view_x = neighbor.1.x as f32 + 4.0;
                let view_y = neighbor.1.y as f32 + neighbor.1.height as f32 * 0.5;
                let tapped = probe.text_position_at(0, view_x, view_y).unwrap();
                assert_eq!(tapped.block, original_source.block);
                let target = if side == Side::Left {
                    "#left-end"
                } else {
                    "#right-end"
                };
                assert_eq!(
                    probe.link_href_in(probe.page_range(0), view_x, view_y),
                    Some(target)
                );
                let card_x = card.1.x as f32 + 4.0;
                let tap_card = probe.text_position_at(0, card_x, view_y).unwrap();
                assert_eq!(tap_card.block, card.0.block);
                assert_ne!(tap_card.block, tapped.block);

                let frame = capture(&mut probe, mode, chapter);
                let band = frame
                    .chunks_exact(1264)
                    .skip(54)
                    .take_while(|row| row[band_x] == color)
                    .count();
                assert!(band > 0);
                println!(
                    "{mode:?} {side:?} marks [(x,y)]={:?}, float band={} px",
                    [card.1, neighbor.1, clear.1, ordinary.1].map(|rect| (rect.x, rect.y)),
                    band
                );
                if mode == FloatMode::PublisherHeight {
                    assert_eq!(band, 80);
                }
                assert_ne!(frame, original_frame);
            }
            let mut rolled_back = open(book, FloatMode::Ignore, chapter);
            assert_eq!(rolled_back.capture(0).unwrap(), original_frame);
            assert_eq!(marker(&rolled_back, text[1]).0, original_source);
        }
    }

    #[test]
    fn simultaneous_exclusions_clear_one_side_and_release_line_width_after_the_footprint() {
        let book = "render-floats.epub";
        let mut opposed = open(book, FloatMode::PublisherHeight, 2);
        let [left, right, neighbor, clear_left, clear_both] = [
            "Opposed left",
            "Opposed right",
            "Opposing neighbor",
            "Left cleared only",
            "Both sides cleared",
        ]
        .map(|phrase| marker(&opposed, phrase).1);
        assert_eq!(
            (left.x, right.x, neighbor.x, clear_left.x, clear_both.x),
            (54, 794, 470, 54, 54)
        );
        assert_eq!((left.y, right.y, neighbor.y), (54, 54, 54));
        assert_eq!(clear_left.y, 214);
        assert!(clear_both.y >= 254);
        println!(
            "PublisherHeight opposed clear y={} / {}",
            clear_left.y, clear_both.y
        );
        let Renderer::Parley(renderer) = &opposed.renderer else {
            panic!("Parley required")
        };
        let page = opposed.page_range(0);
        let key = marker(&opposed, "Left cleared only").0.block;
        let layout = &renderer
            .paragraphs_in(page)
            .find(|p| p.key == key)
            .unwrap()
            .layout;
        assert_eq!(layout.get(0).unwrap().metrics().inline_max_coord, 740.0);
        capture(&mut opposed, FloatMode::PublisherHeight, 2);

        for (mode, count) in [
            (FloatMode::ContentHeight, 1),
            (FloatMode::PublisherHeight, 2),
        ] {
            let mut probe = open(book, mode, 3);
            let (anchor, begin) = marker(&probe, "Wrap begins here");
            assert_eq!(begin.x, 470);
            let Renderer::Parley(renderer) = &probe.renderer else {
                panic!("Parley required")
            };
            let layout = &renderer
                .paragraphs_in(probe.page_range(0))
                .find(|p| p.key == anchor.block)
                .unwrap()
                .layout;
            let widths: Vec<_> = layout
                .lines()
                .map(|line| {
                    (
                        line.metrics().inline_min_coord,
                        line.metrics().inline_max_coord,
                    )
                })
                .collect();
            assert!(widths.len() > count);
            assert_eq!(widths[..count], vec![(416.0, 1156.0); count]);
            assert!(widths[count..].iter().all(|width| *width == (0.0, 1156.0)));
            println!("{mode:?} wrap line contour={widths:?}");
            capture(&mut probe, mode, 3);
        }
    }

    #[test]
    fn authored_render_modes_fixture_and_unsupported_width_falls_back_per_float() {
        let ordinary = open("render-modes.epub", FloatMode::Ignore, 0);
        let candidate = open("render-modes.epub", FloatMode::PublisherHeight, 0);
        let (anchor, before) = marker(&ordinary, "Neighbor starts here");
        let (reopened, after) = marker(&candidate, "Neighbor starts here");
        assert_eq!(anchor, reopened);
        assert_eq!((before.x, after.x), (54, 470));
        assert!(after.y < before.y);

        let book = "render-floats.epub";
        let mut ordinary = open(book, FloatMode::Ignore, 4);
        let mut candidate = open(book, FloatMode::PublisherHeight, 4);
        assert_ne!(
            candidate.capture(0).unwrap(),
            ordinary.capture(0).unwrap(),
            "the supported multi-paragraph float should affect rendering"
        );
        for text in [
            "Malformed width card",
            "Nested card first",
            "Nested card second",
            "Fallback ordinary",
        ] {
            let (candidate_anchor, candidate_rect) = marker(&candidate, text);
            let (ordinary_anchor, ordinary_rect) = marker(&ordinary, text);
            assert_eq!(
                candidate_anchor, ordinary_anchor,
                "source anchor for {text}"
            );
            match text {
                "Malformed width card" => assert_eq!(candidate_rect, ordinary_rect),
                "Nested card first" | "Nested card second" => {
                    assert!(
                        candidate_rect.x > ordinary_rect.x,
                        "{text} should enter the right float"
                    )
                }
                "Fallback ordinary" => (),
                _ => unreachable!(),
            }
        }
    }

    #[test]
    fn a_tall_float_keeps_geometry_without_changing_saved_source_positions() {
        let book = "render-floats.epub";
        let mut ordinary = open(book, FloatMode::Ignore, 5);
        let mut overflow = open(book, FloatMode::PublisherHeight, 5);
        let Renderer::Parley(renderer) = &overflow.renderer else {
            panic!("Parley required")
        };
        assert!(renderer.uses_float_geometry());
        assert!(
            !renderer
                .limitations()
                .iter()
                .any(|msg| msg.contains("Float geometry"))
        );
        assert_ne!(overflow.capture(0).unwrap(), ordinary.capture(0).unwrap());
        let after = "Readable after geometry rollback";
        assert_eq!(marker(&ordinary, after).0, marker(&overflow, after).0);
    }
}

#[cfg(test)]
mod stacking_tests;
