//! Chapter-level saved-mark counts for the reflow Book Map.

#[derive(Clone, Copy, Default)]
pub(super) struct Counts {
    pub(super) bookmarks: usize,
    pub(super) highlights: usize,
    pub(super) notes: usize,
}

pub(super) fn add(counts: &mut [Counts], chapter: usize, highlight: bool, note: bool) -> bool {
    let Some(count) = counts.get_mut(chapter) else {
        return false;
    };
    if highlight {
        count.highlights = count.highlights.saturating_add(1);
    } else {
        count.bookmarks = count.bookmarks.saturating_add(1);
    }
    if note {
        count.notes = count.notes.saturating_add(1);
    }
    true
}
