//! Map stock XPointers and physical page rectangles to saved Reader marks.

use super::*;
use crate::Anchor;
use crate::fixed_text::PdfTextRect;
use crate::library::HighlightPage;
use exchange::{Mark, PageBox, PageBoxes, Place, Range};
use std::num::NonZeroU32;

pub(super) fn raw_bookmark(mark: &Bookmark) -> bool {
    mark.position
        .anchor
        .as_ref()
        .is_some_and(|anchor| anchor.raw_caret.is_some())
}

pub(super) fn raw_highlight(mark: &Highlight) -> bool {
    mark.selection.start.raw_caret.is_some() || mark.selection.end.raw_caret.is_some()
}

impl Reader {
    pub(super) fn export_transfer_marks(
        &self,
        source: &Path,
        state: &BookState,
    ) -> Result<(Vec<Mark>, usize)> {
        with_storage(|| {
            let result = if let Some(fixed) = &self.fixed {
                let points = state
                    .bookmarks
                    .iter()
                    .filter(|mark| !raw_bookmark(mark))
                    .filter_map(|mark| export_fixed_bookmark(mark, fixed.reading.count()));
                let ranges = state
                    .pdf_highlights
                    .iter()
                    .filter_map(|mark| export_fixed_highlight(mark, &fixed.reading));
                points.chain(ranges).collect::<Vec<_>>()
            } else {
                let mut book = match self
                    .active
                    .as_ref()
                    .filter(|active| active.reading.config.book.as_path() == source)
                {
                    Some(active) => active.reading.config.open_book(),
                    None => Book::open(source),
                }
                .map_err(io::Error::other)?;
                let mut marks = Vec::new();
                for mark in &state.bookmarks {
                    if raw_bookmark(mark) {
                        continue;
                    }
                    if let Some(anchor) = &mark.position.anchor
                        && let Ok(place) = crate::cre_pointer::encode(&mut book, anchor, false)
                    {
                        marks.push(Mark {
                            place: Place::Pointer(place),
                            created: mark.created_at,
                            updated: mark.updated_at,
                            chapter: mark.chapter_title.clone(),
                            text: mark.label.clone(),
                            text_edited: false,
                            note: mark.note.clone(),
                            highlight: None,
                        });
                    }
                }
                for mark in &state.highlights {
                    if raw_highlight(mark) {
                        continue;
                    }
                    if let Ok(start) =
                        crate::cre_pointer::encode(&mut book, &mark.selection.start, false)
                        && let Ok(end) =
                            crate::cre_pointer::encode(&mut book, &mark.selection.end, true)
                    {
                        marks.push(Mark {
                            place: Place::Pointer(start.clone()),
                            created: mark.created_at,
                            updated: mark.updated_at,
                            chapter: mark.chapter_title.clone(),
                            text: mark
                                .edited_text
                                .clone()
                                .unwrap_or_else(|| mark.selection.text.clone()),
                            text_edited: mark.edited_text.is_some(),
                            note: None,
                            highlight: Some(exchange::Highlight {
                                note: mark.note.clone(),
                                style: mark.style,
                                color: mark.color,
                                range: Range::Text { start, end },
                            }),
                        });
                    }
                }
                marks
            };
            let unavailable =
                state.bookmarks.len() + state.highlights.len() + state.pdf_highlights.len()
                    - result.len();
            Ok((result, unavailable))
        })
        .map_err(Into::into)
    }

