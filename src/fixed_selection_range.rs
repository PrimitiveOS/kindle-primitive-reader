//! Reconstruct a saved annotation in document reading order using upright word geometry.
use super::{FixedReading, PdfSelection, PdfSelectionEndpoint, Result};
use crate::fixed_text::{PdfPageText, PdfTextRect};
use crate::library::{
    HighlightPage, MAX_HIGHLIGHT_TEXT_BYTES, MAX_PDF_HIGHLIGHT_BOUNDS, PdfHighlight,
};

fn endpoint(text: &PdfPageText, regions: &[PdfTextRect], last: bool) -> Option<usize> {
    let mut indices = text.words.iter().enumerate().filter_map(|(index, word)| {
        let x = (word.bounds.x0 + word.bounds.x1) / 2.0;
        let y = (word.bounds.y0 + word.bounds.y1) / 2.0;
        regions
            .iter()
            .any(|rect| rect.x0 <= x && x <= rect.x1 && rect.y0 <= y && y <= rect.y1)
            .then_some(index)
    });
    if last {
        indices.next_back()
    } else {
        indices.next()
    }
}

pub(super) fn line_regions(
    document: &PdfPageText,
    first: usize,
    last: usize,
) -> Result<Vec<PdfTextRect>> {
    let words = &document.words[first..=last];
    if words.len() <= MAX_PDF_HIGHLIGHT_BOUNDS {
        return Ok(words.iter().map(|word| word.bounds).collect());
    }
    let mut regions: Vec<PdfTextRect> = Vec::new();
    let mut lines = document.lines.iter().peekable();
    let mut previous = None;
    for word in words {
        while lines
            .peek()
            .is_some_and(|line| line.bytes.end <= word.bytes.start)
        {
            lines.next();
        }
        let current = lines
            .peek()
            .filter(|line| line.bytes.start <= word.bytes.start && word.bytes.end <= line.bytes.end)
            .map(|line| line.bytes.start);
        if current.is_some()
            && current == previous
            && let Some(rect) = regions.last_mut()
        {
            rect.x0 = rect.x0.min(word.bounds.x0);
            rect.x1 = rect.x1.max(word.bounds.x1);
            rect.y0 = rect.y0.min(word.bounds.y0);
            rect.y1 = rect.y1.max(word.bounds.y1);
        } else {
            if regions.len() == MAX_PDF_HIGHLIGHT_BOUNDS {
                return Err("This page exceeds the highlight geometry limit".into());
            }
            regions.push(word.bounds);
        }
        previous = current;
    }
    Ok(regions)
}

pub(super) fn byte_regions(
    document: &PdfPageText,
    start: usize,
    end: usize,
) -> Result<Vec<PdfTextRect>> {
    if start >= end
        || end > document.text.len()
        || !document.text.is_char_boundary(start)
        || !document.text.is_char_boundary(end)
    {
        return Err("The selected character range is unavailable".into());
    }
    let mut regions: Vec<PdfTextRect> = Vec::new();
    let mut previous_line = None;
    for span in document
        .character_spans
        .iter()
        .filter(|span| span.bytes.start < end && start < span.bytes.end)
    {
        let line_index = document
            .lines
            .partition_point(|line| line.bytes.end <= span.bytes.start);
        let line = document
            .lines
            .get(line_index)
            .filter(|line| line.bytes.start <= span.bytes.start && span.bytes.end <= line.bytes.end)
            .map(|_| line_index);
        if line.is_some()
            && line == previous_line
            && let Some(rect) = regions.last_mut()
        {
            rect.x0 = rect.x0.min(span.bounds.x0);
            rect.x1 = rect.x1.max(span.bounds.x1);
            rect.y0 = rect.y0.min(span.bounds.y0);
            rect.y1 = rect.y1.max(span.bounds.y1);
        } else {
            if regions.len() == MAX_PDF_HIGHLIGHT_BOUNDS {
                return Err("This page exceeds the highlight geometry limit".into());
            }
            regions.push(span.bounds);
        }
        previous_line = line;
    }
    if regions.is_empty() {
        return Err("The selected character geometry is unavailable".into());
    }
    Ok(regions)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn character_range_geometry_keeps_only_selected_caret_clusters() {
        let rect = |x0, x1| PdfTextRect {
            x0,
            y0: 0.1,
            x1,
            y1: 0.2,
        };
        let document = PdfPageText {
            text: "ab cd".into(),
            lines: vec![crate::fixed_text::PdfTextSpan {
                bytes: 0..5,
                bounds: rect(0.0, 0.5),
            }],
            character_spans: vec![
                crate::fixed_text::PdfTextSpan {
                    bytes: 0..1,
                    bounds: rect(0.0, 0.1),
                },
                crate::fixed_text::PdfTextSpan {
                    bytes: 1..2,
                    bounds: rect(0.1, 0.2),
                },
                crate::fixed_text::PdfTextSpan {
                    bytes: 3..4,
                    bounds: rect(0.3, 0.4),
                },
                crate::fixed_text::PdfTextSpan {
                    bytes: 4..5,
                    bounds: rect(0.4, 0.5),
                },
            ],
            ..PdfPageText::default()
        };

        assert_eq!(byte_regions(&document, 1, 2).unwrap(), vec![rect(0.1, 0.2)]);
        assert_eq!(byte_regions(&document, 0, 5).unwrap(), vec![rect(0.0, 0.5)]);
    }
}

