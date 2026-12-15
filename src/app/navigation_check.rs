//! Slice (b) acceptance on real books: every contents entry and internal link
//! lands on its target, and Back returns to where the jump started.
//!
//! Used by `document_check` (`READER_VERIFY_NAVIGATION`); it drives the same
//! app paths a reader's tap uses (`follow_contents`, `follow`, Back).

use super::{Reader, position};
use crate::epub::{Book, Destination};
use primitive_app::Change;
use serde::Serialize;

/// Problems kept per kind in the report.
const EXAMPLES: usize = 5;

#[derive(Default, Serialize)]
pub(crate) struct NavigationReport {
    pub contents: usize,
    pub contents_ok: usize,
    /// Entries whose fragment is missing from the chapter; Reader opens the
    /// chapter start with a notice, as KOReader does.
    pub contents_fallback: usize,
    pub links: usize,
    pub links_ok: usize,
    /// Links to resources outside the reading order (images open a viewer).
    pub links_outside: usize,
    /// Note references whose hidden target opens as a footnote popup when tapped.
    pub links_note_popup: usize,
    pub failures: Vec<String>,
    pub failure_count: usize,
}

impl NavigationReport {
    fn fail(&mut self, problem: String) {
        self.failure_count += 1;
        if self.failures.len() < EXAMPLES * 4 {
            self.failures.push(problem);
        }
    }
}

