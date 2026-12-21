//! Physical side margins on ordinary auto-width paragraphs.
use super::{BoxArea, TextBoxCandidate, constrained};
use crate::{
    BlockWidthMode, Settings,
    book_style::{BoxMargin, CssLength, ImageLength, Style, WritingMode, flow::Display},
    source::Source,
};

pub(super) fn candidate(style: &Style, settings: Settings, parent_width: u32) -> bool {
    (settings.publisher_horizontal_margins
        || settings.publisher_signed_horizontal_margins
        || style.user_horizontal_margin.iter().any(|enabled| *enabled)
        || style.base_horizontal_margin.iter().any(|enabled| *enabled))
        && ordinary_box(style, settings, parent_width)
        && style.horizontal_margin.iter().any(|margin| {
            matches!(margin, BoxMargin::Length(length) if length.pixels_with_settings(parent_width, &settings) > 0.0)
        })
}

/// A container (a boxed note, a sidebar) keeps its side margins outside its
/// border and padding, as in CSS and CREngine: the margin insets the box first,
/// then the border and padding inset its content.
pub(super) fn container_candidate(style: &Style, settings: Settings, parent_width: u32) -> bool {
    (settings.publisher_horizontal_margins
        || settings.publisher_signed_horizontal_margins
        || style.user_horizontal_margin.iter().any(|enabled| *enabled)
        || style.base_horizontal_margin.iter().any(|enabled| *enabled))
        && matches!(style.image_width, None | Some(ImageLength::Auto))
        && matches!(style.image_max_width, None | Some(ImageLength::Auto))
        && style.min_width.is_none()
        && style.horizontal_margin.iter().any(|margin| {
            matches!(margin, BoxMargin::Length(length) if length.pixels_with_settings(parent_width, &settings) > 0.0)
        })
}

fn ordinary_box(style: &Style, settings: Settings, parent_width: u32) -> bool {
    matches!(style.image_width, None | Some(ImageLength::Auto))
        && matches!(style.image_max_width, None | Some(ImageLength::Auto))
        && style.min_width.is_none()
        && constrained::plain_edges(style, settings, parent_width)
}

pub(super) fn inset(area: BoxArea, style: &Style, settings: Settings) -> Option<BoxArea> {
    let [left, right] = style
        .horizontal_margin
        .map(|margin| positive_pixels(margin, area.width, settings));
    let left = left?;
    let width = area.width.checked_sub(left)?.checked_sub(right?)?;
    if width < settings.styled_font(style.size_scale).ceil() as u32 || width == area.width {
        return None;
    }
    let mut inset = BoxArea::new(area.x + left, width, area.cell);
    inset.margin_room = [left, right?];
    Some(inset)
}

pub(super) fn positive_pixels(margin: BoxMargin, width: u32, settings: Settings) -> Option<u32> {
    let (negative, pixels) = resolved_edge(margin, width, settings)?;
    (!negative && (0.0..=width as f32).contains(&pixels)).then_some(pixels as u32)
}

pub(crate) fn signed_candidates(
    source: &Source,
    styles: &[Style],
    settings: Settings,
    parent_width: u32,
) -> Vec<TextBoxCandidate> {
    let full_width = full_width_parents(source, styles, settings, parent_width);
    candidates_with_parent(
        source,
        styles,
        settings,
        parent_width,
        |style| signed_candidate(style, settings, parent_width),
        |parent| full_width[parent],
    )
}

pub(crate) fn signed_candidate(style: &Style, settings: Settings, parent_width: u32) -> bool {
    (settings.publisher_signed_horizontal_margins
        || style.user_horizontal_margin.iter().any(|enabled| *enabled)
        || style.base_horizontal_margin.iter().any(|enabled| *enabled))
        && (ordinary_box(style, settings, parent_width)
            || constrained_signed_box(style, settings, parent_width))
        && style.horizontal_margin.iter().any(|margin| {
            resolved_edge(*margin, parent_width, settings).is_some_and(|(_, px)| px < 0.0)
        })
}

pub(crate) fn candidates(
    source: &Source,
    styles: &[Style],
    settings: Settings,
    parent_width: u32,
) -> Vec<TextBoxCandidate> {
    // Like CSS, a paragraph inside transparent full-width wrappers (a chapter
    // div, a promoted span) keeps its own margin box; a wrapper with its own
    // margins or paint stays with the container path.
    let full_width = full_width_parents(source, styles, settings, parent_width);
    // A paragraph inside a plain container that only has side margins (a
    // stanza, an epigraph) keeps its own margin too, inside the container's
    // inset box, as in CSS: indented verse lines inside an indented stanza.
    let margin_parents = plain_margin_parents(source, styles, settings, parent_width);
    candidates_with_parent(
        source,
        styles,
        settings,
        parent_width,
        |style| candidate(style, settings, parent_width),
        |parent| full_width[parent] || margin_parents[parent],
    )
}