impl FixedReading {
    /// Move a saved fixed-page highlight edge by one word, crossing an
    /// adjacent reading page when the current edge reaches a page boundary.
    pub(crate) fn step_saved_mark_boundary(
        &self,
        saved: &PdfHighlight,
        start: bool,
        direction: i8,
    ) -> Result<PdfHighlight> {
        if direction == 0 {
            return Ok(saved.clone());
        }
        let direction = direction.signum();
        let (last_page, last_bounds, _) =
            saved.parts().last().ok_or("The selection is unavailable")?;
        let first_source = self.selection_document(saved.page)?;
        let first_word = endpoint(&first_source, &saved.bounds, false)
            .ok_or("The start of the saved selection no longer matches this text layer")?;
        let last_source = if last_page == saved.page {
            first_source.clone()
        } else {
            self.selection_document(last_page)?
        };
        let last_word = endpoint(&last_source, last_bounds, true)
            .ok_or("The end of the saved selection no longer matches this text layer")?;
        let boundary_page = if start { saved.page } else { last_page };
        let mut next_first_page = saved.page;
        let mut next_first_source = first_source;
        let mut next_first_word = first_word;
        let mut next_last_page = last_page;
        let mut next_last_source = last_source;
        let mut next_last_word = last_word;

        let source = if start {
            &next_first_source
        } else {
            &next_last_source
        };
        let current_word = if start { first_word } else { last_word };
        let target = if direction < 0 {
            current_word.checked_sub(1)
        } else {
            current_word
                .checked_add(1)
                .filter(|index| *index < source.words.len())
        };

        if let Some(target) = target {
            if start {
                next_first_word = target;
            } else {
                next_last_word = target;
            }
        } else {
            let adjacent_page = self
                .next_reading_page(boundary_page, isize::from(direction))
                .ok_or("That highlight edge cannot move farther in this document")?;
            let adjacent_source = self.selection_document(adjacent_page)?;
            let adjacent_word = if direction < 0 {
                adjacent_source.words.len().checked_sub(1)
            } else {
                (!adjacent_source.words.is_empty()).then_some(0)
            }
            .ok_or("The adjacent page has no selectable text")?;
            if start {
                next_first_page = adjacent_page;
                next_first_source = adjacent_source;
                next_first_word = adjacent_word;
            } else {
                next_last_page = adjacent_page;
                next_last_source = adjacent_source;
                next_last_word = adjacent_word;
            }
        }

        if (next_first_page, next_first_word) > (next_last_page, next_last_word) {
            return Err("Choose a word inside the opposite boundary".into());
        }
        let first_endpoint = PdfSelectionEndpoint {
            page: next_first_page,
            document: next_first_source.clone(),
            word: next_first_word,
            bytes: next_first_source.words[next_first_word].bytes.clone(),
        };
        let last_endpoint = PdfSelectionEndpoint {
            page: next_last_page,
            document: next_last_source.clone(),
            word: next_last_word,
            bytes: next_last_source.words[next_last_word].bytes.clone(),
        };
        let mut result = self.selection_mark(&first_endpoint, &last_endpoint)?;
        result.color = saved.color;
        result.created_at = saved.created_at;
        result.style = saved.style;
        result.note = saved.note.clone();
        result.chapter_title = saved.chapter_title.clone();
        result.updated_at = saved.updated_at;
        Ok(result)
    }