    pub(super) fn apply_transfer(
        &self,
        source: &Path,
        snapshot: exchange::Snapshot,
        state: &mut BookState,
        keep_all: bool,
    ) -> Result<Summary> {
        if let Some(fixed) = &self.fixed {
            return Ok(apply_fixed_transfer(
                state,
                snapshot,
                &fixed.reading,
                keep_all,
                || Ok(()),
            )?);
        }
        // Stock XPointer snapshots cannot represent positions inside collapsed
        // whitespace. In particular, their timestamp cutoff must not delete
        // such local marks merely because they could not appear remotely.
        let fixed_format = snapshot.fixed;
        let incomplete = snapshot.incomplete;
        let datetime = snapshot.datetime;
        let mut points = Vec::new();
        let mut ranges = Vec::new();
        // The remote format cannot express these marks. Count them as
        // unavailable so a timestamp cutoff never deletes unseen local data.
        let mut unavailable = snapshot.unavailable
            + state
                .bookmarks
                .iter()
                .filter(|mark| raw_bookmark(mark))
                .count()
            + state
                .highlights
                .iter()
                .filter(|mark| raw_highlight(mark))
                .count();
        if let Some(active) = &self.active {
            let (mapped, missing) = with_storage(|| {
                let mut book = active
                    .reading
                    .config
                    .open_book()
                    .map_err(io::Error::other)?;
                let mut mapped = Vec::new();
                let mut missing = 0;
                for mark in snapshot.marks {
                    if let Some(mark) = load_reflow_mark(mark, &mut book) {
                        mapped.push(mark);
                    } else {
                        missing += 1;
                    }
                }
                Ok((mapped, missing))
            })?;
            unavailable += missing;
            for mark in mapped {
                match mark {
                    TextMark::Point(point) => points.push(point),
                    TextMark::Range(a, b, mark, details) => {
                        let selection =
                            active
                                .reading
                                .anchored_quote(&a, &b)
                                .ok()
                                .filter(|selected| {
                                    mark.text_edited || same_words(&selected.text, &mark.text)
                                });
                        if let Some(selection) = selection {
                            let edited_text = mark.text_edited.then(|| mark.text.clone());
                            ranges.push(Highlight {
                                edited_text,
                                chapter_title: mark.chapter,
                                created_at: mark.created,
                                updated_at: mark.updated,
                                color: details.color,
                                style: details.style,
                                selection,
                                note: details.note,
                            });
                        } else {
                            unavailable += 1;
                        }
                    }
                }
            }
        }
        Ok(merge_transfer(
            state,
            fixed_format,
            incomplete,
            datetime,
            keep_all,
            points,
            ranges,
            Vec::new(),
            unavailable,
        ))
    }
}

/// Apply fixed-page transfer records through the same validation and merge
/// path used by the foreground import workflow. The reader can be a short
/// lived provider opened by the background review worker.
pub(super) fn apply_fixed_transfer(
    state: &mut BookState,
    snapshot: exchange::Snapshot,
    reader: &crate::fixed_session::FixedReading,
    keep_all: bool,
    mut check: impl FnMut() -> std::result::Result<(), &'static str>,
) -> std::result::Result<Summary, &'static str> {
    let incomplete = snapshot.incomplete;
    let datetime = snapshot.datetime;
    let mut points = Vec::new();
    let mut fixed_ranges = Vec::new();
    let mut unavailable = snapshot.unavailable
        + state
            .bookmarks
            .iter()
            .filter(|mark| raw_bookmark(mark))
            .count()
        + state
            .highlights
            .iter()
            .filter(|mark| raw_highlight(mark))
            .count();
    for mark in snapshot.marks {
        check()?;
        match load_fixed_mark(mark, reader) {
            Some(FixedMark::Point(point)) => points.push(point),
            Some(FixedMark::Range(range)) => fixed_ranges.push(range),
            None => unavailable += 1,
        }
    }
    check()?;
    Ok(merge_transfer(
        state,
        true,
        incomplete,
        datetime,
        keep_all,
        points,
        Vec::new(),
        fixed_ranges,
        unavailable,
    ))
}

/// Apply the exact existing merge rules to an isolated state snapshot.
pub(super) fn merge_transfer(
    state: &mut BookState,
    fixed_format: bool,
    incomplete: bool,
    datetime: i64,
    keep_all: bool,
    points: Vec<Bookmark>,
    ranges: Vec<Highlight>,
    fixed_ranges: Vec<PdfHighlight>,
    unavailable: usize,
) -> Summary {
    let mut summary = Summary {
        unavailable,
        ..Summary::default()
    };
    let cutoff = (!keep_all
        && !incomplete
        && unavailable == 0
        && !(points.is_empty() && ranges.is_empty() && fixed_ranges.is_empty()))
    .then_some(datetime);
    merge(
        &mut state.bookmarks,
        points,
        cutoff,
        |mark| mark.updated_at.or(mark.created_at),
        |a, b| {
            !raw_bookmark(a)
                && match (&a.position.anchor, &b.position.anchor) {
                    (Some(a), Some(b)) => a == b,
                    (None, None) => a.position.page == b.position.page,
                    _ => false,
                }
        },
        &mut summary,
    );
    if fixed_format {
        merge(
            &mut state.pdf_highlights,
            fixed_ranges,
            cutoff,
            |mark| mark.updated_at.or(mark.created_at),
            |a, b| a.page == b.page && same_pdf_highlight(a, b),
            &mut summary,
        );
    } else {
        merge(
            &mut state.highlights,
            ranges,
            cutoff,
            |mark| mark.updated_at.or(mark.created_at),
            |a, b| {
                !raw_highlight(a)
                    && crate::library::raw_positions::same_selection_start(
                        &a.selection,
                        &b.selection,
                    )
            },
            &mut summary,
        );
    }
    summary
}

