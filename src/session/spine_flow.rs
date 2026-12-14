//! Source-aware page composition at EPUB spine boundaries.
//!
//! The ordinary chapter layout remains independently paginated. A boundary
//! page can borrow only the unused tail of its host page and keeps separate
//! source ranges for both spine items so hit testing and anchors can retain
//! their original chapter identity.

use super::*;

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Segment {
    pub(super) chapter: usize,
    pub(super) page: usize,
    pub(super) range: Range<f32>,
    /// Vertical offset within the text area, excluding the top margin.
    pub(super) y: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct BoundaryPage {
    pub(super) previous: Segment,
    pub(super) following: Segment,
    /// The first source coordinate in the following chapter not painted on
    /// the shared page. The next page continues from this position.
    pub(super) following_offset: f32,
}

/// Find a safe boundary page. Never clip a line, cross an author-forced break
/// at the start of the following chapter, or cover note bands. The source
/// segments stay in logical spine order; physical page progression may be RTL.
pub(super) fn plan(
    previous: &Probe,
    previous_chapter: usize,
    previous_page: usize,
    following: &Probe,
    following_chapter: usize,
) -> Option<BoundaryPage> {
    if previous.settings.width != following.settings.width
        || previous.settings.height != following.settings.height
        || previous.settings.text_height() != following.settings.text_height()
        || previous.is_vertical()
        || following.is_vertical()
        || previous.spine_rtl != following.spine_rtl
        || previous.in_page_notes.is_some()
        || following.in_page_notes.is_some()
        || !previous.foreign_bands(previous_page).is_empty()
        || !following.foreign_bands(0).is_empty()
    {
        return None;
    }

    let previous_range = previous.page_range(previous_page);
    let previous_end = previous
        .lines
        .iter()
        .filter(|line| line.page_extent().end > previous_range.start)
        .filter(|line| line.page_extent().start < previous_range.end)
        .map(|line| line.page_extent().end.min(previous_range.end))
        .max_by(f32::total_cmp)?;
    let used = (previous_end - previous_range.start).ceil().max(0.0) as u32;
    let available = previous.settings.text_height().saturating_sub(used);
    if available < previous.settings.font_size.ceil() as u32 {
        return None;
    }

    let following_range = following.page_range(0);
    let first_line = following.lines.iter().find(|line| {
        line.page_extent().end > following_range.start
            && line.page_extent().start < following_range.end
    })?;
    // A leading publisher page break belongs to the chapter and must remain.
    if following.page_at(first_line.page_extent().start) != 0 {
        return None;
    }

    let cut = following_range.start + available as f32;
    let mut following_end = following
        .lines
        .iter()
        .filter(|line| line.page_extent().end > following_range.start)
        .filter(|line| line.page_extent().start < following_range.end)
        .map(|line| line.page_extent().end)
        .filter(|end| *end <= cut)
        .max_by(f32::total_cmp)?;
    // Keep one source line on the next page when the whole following item
    // would otherwise fit in the borrowed tail. That gives the next turn a
    // real location in the new item and avoids an empty continuation frame.
    if let Some(last_line) = following
        .lines
        .iter()
        .max_by(|a, b| a.page_extent().end.total_cmp(&b.page_extent().end))
        && following_end >= last_line.page_extent().end - 0.01
    {
        let last_start = last_line.page_extent().start;
        let Some(previous_end) = following
            .lines
            .iter()
            .map(|line| line.page_extent())
            .filter(|range| range.end <= last_start)
            .map(|range| range.end)
            .max_by(f32::total_cmp)
        else {
            return None;
        };
        following_end = previous_end;
    }
    let rows = (following_end - following_range.start).ceil() as u32;
    if rows == 0 {
        return None;
    }

    Some(BoundaryPage {
        previous: Segment {
            chapter: previous_chapter,
            page: previous_page,
            range: previous_range.start..previous_end,
            y: 0,
        },
        following: Segment {
            chapter: following_chapter,
            page: 0,
            range: following_range.start..following_range.start + rows as f32,
            y: used,
        },
        following_offset: following_range.start + rows as f32,
    })
}

/// Paint the following chapter's source range into the unused tail of the
/// previous chapter's page. Source layout is retained separately for routing.
pub(super) fn compose(
    previous: &mut Probe,
    following: &mut Probe,
    boundary: &BoundaryPage,
) -> Result<GrayImage> {
    let mut pixels = previous.capture(boundary.previous.page)?;
    let next = following.capture_range(boundary.following.range.clone())?;
    let width = previous.settings.width as usize;
    let height = previous.settings.height as usize;
    if pixels.len() != width * height || next.len() != width * height {
        return Err("The shared spine page has incorrect dimensions".into());
    }
    let source_y = following.settings.top_margin() as usize;
    let target_y = (previous.settings.top_margin() + boundary.following.y) as usize;
    let rows = boundary.following.range.end - boundary.following.range.start;
    let rows = rows.ceil() as usize;
    if source_y + rows > height || target_y + rows > height {
        return Err("The shared spine page exceeds the viewport".into());
    }
    let source = source_y * width..(source_y + rows) * width;
    let target = target_y * width..(target_y + rows) * width;
    pixels[target].copy_from_slice(&next[source]);
    Ok(GrayImage {
        width: previous.settings.width,
        height: previous.settings.height,
        pixels,
    })
}