fn plain_margin_parents(
    source: &Source,
    styles: &[Style],
    settings: Settings,
    parent_width: u32,
) -> Vec<bool> {
    let mut plain = Vec::with_capacity(styles.len());
    for (element, style) in source.elements.iter().zip(styles) {
        let in_plain = element.parent.is_some_and(|parent| plain[parent]);
        plain.push(
            element.tag == "body"
                || in_plain
                    && style.display == Display::Block
                    && style.writing_mode == WritingMode::Horizontal
                    && !style.flow.suppressed
                    && style.float_side.is_none()
                    && style.background.is_none()
                    && ordinary_box(style, settings, parent_width)
                    && style.horizontal_margin.iter().all(|margin| {
                        resolved_edge(*margin, parent_width, settings)
                            .is_some_and(|(negative, _)| !negative)
                    }),
        );
    }
    plain
}

fn candidates_with_parent(
    source: &Source,
    styles: &[Style],
    settings: Settings,
    parent_width: u32,
    accepts: impl Fn(&Style) -> bool,
    accepts_parent: impl Fn(usize) -> bool,
) -> Vec<TextBoxCandidate> {
    let mut candidates = vec![TextBoxCandidate::Unseen; styles.len()];
    let has_block_descendants = has_block_descendants(source, styles);
    for block in &source.blocks {
        let index = block.element;
        let element = &source.elements[index];
        let style = &styles[index];
        let native_block = matches!(
            crate::book_style::flow::Display::native(&element.tag),
            Display::Block
        );
        let has_supported_media = !block.images.is_empty()
            && block.images.iter().all(|image| {
                let image_style = &styles[image.element];
                matches!(
                    image_style.display,
                    Display::Inline | Display::InlineBlock | Display::Block
                ) && !image_style.flow.suppressed
                    && image_style.float_side.is_none()
                    && crate::float_layout::simple_box(image_style, parent_width, settings)
            });
        // A list item that draws no marker (an index entry, a contents line)
        // is laid out like a paragraph, so it keeps its own margin box too.
        let plain_item = matches!(style.display, Display::ListItem | Display::LegacyListItem)
            && style.marker == crate::list_marker::MarkerKind::None
            && style.generated.is_none()
            && block.list_item.is_none_or(|item| item.element == index);
        let eligible = candidates[index] == TextBoxCandidate::Unseen
            && (native_block || style.flow.reclassified_block || plain_item)
            && !has_block_descendants[index]
            && element.parent.is_some_and(&accepts_parent)
            && (style.display == Display::Block || plain_item)
            && style.writing_mode == WritingMode::Horizontal
            && !style.flow.suppressed
            && style.float_side.is_none()
            && accepts(style)
            && (block.list_item.is_none() || plain_item)
            && block.table_cell.is_none()
            && (!block.text.is_empty() || has_supported_media)
            && (block.images.is_empty() || has_supported_media)
            && block.ruby.is_empty();
        candidates[index] = if eligible {
            TextBoxCandidate::Simple
        } else {
            TextBoxCandidate::Unsupported
        };
    }
    candidates
}

pub(crate) fn has_block_descendants(source: &Source, styles: &[Style]) -> Vec<bool> {
    let mut descendants = vec![false; source.elements.len()];
    for block in &source.blocks {
        let block_style = &styles[block.element];
        if block_style.flow.suppressed || block_style.display == Display::Inline {
            continue;
        }
        let mut ancestor = source.elements[block.element].parent;
        while let Some(index) = ancestor {
            descendants[index] = true;
            ancestor = source.elements[index].parent;
        }
    }
    descendants
}

pub(super) fn full_width_parents(
    source: &Source,
    styles: &[Style],
    settings: Settings,
    parent_width: u32,
) -> Vec<bool> {
    // Computed simple block boxes can be transparent full-width containers
    // regardless of their native HTML tag; only the box guards below decide.
    let mut full_width = Vec::with_capacity(styles.len());
    for (element, style) in source.elements.iter().zip(styles) {
        let in_full_width = element.parent.is_some_and(|parent| full_width[parent]);
        full_width.push(
            element.tag == "body"
                || in_full_width
                    && style.display == Display::Block
                    && style.writing_mode == WritingMode::Horizontal
                    && !style.flow.suppressed
                    && style.float_side.is_none()
                    && style.background.is_none()
                    && ordinary_box(style, settings, parent_width)
                    && style.horizontal_margin.iter().all(|margin| {
                        resolved_edge(*margin, parent_width, settings) == Some((false, 0.0))
                    }),
        );
    }
    full_width
}

fn constrained_signed_box(style: &Style, settings: Settings, parent_width: u32) -> bool {
    settings.block_width == BlockWidthMode::PublisherWithConstraints
        && constrained::candidate(style)
        && constrained::plain_edges(style, settings, parent_width)
}