impl Reader {
    /// Follow up to `limit` contents entries and `limit` internal links.
    pub(crate) fn verify_navigation(&mut self, limit: usize) -> crate::Result<NavigationReport> {
        let mut report = NavigationReport::default();
        let toc: Vec<_> = self
            .active
            .as_ref()
            .ok_or("No open book")?
            .reading
            .probe
            .toc
            .iter()
            .filter_map(|entry| Some((entry.label.clone(), entry.destination.clone()?)))
            .take(limit)
            .collect();
        for (label, target) in toc {
            report.contents += 1;
            let before = self.reading_position()?;
            self.notice = None;
            if let Err(error) = self.follow_contents(target.clone()) {
                report.fail(format!("contents {label:?}: {error}"));
                continue;
            }
            let fallback = self
                .notice
                .as_deref()
                .is_some_and(|notice| notice.starts_with("Contents location missing"));
            if fallback {
                report.contents_fallback += 1;
            }
            match self.landed_on(&target, !fallback) {
                Ok(()) => report.contents_ok += 1,
                Err(error) => report.fail(format!("contents {label:?}: {error}")),
            }
            self.check_back(&before, &format!("contents {label:?}"), &mut report);
        }

        let chapters = self.active.as_ref().ok_or("No open book")?.reading.probe.chapter_count();
        'chapters: for chapter in 0..chapters {
            self.active
                .as_mut()
                .ok_or("No open book")?
                .reading
                .jump(chapter, None)?;
            let (base, hrefs) = {
                let probe = &self.active.as_ref().ok_or("No open book")?.reading.probe;
                let hrefs: Vec<_> = probe
                    .source
                    .blocks
                    .iter()
                    .flat_map(|block| &block.links)
                    .map(|link| link.href.clone())
                    .filter(|href| !href.contains("://") && !href.starts_with("mailto:"))
                    .collect();
                (probe.chapter.clone(), hrefs)
            };
            for href in hrefs {
                if report.links >= limit {
                    break 'chapters;
                }
                report.links += 1;
                let Ok(target) = Book::resolve_link(&base, &href) else {
                    report.fail(format!("link {href:?} in {base}: unresolvable"));
                    continue;
                };
                let reading = &self.active.as_ref().ok_or("No open book")?.reading;
                if reading.probe.chapter_index(&target.path).is_none() {
                    report.links_outside += 1;
                    continue;
                }
                let before = self.reading_position()?;
                let jumped = self.follow(target.clone());
                let landed = jumped.as_ref().map_err(ToString::to_string).and_then(|()| self.landed_on(&target, true));
                if jumped.is_ok() {
                    self.check_back(&before, &format!("link {href:?} in {base}"), &mut report);
                }
                match landed {
                    Ok(()) => report.links_ok += 1,
                    // A note whose target is hidden from the page flow opens as a popup
                    // when the reader taps the reference.
                    Err(error) => match self.tap_note_reference(chapter, &href, &target) {
                        Ok(true) => report.links_note_popup += 1,
                        Ok(false) => report.fail(format!("link {href:?} in {base}: {error}")),
                        Err(popup) => report.fail(format!("link {href:?} in {base}: {error}; popup: {popup}")),
                    },
                }
            }
        }
        Ok(report)
    }

    /// Find the reference on its chapter's pages and tap it through the popup path.
    fn tap_note_reference(
        &mut self,
        chapter: usize,
        href: &str,
        target: &Destination,
    ) -> Result<bool, String> {
        let pages = {
            let reading = &self.active.as_ref().ok_or("No open book")?.reading;
            reading.config.chapter(chapter).map_err(|e| e.to_string())?.page_count()
        };
        for page in 0..pages {
            self.follow_reflow_page(chapter, page).map_err(|e| e.to_string())?;
            let point = {
                let reading = &self.active.as_ref().ok_or("No open book")?.reading;
                reading.page_link_selections().into_iter().find_map(|selection| {
                    (reading.link_href_in_selection(&selection).as_deref() == Some(href))
                        .then(|| reading.highlight_rects(&selection).into_iter().next())
                        .flatten()
                })
            };
            let Some(rect) = point else {
                continue;
            };
            let (x, y) = (
                (rect.x + rect.width / 2) as f32,
                (rect.y + rect.height / 2) as f32,
            );
            let opened = self.open_note_at(target.clone(), x, y);
            let shown = self.footnote.take().is_some();
            self.detached_note = None;
            return if opened && shown {
                Ok(true)
            } else {
                Err(format!("tapping the reference on page {page} opened no popup"))
            };
        }
        Err("the reference is not on any page of its chapter".into())
    }

    fn reading_position(&self) -> crate::Result<crate::library::ReadingPosition> {
        Ok(position(&self.active.as_ref().ok_or("No open book")?.reading))
    }

    /// The target chapter is shown, and the target fragment is on screen.
    fn landed_on(&self, target: &Destination, with_fragment: bool) -> Result<(), String> {
        let reading = &self.active.as_ref().ok_or("No open book")?.reading;
        let chapter = reading
            .probe
            .chapter_index(&target.path)
            .ok_or("the target chapter is not in the reading order")?;
        if reading.chapter != chapter {
            return Err(format!("landed in chapter {} not {chapter}", reading.chapter));
        }
        let Some(fragment) = target.fragment.as_deref().filter(|_| with_fragment) else {
            return Ok(());
        };
        let Some(anchor) = reading.probe.fragment(fragment) else {
            // A damaged chapter shows its recovery page; there is no fragment to find.
            if reading.recovered_placeholder(chapter) {
                return Ok(());
            }
            return Err(format!("fragment #{fragment} is not in the laid-out chapter"));
        };
        // `page_displays_anchor` covers pages whose in-page note bands show the target.
        if reading.probe.page_for(&anchor) != Some(reading.page)
            && !reading.probe.page_displays_anchor(reading.page, &anchor)
        {
            return Err(format!(
                "fragment #{fragment} is not on the shown page {} (it is on {:?})",
                reading.page,
                reading.probe.page_for(&anchor)
            ));
        }
        Ok(())
    }

    fn check_back(
        &mut self,
        before: &crate::library::ReadingPosition,
        what: &str,
        report: &mut NavigationReport,
    ) {
        if self.navigation_back() == Change::None {
            report.fail(format!("{what}: Back did nothing"));
        }
        match self.reading_position() {
            Ok(now) if now.chapter == before.chapter && now.page == before.page => {}
            Ok(now) => report.fail(format!(
                "{what}: Back returned to {}:{} not {}:{}",
                now.chapter, now.page, before.chapter, before.page
            )),
            Err(error) => report.fail(format!("{what}: {error}")),
        }
        self.notice = None;
    }
}

#[cfg(test)]
mod tests {
    use crate::app::Reader;
    use crate::app::tests::Fixture;

    #[test]
    fn fixture_contents_and_links_land_on_their_targets_and_back_returns() {
        let fixture = Fixture::new();
        let mut app = Reader::open(
            &fixture.root,
            &fixture.state,
            vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")],
        )
        .unwrap();
        app.open_path(&fixture.book).unwrap();
        let report = app.verify_navigation(200).unwrap();
        assert!(report.contents > 0, "the fixture has contents entries");
        assert!(report.links > 0, "the fixture has internal links");
        assert_eq!(report.failures, Vec::<String>::new());
    }
}