    /// Move one edge of a saved PDF/DjVu highlight to a selected word.
    ///
    /// Saved annotations store text and geometry rather than word indexes, so
    /// resolve their old endpoints against the current text layer before
    /// rebuilding the range. This keeps the same source-backed geometry and
    /// cross-page validation used for new fixed-page selections.
    pub(crate) fn set_saved_mark_boundary(
        &self,
        saved: &PdfHighlight,
        word: &PdfSelection,
        start: bool,
    ) -> Result<PdfHighlight> {
        let (selected_first, selected_last) = word.endpoints();
        let (last_page, last_bounds, _) =
            saved.parts().last().ok_or("The selection is unavailable")?;

        let first_source = if saved.page == selected_first.page {
            selected_first.document.clone()
        } else {
            self.selection_document(saved.page)?
        };
        let first_word = endpoint(&first_source, &saved.bounds, false)
            .ok_or("The start of the saved selection no longer matches this text layer")?;

        let last_source = if last_page == selected_last.page {
            selected_last.document.clone()
        } else if last_page == saved.page {
            first_source.clone()
        } else {
            self.selection_document(last_page)?
        };
        let last_word = endpoint(&last_source, last_bounds, true)
            .ok_or("The end of the saved selection no longer matches this text layer")?;

        let (first, last) = if start {
            (
                (selected_first.page, selected_first.word),
                (last_page, last_word),
            )
        } else {
            (
                (saved.page, first_word),
                (selected_last.page, selected_last.word),
            )
        };
        if first > last {
            return Err("Choose a word inside the opposite boundary".into());
        }
        if (saved.page, first_word) == first && (last_page, last_word) == last {
            return Ok(saved.clone());
        }

        let first_endpoint = if first == (selected_first.page, selected_first.word) {
            selected_first.clone()
        } else {
            let bytes = first_source.words[first_word].bytes.clone();
            PdfSelectionEndpoint {
                page: saved.page,
                document: first_source,
                word: first_word,
                bytes,
            }
        };
        let last_endpoint = if last == (selected_last.page, selected_last.word) {
            selected_last.clone()
        } else {
            let bytes = last_source.words[last_word].bytes.clone();
            PdfSelectionEndpoint {
                page: last_page,
                document: last_source,
                word: last_word,
                bytes,
            }
        };
        let mut result = self.selection_mark(&first_endpoint, &last_endpoint)?;
        result.color = saved.color;
        result.created_at = saved.created_at;
        result.style = saved.style;
        result.note = saved.note.clone();
        result.chapter_title = saved.chapter_title.clone();
        result.updated_at = saved.updated_at;
        Ok(result)
    }

    pub(crate) fn extend_saved_mark(
        &self,
        saved: &PdfHighlight,
        word: &PdfSelection,
    ) -> Result<PdfHighlight> {
        let (selected_first, selected_last) = word.endpoints();
        let read = |page| -> Result<PdfPageText> {
            if page == selected_first.page {
                return Ok(selected_first.document.clone());
            }
            if page == selected_last.page {
                return Ok(selected_last.document.clone());
            }
            if self.view.force_ocr {
                return self
                    .cached_ocr_for(page, self.ocr_language.as_deref())
                    .ok_or_else(|| format!("Run OCR on page {} first", page + 1).into());
            }
            self.page_text(page)
        };
        let (last_page, last_bounds, _) =
            saved.parts().last().ok_or("The selection is unavailable")?;
        if saved
            .page
            .min(selected_first.page)
            .abs_diff(last_page.max(selected_last.page))
            >= PdfHighlight::MAX_PAGES
        {
            return Err("This range exceeds the saved highlight page limit".into());
        }
        let first_source = read(saved.page)?;
        let first_word = endpoint(&first_source, &saved.bounds, false)
            .ok_or("The start of the saved selection no longer matches this text layer")?;
        let last_source;
        let last_text = if last_page == saved.page {
            &first_source
        } else {
            last_source = read(last_page)?;
            &last_source
        };
        let last_word = endpoint(last_text, last_bounds, true)
            .ok_or("The end of the saved selection no longer matches this text layer")?;
        let first = (saved.page, first_word).min((selected_first.page, selected_first.word));
        let last = (last_page, last_word).max((selected_last.page, selected_last.word));
        if first == (saved.page, first_word) && last == (last_page, last_word) {
            return Ok(saved.clone());
        }
        let mut result = PdfHighlight {
            edited_text: None,
            updated_at: None,
            chapter_title: None,
            color: saved.color,
            created_at: saved.created_at,
            style: saved.style,
            page: first.0,
            bounds: Vec::new(),
            text: String::new(),
            note: saved.note.clone(),
            continuation: Vec::new(),
        };
        for page in first.0..=last.0 {
            let loaded;
            let source = if page == saved.page {
                &first_source
            } else if page == last_page {
                last_text
            } else if page == selected_first.page {
                &selected_first.document
            } else if page == selected_last.page {
                &selected_last.document
            } else {
                loaded = read(page)?;
                &loaded
            };
            if source.words.is_empty() {
                return Err(format!(
                    "Page {} has no selectable words. Run OCR on that page first",
                    page + 1
                )
                .into());
            }
            if source.truncated && page != last.0 {
                return Err("The text layer on an intervening page is incomplete".into());
            }
            let from = if page == first.0 { first.1 } else { 0 };
            let to = if page == last.0 {
                last.1
            } else {
                source.words.len() - 1
            };
            let quote = source
                .text
                .get(source.words[from].bytes.start..source.words[to].bytes.end)
                .ok_or("The word offsets are unavailable")?;
            let separator = usize::from(page != first.0);
            if result.text.len() + separator + quote.len() > MAX_HIGHLIGHT_TEXT_BYTES {
                return Err("This selection exceeds the saved highlight size limit".into());
            }
            let bounds = line_regions(source, from, to)?;
            if page == first.0 {
                result.bounds = bounds;
            } else {
                result.text.push('\n');
                result.continuation.push(HighlightPage {
                    page,
                    bounds,
                    text_offset: result.text.len(),
                });
            }
            result.text.push_str(quote);
        }
        if !result.is_valid() {
            return Err("The resulting highlight is unavailable".into());
        }
        Ok(result)
    }
}