/// Keep the full publisher box for line wrapping and source mapping. The
/// painter clips the portion drawn outside the physical viewport.
pub(crate) fn signed_inset(
    x: u32,
    width: u32,
    style: &Style,
    settings: Settings,
    rtl: bool,
) -> Option<(i32, u32)> {
    let [left, right] = style
        .horizontal_margin
        .map(|margin| resolved_edge(margin, width, settings));
    let (_, left) = left?;
    let (_, right) = right?;
    if left >= 0.0 && right >= 0.0 {
        return None;
    }
    let (offset, box_width) = if constrained_signed_box(style, settings, width) {
        constrained::place(width, style, settings, rtl, [left, right], true)?
    } else if ordinary_box(style, settings, width) {
        (left, width as f32 - left - right)
    } else {
        return None;
    };
    if box_width < settings.styled_font(style.size_scale).ceil() {
        return None;
    }
    visible_box(x, offset, box_width, settings)
}

pub(super) fn visible_box(
    x: u32,
    offset: f32,
    box_width: f32,
    settings: Settings,
) -> Option<(i32, u32)> {
    let start = x as f32 + offset;
    let physical_left = settings.left_margin() as f32 + start;
    let physical_right = physical_left + box_width;
    let screen = settings.width as f32;
    // Limit extreme publisher geometry to one extra viewport on each side.
    if box_width < 1.0
        || !(-screen..screen).contains(&physical_left)
        || !(physical_right > 0.0 && physical_right <= 2.0 * screen)
    {
        return None;
    }
    Some((start as i32, box_width as u32))
}

pub(super) fn resolved_edge(
    margin: BoxMargin,
    width: u32,
    settings: Settings,
) -> Option<(bool, f32)> {
    let BoxMargin::Length(length) = margin else {
        return Some((false, 0.0));
    };
    let stored = match length {
        CssLength::Em(value)
        | CssLength::RootEm(value)
        | CssLength::ComputedEm { value, .. }
        | CssLength::Pixels(value)
        | CssLength::Physical(value) => f64::from(value),
        CssLength::Fraction(ratio) => f64::from(ratio) * 100.0,
    };
    if !stored.is_finite() {
        return None;
    }
    let scaled = length.for_dpi(settings.render_dpi);
    let mut pixels = scaled.box_pixels_with_settings(width, &settings);
    // With a nonzero content DPI, CREngine uses one pixel for a declared
    // length with a nonzero fixed-point value that rounds to zero.
    if pixels == 0.0 && settings.render_dpi != 0 && (stored * 256.0).round() != 0.0 {
        pixels = 1.0;
    }
    pixels.is_finite().then_some((stored < 0.0, pixels))
}

#[cfg(test)]
mod signed_tests;
#[cfg(test)]
mod tests;

#[cfg(test)]
mod block_candidates_tests {
    use super::*;
    use crate::publisher_padding::TextBoxCandidate;

    #[test]
    fn selected_base_stylesheet_margins_are_active_without_publisher_margin_mode() {
        let style = Style {
            horizontal_margin: [
                BoxMargin::Length(CssLength::Pixels(40.0)),
                BoxMargin::Length(CssLength::Pixels(20.0)),
            ],
            base_horizontal_margin: [true, true],
            ..Style::default()
        };

        // Owner decision 2026-12-19: Reader's own layout keeps book indents.
        assert!(Settings::default().publisher_horizontal_margins);
        assert!(candidate(&style, Settings::default(), 500));
    }

    #[test]
    fn simple_native_text_blocks_can_use_the_horizontal_margin_box() {
        let source = Source::parse(
            "<html><body><h1 id='heading'>Title</h1><div id='container'>Lead<p>Nested</p></div><div><span id='promoted'><h2 id='nested-heading'>Subhead</h2></span></div><div><x-box id='custom'><h3 id='custom-heading'>Custom</h3></x-box></div></body></html>",
        )
        .unwrap();
        let mut styles: Vec<_> = source
            .elements
            .iter()
            .map(|element| Style {
                display: Display::native(&element.tag),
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
        let heading = find("heading");
        let container = find("container");
        let promoted = find("promoted");
        let nested_heading = find("nested-heading");
        let custom = find("custom");
        let custom_heading = find("custom-heading");
        styles[promoted].display = Display::Block;
        styles[custom].display = Display::Block;
        for index in [heading, container, nested_heading, custom_heading] {
            styles[index].horizontal_margin = [
                BoxMargin::Length(CssLength::Pixels(12.0)),
                BoxMargin::Length(CssLength::Pixels(12.0)),
            ];
        }
        let settings = Settings {
            publisher_horizontal_margins: true,
            ..Settings::default()
        };
        let block_descendants = has_block_descendants(&source, &styles);
        let candidates = candidates(&source, &styles, settings, 600);
        assert!(matches!(candidates[heading], TextBoxCandidate::Simple));
        assert!(matches!(
            candidates[nested_heading],
            TextBoxCandidate::Simple
        ));
        assert!(matches!(
            candidates[custom_heading],
            TextBoxCandidate::Simple
        ));
        assert!(!matches!(candidates[container], TextBoxCandidate::Simple));
        assert!(!block_descendants[heading]);
        assert!(block_descendants[container]);
    }
}