fn merge<T>(
    saved: &mut Vec<T>,
    incoming: Vec<T>,
    cutoff: Option<i64>,
    touched: impl Fn(&T) -> Option<i64>,
    same_place: impl Fn(&T, &T) -> bool,
    summary: &mut Summary,
) {
    if let Some(cutoff) = cutoff {
        let before = saved.len();
        saved.retain(|local| {
            touched(local).is_none_or(|time| time >= cutoff)
                || incoming.iter().any(|remote| same_place(local, remote))
        });
        summary.removed += before - saved.len();
    }
    for mark in incoming {
        if let Some(local) = saved.iter_mut().find(|local| same_place(local, &mark)) {
            if let (Some(old), Some(new)) = (touched(local), touched(&mark))
                && new > old
            {
                *local = mark;
                summary.updated += 1;
            }
        } else {
            saved.push(mark);
            summary.added += 1;
        }
    }
}

pub(super) fn same_words(left: &str, right: &str) -> bool {
    left.split_whitespace().eq(right.split_whitespace())
}

fn export_fixed_bookmark(mark: &Bookmark, count: usize) -> Option<Mark> {
    let index = mark.position.page;
    (index < count).then_some(())?;
    Some(Mark {
        place: Place::Page(NonZeroU32::new(u32::try_from(index + 1).ok()?)?),
        created: mark.created_at,
        updated: mark.updated_at,
        chapter: mark.chapter_title.clone(),
        text: mark.label.clone(),
        text_edited: false,
        note: mark.note.clone(),
        highlight: None,
    })
}

fn export_fixed_highlight(
    mark: &PdfHighlight,
    reader: &crate::fixed_session::FixedReading,
) -> Option<Mark> {
    if !mark.is_valid() {
        return None;
    }
    let mut parts = Vec::new();
    for (index, bounds, _) in mark.parts() {
        let (w, h) = reader.annotation_page_size(index).ok()?;
        let boxes = bounds
            .iter()
            .map(|bounds| {
                let x = f64::from(bounds.x0) * f64::from(w);
                let y = f64::from(bounds.y0) * f64::from(h);
                PageBox {
                    x,
                    y,
                    w: f64::from(bounds.x1) * f64::from(w) - x,
                    h: f64::from(bounds.y1) * f64::from(h) - y,
                }
            })
            .collect();
        parts.push(PageBoxes {
            page: NonZeroU32::new(u32::try_from(index.checked_add(1)?).ok()?)?,
            boxes,
        });
    }
    if parts.len() > exchange::MAX_PAGES
        || parts.iter().map(|part| part.boxes.len()).sum::<usize>() > exchange::MAX_BOXES
    {
        return None;
    }
    let range = if parts.len() == 1 {
        Range::Boxes(parts.pop()?.boxes)
    } else {
        Range::MultiBoxes(parts)
    };
    Some(Mark {
        place: Place::Page(NonZeroU32::new(u32::try_from(mark.page + 1).ok()?)?),
        created: mark.created_at,
        updated: mark.updated_at,
        chapter: mark.chapter_title.clone(),
        text: mark
            .edited_text
            .clone()
            .unwrap_or_else(|| mark.text.clone()),
        text_edited: mark.edited_text.is_some(),
        note: None,
        highlight: Some(exchange::Highlight {
            note: mark.note.clone(),
            style: mark.style,
            color: mark.color,
            range,
        }),
    })
}

enum FixedMark {
    Point(Bookmark),
    Range(PdfHighlight),
}

