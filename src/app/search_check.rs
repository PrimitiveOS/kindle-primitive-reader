//! Slice (d) acceptance on real books: book search finds a word where it is
//! printed, and opening the result shows that word selected on screen.
//!
//! Used by `document_check` (`READER_VERIFY_SEARCH`); it drives the app's own
//! whole-book search and result action.

use super::{Action, Reader};
use primitive_app::App;
use serde::Serialize;
use std::time::{Duration, Instant};

const CHAPTER_SAMPLES: usize = 5;
const SEARCH_TIMEOUT: Duration = Duration::from_secs(120);

#[derive(Default, Serialize)]
pub(crate) struct SearchReport {
    pub queries: usize,
    pub found: usize,
    pub opened: usize,
    pub failures: Vec<String>,
}

impl Reader {
    pub(crate) fn verify_search(&mut self) -> crate::Result<SearchReport> {
        let mut report = SearchReport::default();
        let chapters = self.active.as_ref().ok_or("No open book")?.reading.probe.chapter_count();
        let mut picks: Vec<usize> = (0..CHAPTER_SAMPLES)
            .map(|index| index * chapters / CHAPTER_SAMPLES)
            .collect();
        picks.dedup();
        for chapter in picks {
            let Some(passage) = self.passage_in(chapter)? else {
                continue;
            };
            // The longest plain word in the passage is the least likely to hit the result cap.
            let Some(word) = passage
                .text
                .split(|c: char| !c.is_alphanumeric())
                .filter(|word| word.chars().count() >= 4)
                .max_by_key(|word| word.chars().count())
                .map(str::to_owned)
            else {
                continue;
            };
            report.queries += 1;
            match self.search_and_open(&word, chapter, passage.start.block) {
                Ok(opened) => {
                    report.found += 1;
                    if opened {
                        report.opened += 1;
                    }
                }
                Err(error) => report.failures.push(format!("{word:?} in chapter {chapter}: {error}")),
            }
            self.nearby.clear();
            self.hits.clear();
            self.search_result = None;
            self.result_selection = None;
            self.notice = None;
        }
        Ok(report)
    }

    /// Search the whole book; the passage's block must be among the hits, and
    /// opening that hit must show the word selected on the current page.
    fn search_and_open(&mut self, word: &str, chapter: usize, block: usize) -> Result<bool, String> {
        self.hits.clear();
        self.start_all_reflow(word).map_err(|e| e.to_string())?;
        let deadline = Instant::now() + SEARCH_TIMEOUT;
        while self.nearby.all_running() {
            if Instant::now() > deadline {
                return Err("the search did not finish".into());
            }
            self.tick(Instant::now() + Duration::from_secs(1));
            std::thread::sleep(Duration::from_millis(5));
        }
        let Some(index) = self
            .hits
            .iter()
            .position(|hit| hit.chapter == chapter && hit.anchor.block == block)
        else {
            return Err(format!("not among the {} hits", self.hits.len()));
        };
        self.activate(Action::SearchHit(index)).map_err(|e| e.to_string())?;
        let reading = &self.active.as_ref().ok_or("No open book")?.reading;
        if reading.chapter != chapter {
            return Err(format!("the result opened chapter {}", reading.chapter));
        }
        let selected = self.result_selection.as_ref().ok_or("the result is not selected")?;
        if !selected.text.to_lowercase().contains(&word.to_lowercase()) {
            return Err(format!("the result selects {:?}", selected.text));
        }
        if reading.highlight_rects(selected).is_empty() {
            return Err("the selected result is not on the shown page".into());
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use crate::app::Reader;
    use crate::app::tests::Fixture;

    #[test]
    fn fixture_search_finds_and_opens_words_from_every_sampled_chapter() {
        let fixture = Fixture::new();
        let mut app = Reader::open(
            &fixture.root,
            &fixture.state,
            vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")],
        )
        .unwrap();
        app.open_path(&fixture.book).unwrap();
        let report = app.verify_search().unwrap();
        assert!(report.queries > 0);
        assert_eq!(report.failures, Vec::<String>::new());
        assert_eq!(report.opened, report.queries);
    }
}
