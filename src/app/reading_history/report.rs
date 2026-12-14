use super::*;
use crate::reading_controls::DurationFormat;
use crate::reading_stats::history::{ReflowChapter, report::Totals};

#[derive(Default)]
pub(super) struct ReportView {
    periods: Vec<(Date, Totals)>,
    books: Vec<(u64, Totals)>,
    chapters: Vec<(Option<ReflowChapter>, Totals)>,
    pub(super) period_list_page: usize,
    pub(super) book_list_page: usize,
}

pub(super) fn counts(totals: Totals, duration_format: DurationFormat) -> String {
    let screens = if totals.screens == 1 {
        "screen"
    } else {
        "screens"
    };
    format!(
        "{} · {} {screens}",
        short_time(duration_format, totals.seconds),
        totals.screens
    )
}

impl Reader {
    pub(super) fn show_history_page(&mut self, page: Page) {
        let previous = self.list_page;
        self.show(Screen::ReadingHistory(page));
        if page == Page::Progress {
            self.history_view.progress.summary_page = previous;
            self.refresh_reading_progress();
            return;
        }
        if let Page::Range(range) = page {
            self.prepare_range_report(range, previous);
            return;
        }
        let book = self.history_view.book;
        let view = &mut self.history_view.report;
        match page {
            Page::Periods(period) => {
                view.periods = self.reading_history.by_period(period, book, Zone::Local);
            }
            Page::PeriodBooks(period, start) => {
                view.period_list_page = previous;
                view.books = self
                    .reading_history
                    .books_in_period(period, start, book, Zone::Local);
            }
            Page::PeriodBook(period, start, id) => {
                view.book_list_page = previous;
                view.chapters =
                    self.reading_history
                        .chapters_in_period(period, start, id, Zone::Local);
            }
            _ => {}
        }
    }

    pub(super) fn refresh_period_report(&mut self, period: Period, start: Date) {
        let book = self.history_view.book;
        let view = &mut self.history_view.report;
        view.periods = self.reading_history.by_period(period, book, Zone::Local);
        view.books = self
            .reading_history
            .books_in_period(period, start, book, Zone::Local);
    }

    pub(in crate::app) fn history_report_window(
        &self,
        page: Page,
        first: usize,
        limit: usize,
    ) -> Option<(usize, Vec<Item>)> {
        let language = self.controls.interface_language;
        let duration_format = self.controls.duration_format;
        let show = |title, page| Item::new(title, Action::ReadingHistory(Command::Show(page)));
        let view = &self.history_view.report;
        let items = match page {
            Page::Range(page) => return Some(self.range_report_window(page, first, limit)),
            Page::TimeRange => {
                let mut items = Vec::new();
                if let Some(book) = self.history_view.book {
                    items.push(
                        Item::new(self.history_title(book), Action::Heading)
                            .detail(language.history_report_text("Book filter")),
                    );
                }
                items.extend([
                    show(
                        language.history_report_text("All books").into(),
                        Page::Range(ranges::Page::Books(ranges::BookGroup::All)),
                    ),
                    show(
                        language.history_report_text("Books by week").into(),
                        Page::Periods(Period::Week),
                    ),
                    show(
                        language.history_report_text("Books by month").into(),
                        Page::Periods(Period::Month),
                    ),
                ]);
                items.extend(
                    crate::reading_stats::history::report::Range::ALL.map(|range| {
                        show(
                            language.history_report_text(range.title()).into(),
                            Page::Range(ranges::Page::Periods(range)),
                        )
                    }),
                );
                items
            }
            Page::Periods(_) if view.periods.is_empty() => {
                vec![Item::new(
                    language.history_report_text("No dated reading sessions yet"),
                    Action::Heading,
                )]
            }
            Page::Periods(period) => {
                let rows = view
                    .periods
                    .iter()
                    .skip(first)
                    .take(limit)
                    .map(|&(start, totals)| {
                        let book = if totals.books == 1 { "book" } else { "books" };
                        show(period.label(start), Page::PeriodBooks(period, start)).detail(format!(
                            "{} · {} {book}",
                            counts(totals, duration_format),
                            totals.books
                        ))
                    });
                return Some((view.periods.len(), rows.collect()));
            }
            Page::PeriodBooks(period, start) => {
                let heading = Item::new(period.label(start), Action::Heading).detail(
                    language.history_report_text("Hold a book to reset its time in this period"),
                );
                let books = view.books.iter().map(|&(id, totals)| {
                    show(self.history_title(id), Page::PeriodBook(period, start, id))
                        .detail(counts(totals, duration_format))
                });
                let rows = std::iter::once(heading)
                    .chain(books)
                    .skip(first)
                    .take(limit);
                return Some((view.books.len() + 1, rows.collect()));
            }
            Page::PeriodBook(period, start, id) => {
                let totals = view
                    .books
                    .iter()
                    .find_map(|&(book, totals)| (book == id).then_some(totals))
                    .unwrap_or_default();
                let mut items = vec![
                    Item::new(self.history_title(id), Action::Heading).detail(period.label(start)),
                    Item::new(
                        language.history_report_text("Recorded reading time"),
                        Action::Heading,
                    )
                    .detail(short_time(duration_format, totals.seconds)),
                    Item::new(
                        language.history_report_text("Distinct reading screens"),
                        Action::Heading,
                    )
                    .detail(totals.screens.to_string()),
                ];
                let mut publications: Vec<_> = view
                    .chapters
                    .iter()
                    .filter_map(|(chapter, _)| chapter.map(|chapter| chapter.publication))
                    .collect();
                publications.sort_unstable();
                publications.dedup();
                if !view.chapters.is_empty() {
                    items.push(Item::new(
                        language.history_report_text("Chapter reading time"),
                        Action::Heading,
                    ));
                    items.extend(view.chapters.iter().map(|(chapter, chapter_totals)| {
                        let title = match chapter {
                            Some(chapter) => {
                                let chapter_number = chapter.chapter.saturating_add(1);
                                if publications.len() > 1 {
                                    let edition = publications
                                        .iter()
                                        .position(|&id| id == chapter.publication)
                                        .unwrap_or_default()
                                        + 1;
                                    format!(
                                        "{} {edition} · {} {chapter_number}",
                                        language.history_report_text("Edition"),
                                        language.history_report_text("Chapter")
                                    )
                                } else {
                                    format!(
                                        "{} {chapter_number}",
                                        language.history_report_text("Chapter")
                                    )
                                }
                            }
                            None => language
                                .history_report_text("Fixed pages or older sessions")
                                .to_owned(),
                        };
                        Item::new(title, Action::Heading)
                            .detail(counts(*chapter_totals, duration_format))
                    }));
                }
                if self.library.state(id).is_some() {
                    items.push(Item::new(
                        language.history_report_text("Continue reading"),
                        Action::OpenTracked(id),
                    ));
                }
                items
            }
            _ => return None,
        };
        Some((
            items.len(),
            items.into_iter().skip(first).take(limit).collect(),
        ))
    }
}