fn load_fixed_mark(mark: Mark, reader: &crate::fixed_session::FixedReading) -> Option<FixedMark> {
    let Place::Page(page) = mark.place else {
        return None;
    };
    let edited_text = mark.text_edited.then(|| mark.text.clone());
    let index = page.get() as usize - 1;
    if index >= reader.count() {
        return None;
    }
    let Some(details) = mark.highlight else {
        return Some(FixedMark::Point(Bookmark {
            note: mark.note,
            updated_at: mark.updated,
            chapter_title: mark.chapter,
            created_at: mark.created,
            label: label(mark.text, || format!("Page {page}")),
            position: ReadingPosition {
                chapter: 0,
                page: index,
                anchor: None,
            },
        }));
    };
    let parts = match details.range {
        Range::Boxes(boxes) => vec![PageBoxes { page, boxes }],
        Range::MultiBoxes(parts) => parts,
        Range::Text { .. } => return None,
    };
    let mut checked = Vec::with_capacity(parts.len());
    let mut selected = Vec::with_capacity(parts.len());
    for part in parts {
        let part_page = part.page.get() as usize - 1;
        if part_page >= reader.count() {
            return None;
        }
        let (width, height) = reader.annotation_page_size(part_page).ok()?;
        let (width, height) = (f64::from(width), f64::from(height));
        let mut bounds = Vec::new();
        for rect in part.boxes {
            let right = rect.x + rect.w;
            let bottom = rect.y + rect.h;
            if right > width + 1.0 || bottom > height + 1.0 {
                return None;
            }
            bounds.push(PdfTextRect {
                x0: (rect.x / width).clamp(0., 1.) as f32,
                y0: (rect.y / height).clamp(0., 1.) as f32,
                x1: (right / width).clamp(0., 1.) as f32,
                y1: (bottom / height).clamp(0., 1.) as f32,
            });
        }
        let page_text = reader.page_text(part_page).ok()?;
        let words = page_text
            .words
            .iter()
            .filter(|word| {
                let x = (word.bounds.x0 + word.bounds.x1) / 2.;
                let y = (word.bounds.y0 + word.bounds.y1) / 2.;
                bounds
                    .iter()
                    .any(|rect| x >= rect.x0 && x <= rect.x1 && y >= rect.y0 && y <= rect.y1)
            })
            .map(|word| page_text.text.get(word.bytes.clone()))
            .collect::<Option<Vec<_>>>()?;
        if words.is_empty() {
            return None;
        }
        selected.push(words.join(" "));
        checked.push((part_page, bounds));
    }
    // KOReader concatenates the extracted page strings, which may or may not
    // include a newline at a physical page break. Compare every non-space
    // character before reconstructing Reader's explicit page separators.
    if edited_text.is_some() {
        // Geometry supplies the source quote; the exchanged quote is a user
        // display override and cannot validate the selection's placement.
    } else if selected.len() == 1 {
        if !same_words(&selected[0], &mark.text) {
            return None;
        }
    } else if selected
        .iter()
        .flat_map(|s| s.chars())
        .filter(|c| !c.is_whitespace())
        .ne(mark.text.chars().filter(|c| !c.is_whitespace()))
    {
        return None;
    }
    let mut text = String::new();
    let mut continuation = Vec::new();
    let mut checked = checked.into_iter();
    let (first_page, bounds) = checked.next()?;
    if first_page != index {
        return None;
    }
    text.push_str(if edited_text.is_some() {
        selected.first()?
    } else if selected.len() == 1 {
        &mark.text
    } else {
        selected.first()?
    });
    for ((part_page, part_bounds), part_text) in checked.zip(selected.iter().skip(1)) {
        text.push('\n');
        continuation.push(HighlightPage {
            page: part_page,
            bounds: part_bounds,
            text_offset: text.len(),
        });
        text.push_str(part_text);
    }
    let mark = PdfHighlight {
        edited_text,
        chapter_title: mark.chapter,
        created_at: mark.created,
        updated_at: mark.updated,
        color: details.color,
        style: details.style,
        page: index,
        bounds,
        text,
        note: details.note,
        continuation,
    };
    mark.is_valid().then_some(FixedMark::Range(mark))
}

pub(super) enum TextMark {
    Point(Bookmark),
    Range(Anchor, Anchor, Mark, exchange::Highlight),
}

pub(super) fn load_reflow_mark(mut mark: Mark, book: &mut Book) -> Option<TextMark> {
    let Place::Pointer(value) = &mark.place else {
        return None;
    };
    let version = Some(crate::cre_pointer::DOM_VERSION);
    let p = crate::cre_pointer::resolve(book, value, version).ok()?;
    let Some(details) = mark.highlight.take() else {
        let bookmark = Bookmark {
            note: mark.note,
            updated_at: mark.updated,
            chapter_title: mark.chapter,
            created_at: mark.created,
            label: label(mark.text, || book.chapters[p.chapter].label.clone()),
            position: ReadingPosition {
                chapter: p.chapter,
                page: 0,
                anchor: Some(p.anchor),
            },
        };
        return Some(TextMark::Point(bookmark));
    };
    let Range::Text { start, end } = &details.range else {
        return None;
    };
    if value != start {
        return None;
    }
    let end = crate::cre_pointer::resolve(book, end, version).ok()?;
    Some(TextMark::Range(p.anchor, end.anchor, mark, details))
}

fn label(text: String, default: impl FnOnce() -> String) -> String {
    if text.trim().is_empty() {
        default()
    } else {
        text
    }
}
