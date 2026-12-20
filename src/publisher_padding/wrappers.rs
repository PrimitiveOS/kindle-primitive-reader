//! Publisher widths on direct body wrappers made of ordinary paragraphs.
use super::{Source, Style, TextBoxCandidate, text_box_candidates_with_parent};
use crate::{
    Settings,
    block_margins::collapsible_wrapper,
    book_style::{BoxMargin, ImageLength, WritingMode, flow::Display},
};

pub(super) fn candidates(
    source: &Source,
    styles: &[Style],
    width: u32,
    settings: Settings,
) -> Vec<bool> {
    let ordinary_geometry = |style: &Style| {
        matches!(style.image_height, None | Some(ImageLength::Auto))
            && style.min_width.is_none()
            && matches!(style.image_max_height, None | Some(ImageLength::Auto))
            && style.clear == Default::default()
            && style.borders.is_none()
            && style.page_breaks == Default::default()
            && style
                .padding
                .iter()
                .chain(&style.vertical_padding)
                .all(|edge| edge.box_pixels_with_settings(width, &settings) == 0.0)
            // Reader's own layout drops publisher vertical margins, so they
            // cannot change a sized wrapper's geometry there.
            && (settings.block_margins == crate::BlockMarginMode::Ignore
                || style
                    .vertical_margin
                    .iter()
                    .all(|edge| edge.box_pixels_with_settings(width, &settings) == 0.0))
    };
    // Reader's own layout keeps a sized wrapper's frame and padding around its
    // narrower column (summary and letter boxes), as KOReader does.
    let framed_geometry = |style: &Style| {
        settings.block_margins == crate::BlockMarginMode::Ignore
            && settings.block_width == crate::BlockWidthMode::PublisherWithConstraints
            && matches!(style.image_height, None | Some(ImageLength::Auto))
            && style.min_width.is_none()
            && matches!(style.image_max_height, None | Some(ImageLength::Auto))
            // `clear` moves the box below floats but does not change its width.
            && style
                .padding
                .iter()
                .chain(&style.vertical_padding)
                .all(|edge| edge.box_pixels_with_settings(width, &settings) >= 0.0)
    };
    // The wrapper sits in the body's column: directly, or (in Reader's own
    // layout) inside plain sections that do not move or narrow it.
    let reader_column = settings.block_margins == crate::BlockMarginMode::Ignore
        && settings.block_width == crate::BlockWidthMode::PublisherWithConstraints;
    let plain_path_to_body = |mut element: usize| {
        for _ in 0..16 {
            let node = &source.elements[element];
            if node.tag == "body" {
                return true;
            }
            let style = &styles[element];
            if !reader_column
                || !collapsible_wrapper(&node.tag)
                || style.flow.suppressed
                || style.float_side.is_some()
                || style.display != Display::Block
                || style.borders.is_some()
                || !matches!(style.image_width, None | Some(ImageLength::Auto))
                || style.min_width.is_some()
                || style
                    .padding
                    .iter()
                    .any(|edge| edge.box_pixels_with_settings(width, &settings) != 0.0)
                || style.horizontal_margin.iter().any(|margin| {
                    !matches!(margin, BoxMargin::Length(length)
                        if length.box_pixels_with_settings(width, &settings) == 0.0)
                })
            {
                return false;
            }
            let Some(parent) = node.parent else {
                return false;
            };
            element = parent;
        }
        false
    };
    // An eligible wrapper needs at least one retained paragraph.
    let mut wrappers = source
        .elements
        .iter()
        .zip(styles)
        .map(|(element, style)| {
            (collapsible_wrapper(&element.tag)
                && element
                    .parent
                    .is_some_and(|parent| plain_path_to_body(parent))
                && !style.flow.suppressed
                && style.float_side.is_none()
                && style.display == Display::Block
                && style.writing_mode == WritingMode::Horizontal
                && matches!(
                    style.image_width,
                    Some(ImageLength::Pixels(_) | ImageLength::Fraction(_))
                )
                && (ordinary_geometry(style) || framed_geometry(style)))
            .then_some(false)
        })
        .collect::<Vec<_>>();
    if !wrappers.contains(&Some(false)) {
        return Vec::new();
    }
    let paragraphs = text_box_candidates_with_parent(
        source,
        styles,
        |style| {
            ordinary_geometry(style)
                && matches!(style.image_width, None | Some(ImageLength::Auto))
                && matches!(style.image_max_width, None | Some(ImageLength::Auto))
                && style.horizontal_margin.iter().all(|margin| match margin {
                    BoxMargin::Auto => true,
                    BoxMargin::Length(length) => {
                        length.box_pixels_with_settings(width, &settings) == 0.0
                    }
                })
        },
        |parent| wrappers[parent].is_some(),
    );

    // Reader's own layout also accepts headings and plain lists inside a
    // sized wrapper (chapter-summary boxes): each keeps its own geometry
    // within the wrapper's narrower column.
    let reader_layout = settings.block_margins == crate::BlockMarginMode::Ignore
        && settings.block_width == crate::BlockWidthMode::PublisherWithConstraints;
    let within = |mut element: usize, ancestor: usize| {
        for _ in 0..64 {
            if element == ancestor {
                return true;
            }
            let Some(parent) = source.elements[element].parent else {
                return false;
            };
            element = parent;
        }
        false
    };
    let plain_child = |index: usize| {
        let style = &styles[index];
        let tag = source.elements[index].tag.as_str();
        let heading = matches!(tag, "h1" | "h2" | "h3" | "h4" | "h5" | "h6");
        let list = matches!(tag, "ul" | "ol");
        if !reader_layout
            || !(heading || list)
            || style.float_side.is_some()
            || style.writing_mode != WritingMode::Horizontal
            || !matches!(style.image_width, None | Some(ImageLength::Auto))
        {
            return false;
        }
        let mut blocks = source
            .blocks
            .iter()
            .filter(|block| within(block.element, index))
            .peekable();
        blocks.peek().is_some()
            && blocks.all(|block| {
                block.images.is_empty()
                    && block.ruby.is_empty()
                    && block.table_cell.is_none()
                    && !block.text.is_empty()
                    && if heading {
                        block.element == index
                    } else {
                        block.list_item.is_some()
                    }
            })
    };
    for (index, element) in source.elements.iter().enumerate() {
        if let Some(parent) = element.parent
            && wrappers[parent].is_some()
            && !element.selector_only
            && !styles[index].flow.suppressed
        {
            wrappers[parent] = (paragraphs[index] == TextBoxCandidate::Simple
                || plain_child(index))
            .then_some(true);
        }
    }
    for block in &source.blocks {
        // Text owned by the wrapper itself has a different formatting path.
        wrappers[block.element] = None;
    }
    wrappers
        .into_iter()
        .map(|item| item == Some(true))
        .collect()
}
