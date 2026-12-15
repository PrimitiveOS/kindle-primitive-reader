//! Slice (c) acceptance on real books: highlights stay on their text across
//! font-size and margin changes and a reopen.
//!
//! Used by `document_check` (`READER_VERIFY_HIGHLIGHTS`); it saves highlights
//! and relayouts through the same app paths a reader uses.

use super::{Action, Reader};
use crate::selection::TextSelection;

/// Chapters that receive a single-chapter highlight.
const CHAPTER_SAMPLES: usize = 5;

/// The typography a reader changes between checks.
#[derive(Clone, Copy, Debug)]
pub(crate) enum LayoutChange {
    LargerFont,
    WiderMargins,
    Original,
}

impl Reader {
    /// Save highlights in up to five chapters across the book and one that
    /// crosses a chapter boundary. Returns them in saved order.
    pub(crate) fn create_check_highlights(&mut self) -> crate::Result<Vec<TextSelection>> {
        let chapters = self.active.as_ref().ok_or("No open book")?.reading.probe.chapter_count();
        let mut picks: Vec<usize> = (0..CHAPTER_SAMPLES)
            .map(|index| index * chapters / CHAPTER_SAMPLES)
            .collect();
        picks.dedup();
        let mut saved = Vec::new();
        for chapter in picks {
            if let Some(selection) = self.passage_in(chapter)? {
                self.selection = Some(selection.clone());
                self.save_highlight(None)?;
                saved.push(selection);
            }
        }
        if let Some(selection) = self.passage_across(chapters)? {
            self.selection = Some(selection.clone());
            self.save_highlight(Some("Crosses a chapter".into()))?;
            saved.push(selection);
        }
        Ok(saved)
    }

    /// A short passage from the start of the middle page of a chapter.
    pub(super) fn passage_in(&mut self, chapter: usize) -> crate::Result<Option<TextSelection>> {
        let reading = &mut self.active.as_mut().ok_or("No open book")?.reading;
        if reading.jump(chapter, None).is_err() {
            return Ok(None);
        }
        let probe = &reading.probe;
        let page = probe.page_count() / 2;
        let Some(start) = probe.anchor_in(probe.page_range(page)) else {
            return Ok(None);
        };
        for length in [40, 16, 4] {
            let mut end = start.clone();
            end.offset += length;
            if let Ok(selection) = reading.anchored_quote(&start, &end)
                && !selection.text.trim().is_empty()
            {
                return Ok(Some(selection));
            }
        }
        Ok(None)
    }

    /// From the last page of a middle chapter into the start of the next one.
    fn passage_across(&mut self, chapters: usize) -> crate::Result<Option<TextSelection>> {
        let reading = &self.active.as_ref().ok_or("No open book")?.reading;
        let middle = (chapters / 2).min(chapters.saturating_sub(2));
        for chapter in middle..chapters.saturating_sub(1) {
            let (Ok(first), Ok(next)) =
                (reading.config.chapter(chapter), reading.config.chapter(chapter + 1))
            else {
                continue;
            };
            let last = first.page_count().saturating_sub(1);
            let (Some(start), Some(next_start)) = (
                first.anchor_in(first.page_range(last)),
                next.anchor_in(next.page_range(0)),
            ) else {
                continue;
            };
            let mut end = next_start.clone();
            end.offset += 12;
            if let Ok(selection) = reading.anchored_quote(&start, &end)
                && selection.start.chapter != selection.end.chapter
            {
                return Ok(Some(selection));
            }
        }
        Ok(None)
    }

    /// Change typography through the reader's own settings action.
    pub(crate) fn relayout_for_check(
        &mut self,
        change: LayoutChange,
        original: crate::Settings,
    ) -> crate::Result<()> {
        let settings = match change {
            LayoutChange::LargerFont => crate::Settings {
                logical_font_size: None,
                font_size: (original.font_size * 1.4).round(),
                ..original
            },
            LayoutChange::WiderMargins => crate::Settings {
                margin: original.margin + 40,
                margin_left: None,
                margin_right: None,
                ..original
            },
            LayoutChange::Original => original,
        };
        self.activate(Action::Text(settings))
    }

    pub(crate) fn reading_settings(&self) -> Option<crate::Settings> {
        Some(self.active.as_ref()?.reading.config.settings)
    }

    /// Every saved highlight still covers its text and is drawn on its page.
    pub(crate) fn check_saved_highlights(
        &mut self,
        expected: &[TextSelection],
        when: &str,
        failures: &mut Vec<String>,
    ) {
        let Some(id) = self.open_book_id() else {
            failures.push(format!("{when}: no open book"));
            return;
        };
        let saved: Vec<_> = self
            .library
            .state(id)
            .map(|state| state.highlights.iter().map(|h| h.selection.clone()).collect())
            .unwrap_or_default();
        if saved.len() != expected.len() {
            failures.push(format!("{when}: {} highlights saved, expected {}", saved.len(), expected.len()));
            return;
        }
        for (selection, wanted) in saved.iter().zip(expected) {
            let label: String = wanted.text.chars().take(24).collect();
            if selection.start != wanted.start || selection.end != wanted.end {
                failures.push(format!("{when}: {label:?} moved"));
                continue;
            }
            let Some(active) = self.active.as_mut() else {
                return;
            };
            let reading = &mut active.reading;
            match reading.anchored_quote(&selection.start, &selection.end) {
                Ok(quote) if quote.text == wanted.text => {}
                Ok(quote) => {
                    let found: String = quote.text.chars().take(24).collect();
                    failures.push(format!("{when}: {label:?} now covers {found:?}"));
                    continue;
                }
                Err(error) => {
                    failures.push(format!("{when}: {label:?} does not resolve: {error}"));
                    continue;
                }
            }
            let Some(chapter) = reading.probe.chapter_index(&selection.start.chapter) else {
                failures.push(format!("{when}: {label:?} chapter is missing"));
                continue;
            };
            if let Err(error) = reading.jump_to_anchor(chapter, &selection.start) {
                failures.push(format!("{when}: {label:?} cannot be shown: {error}"));
                continue;
            }
            if reading.highlight_rects(selection).is_empty() {
                failures.push(format!("{when}: {label:?} draws nothing on its page"));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::LayoutChange;
    use crate::app::Reader;
    use primitive_app::App;
    use crate::app::tests::Fixture;

    #[test]
    fn fixture_highlights_keep_their_text_across_typography_and_reopening() {
        let fixture = Fixture::new();
        let fonts = vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")];
        let mut app = Reader::open(&fixture.root, &fixture.state, fonts.clone()).unwrap();
        app.open_path(&fixture.book).unwrap();
        let original = app.reading_settings().unwrap();
        let saved = app.create_check_highlights().unwrap();
        assert!(saved.len() >= 2);
        assert!(saved.iter().any(|s| s.start.chapter != s.end.chapter));
        let mut failures = Vec::new();
        app.check_saved_highlights(&saved, "after saving", &mut failures);
        for change in [LayoutChange::LargerFont, LayoutChange::WiderMargins, LayoutChange::Original] {
            app.relayout_for_check(change, original).unwrap();
            app.check_saved_highlights(&saved, &format!("{change:?}"), &mut failures);
        }
        app.save().unwrap();
        drop(app);
        let mut reopened = Reader::open(&fixture.root, &fixture.state, fonts).unwrap();
        reopened.open_path(&fixture.book).unwrap();
        reopened.check_saved_highlights(&saved, "after reopening", &mut failures);
        assert_eq!(failures, Vec::<String>::new());
    }
}
