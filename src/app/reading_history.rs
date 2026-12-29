//! Reading statistics, reports, a month calendar and clipped day timelines.
mod calendar;
mod calendar_options;
mod duration_options;
mod month_navigation;
mod period_reset;
mod progress;
mod ranges;
mod report;
mod reset;
pub(in crate::app) mod sqlite_import;
use super::{Action, Canvas, Change, HEIGHT, Input, Item, Reader, Rect, Result, Screen, WIDTH};
use crate::reading_controls::DurationFormat;
use crate::reading_stats::history::{
    History, Options,
    date::{Date, Zone},
    report::Period,
    reset::Scope,
};
use primitive_ui::{BLACK, BODY, CAPTION, HAIRLINE, TextStyle, back_button, header};
use std::time::Instant;

const PREVIOUS: Rect = Rect::new(40, 146, 156, 76);
const NEXT: Rect = Rect::new(WIDTH as i32 - 196, 146, 156, 76);
const SUMMARY: Rect = Rect::new(40, 238, 376, 76);
const DAILY: Rect = Rect::new(444, 238, 376, 76);
const TODAY: Rect = Rect::new(848, 238, 376, 76);
const OPTIONS: Rect = Rect::new(40, HEIGHT as i32 - 120, 376, 80);
const FILTER: Rect = Rect::new(444, HEIGHT as i32 - 120, 780, 80);
const RUN_Y: i32 = 620;
const RUN_ROWS: usize = 8;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Page {
    Summary,
    CurrentStatistics,
    Progress,
    Daily,
    TimeRange,
    Range(ranges::Page),
    Periods(Period),
    PeriodBooks(Period, Date),
    PeriodBook(Period, Date, u64),
    Calendar,
    Day(Date),
    Books,
    BookDay(Date, u64),
    Options,
    CalendarChoice(calendar_options::Choice),
    Resets,
    ResetBooks,
    ConfirmReset(Scope),
    ConfirmPeriodReset,
    ImportKoReader,
    ChooseKoReaderDatabase,
}
impl Page {
    pub(super) fn title(self) -> &'static str {
        match self {
            Self::Summary => "Reading statistics",
            Self::CurrentStatistics => "Current statistics",
            Self::Progress => "Reading progress",
            Self::Daily => "Daily reading history",
            Self::TimeRange => "Time range",
            Self::Range(page) => page.title(),
            Self::Periods(Period::Day) => "Books by day",
            Self::Periods(Period::Week) => "Books by week",
            Self::Periods(Period::Month) => "Books by month",
            Self::PeriodBooks(_, _) => "Books read",
            Self::PeriodBook(_, _, _) => "Book statistics",
            Self::Calendar => "Reading calendar",
            Self::Day(_) => "Reading timeline",
            Self::Books => "Statistics by book",
            Self::BookDay(_, _) => "Book reading sessions",
            Self::Options => "Statistics settings",
            Self::CalendarChoice(choice) => choice.title(),
            Self::Resets => "Reset reading statistics",
            Self::ResetBooks => "Choose a book",
            Self::ConfirmReset(_) | Self::ConfirmPeriodReset => "Confirm statistics reset",
            Self::ImportKoReader => "Import KOReader statistics",
            Self::ChooseKoReaderDatabase => "Choose a statistics database",
        }
    }
}
#[derive(Clone, Copy)]
pub(super) enum Command {
    Open(Option<u64>),
    Show(Page),
    Filter(Option<u64>),
    Month(i32),
    Day(i32),
    Today,
    RunPage(i32),
    Configure(Options),
    EditTimelineStart,
    EditDurationLimits,
    ConfirmReset,
    ConfirmPeriodReset,
    CancelReset,
    BeginKoReaderImport,
    PreviewKoReaderImport,
    BrowseKoReaderDatabases,
    PickKoReaderEntry(usize),
    ApplyKoReaderImport,
}
pub(super) struct View {
    back: Screen,
    pub month: Date,
    month_entry: Option<month_navigation::Entry>,
    pub book: Option<u64>,
    day_back: Page,
    run_page: usize,
    report: report::ReportView,
    progress: progress::View,
    ranges: ranges::View,
    calendar_settings_page: usize,
    timeline_start_draft: Option<u16>,
    duration_limits_draft: Option<duration_options::Draft>,
    reset_list_page: usize,
    period_reset: Option<period_reset::Pending>,
    koreader_import: Option<sqlite_import::Pending>,
    koreader_databases: Option<sqlite_import::Picker>,
    import_summary_page: usize,
}
impl Default for View {
    fn default() -> Self {
        Self {
            back: Screen::Library,
            month: Date::today().first(),
            month_entry: None,
            book: None,
            day_back: Page::Calendar,
            run_page: 0,
            report: Default::default(),
            progress: Default::default(),
            ranges: Default::default(),
            calendar_settings_page: 0,
            timeline_start_draft: None,
            duration_limits_draft: None,
            reset_list_page: 0,
            period_reset: None,
            koreader_import: None,
            koreader_databases: None,
            import_summary_page: 0,
        }
    }
}

impl View {
    pub(super) fn month_keyboard_active(&self) -> bool {
        self.month_entry.is_some()
    }
}

#[derive(Clone)]
struct Run {
    book: u64,
    start: i64,
    end: i64,
    seconds: u64,
}
fn runs(history: &History, date: Date, book: Option<u64>) -> Vec<Run> {
    let Some((start, end)) = Zone::Local.range(date, history.options().day_start) else {
        return Vec::new();
    };
    let mut visits = history.timeline(date, book, Zone::Local);
    visits.sort_by_key(|v| v.start);
    let mut result: Vec<Run> = Vec::new();
    for visit in visits {
        let a = visit.start.unwrap().max(start);
        let b = (visit.start.unwrap() + visit.duration_millis().div_ceil(1000) as i64).min(end);
        let seconds = (b - a) as u64;
        if let Some(last) = result.last_mut()
            && last.book == visit.book
            && a >= last.start
            && a <= last.end + i64::from(history.options().min_duration_seconds_ceil().max(30))
        {
            last.end = last.end.max(b);
            last.seconds = last.seconds.saturating_add(seconds);
        } else {
            result.push(Run {
                book: visit.book,
                start: a,
                end: b,
                seconds,
            });
        }
    }
    result
}
fn short_time(format: DurationFormat, seconds: u64) -> String {
    format.format(seconds, false)
}

fn format_duration_setting(millis: u32) -> String {
    let whole = millis / 1000;
    let fraction = millis % 1000;
    if fraction == 0 {
        return whole.to_string();
    }
    format!("{whole}.{fraction:03}")
        .trim_end_matches('0')
        .to_owned()
}
fn clock(at: i64) -> String {
    Zone::Local.clock(at).map_or_else(
        || "Unknown time".into(),
        |(h, m, s)| format!("{h:02}:{m:02}:{s:02}"),
    )
}
fn cell(index: usize) -> Rect {
    Rect::new(
        40 + index as i32 % 7 * 169,
        376 + index as i32 / 7 * 166,
        164,
        158,
    )
}
impl Reader {
    fn current_statistics_page_progress(&self, id: u64) -> Option<(usize, usize)> {
        if let Some(fixed) = self.fixed.as_ref().filter(|fixed| fixed.id == id) {
            let total = fixed.reading.count().max(1);
            return Some(((fixed.reading.page() + 1).min(total), total));
        }
        self.active
            .as_ref()
            .filter(|active| active.id == id)
            .and_then(|active| active.reading.whole_book_screen_pages())
            .map(|(current, total)| (current.max(1), total.max(1)))
    }

    fn history_title(&self, id: u64) -> String {
        self.reading_history
            .title(id)
            .map(str::to_owned)
            .or_else(|| self.library.state(id).map(|b| b.title.clone()))
            .unwrap_or_else(|| format!("Unknown book {id:016x}"))
    }
    pub(super) fn activate_reading_history(&mut self, command: Command) -> Result<()> {
        use Command::*;
        match command {
            Open(book) => {
                if !matches!(self.screen, Screen::ReadingHistory(_)) {
                    self.history_view.back = self.screen;
                }
                self.history_view.book = book;
                self.history_view.month = Date::today().first();
                self.history_view.month_entry = None;
                self.history_view.report = Default::default();
                self.show(Screen::ReadingHistory(Page::Summary));
            }
            Show(page) => {
                if matches!(page, Page::Day(_)) {
                    self.history_view.day_back = if let Screen::ReadingHistory(old) = self.screen {
                        if matches!(old, Page::Day(_)) {
                            self.history_view.day_back
                        } else {
                            old
                        }
                    } else {
                        Page::Calendar
                    };
                    self.history_view.run_page = 0;
                }
                if matches!(page, Page::ConfirmReset(_)) {
                    self.history_view.reset_list_page = self.list_page;
                }
                if matches!(page, Page::CalendarChoice(_)) {
                    self.history_view.calendar_settings_page = self.list_page;
                }
                self.show_history_page(page);
            }
            Filter(book) => {
                self.history_view.book = book;
                self.history_view.month = Date::today().first();
                self.history_view.month_entry = None;
                self.history_view.report = Default::default();
                self.show(Screen::ReadingHistory(Page::Summary));
            }
            Month(delta) => {
                if let Some(month) = self.history_month_step(delta) {
                    self.history_view.month = month;
                }
            }
            Today => {
                let day = self.history_timeline_today();
                self.history_view.month = day.first();
                self.activate_reading_history(Show(Page::Day(day)))?;
            }
            Day(delta) => {
                if let Screen::ReadingHistory(Page::Day(day)) = self.screen
                    && let Some(day) = day.add_days(delta)
                    && day <= self.history_timeline_today()
                {
                    self.history_view.run_page = 0;
                    self.show(Screen::ReadingHistory(Page::Day(day)));
                }
            }
            RunPage(delta) => {
                self.history_view.run_page = self
                    .history_view
                    .run_page
                    .saturating_add_signed(delta as isize);
            }
            Configure(options) => {
                let was_enabled = self.reading_history.options().enabled;
                self.reading_history
                    .configure(options, Instant::now(), crate::mark_time::now())?;
                self.pace.set_duration_limits(
                    options.min_duration_seconds_ceil(),
                    options.max_duration_seconds_floor(),
                );
                if !options.future_months {
                    self.history_view.month = self.history_view.month.min(Date::today().first());
                }
                // A gesture from the page stays there, as KOReader's toggle does.
                if !matches!(self.screen, Screen::ReadingHistory(_)) {
                    if options.enabled != was_enabled {
                        self.notice = Some(
                            if options.enabled {
                                "Statistics enabled"
                            } else {
                                "Statistics disabled"
                            }
                            .into(),
                        );
                    }
                    return Ok(());
                }
                let return_page = match self.screen {
                    Screen::ReadingHistory(Page::CalendarChoice(_)) => {
                        self.history_view.calendar_settings_page
                    }
                    Screen::ReadingHistory(Page::Options) => self.list_page,
                    _ => 0,
                };
                self.show(Screen::ReadingHistory(Page::Options));
                self.list_page = return_page;
            }
            EditTimelineStart => {
                self.notice = None;
                self.history_view.timeline_start_draft =
                    Some(self.reading_history.options().day_start);
            }
            EditDurationLimits => self.open_duration_limits(),
            ConfirmReset => self.confirm_history_reset()?,
            ConfirmPeriodReset => self.confirm_period_reset()?,
            CancelReset => self.history_back(),
            BeginKoReaderImport => self.begin_koreader_statistics_import()?,
            PreviewKoReaderImport => self.preview_koreader_statistics_import()?,
            BrowseKoReaderDatabases => self.browse_koreader_databases()?,
            PickKoReaderEntry(index) => self.pick_koreader_entry(index)?,
            ApplyKoReaderImport => self.apply_koreader_statistics_import()?,
        }
        Ok(())
    }
    fn history_first_month(&self) -> Date {
        self.reading_history
            .first_calendar_day(self.history_view.book, Zone::Local)
            .unwrap_or_else(Date::today)
            .first()
            .min(Date::today().first())
    }
    fn history_month_step(&self, delta: i32) -> Option<Date> {
        let month = self.history_view.month.add_months(delta)?;
        let allowed = match delta.cmp(&0) {
            std::cmp::Ordering::Less => month >= self.history_first_month(),
            std::cmp::Ordering::Greater => {
                self.reading_history.options().future_months || month <= Date::today().first()
            }
            std::cmp::Ordering::Equal => false,
        };
        allowed.then_some(month)
    }
    fn history_timeline_today(&self) -> Date {
        crate::mark_time::now()
            .and_then(|time| {
                Zone::Local.date_with_origin(time, self.reading_history.options().day_start)
            })
            .unwrap_or_else(Date::today)
    }
    pub(super) fn history_back(&mut self) {
        let Screen::ReadingHistory(page) = self.screen else {
            return;
        };
        if page == Page::ConfirmPeriodReset {
            self.close_period_reset();
            return;
        }
        if page == Page::ChooseKoReaderDatabase {
            self.back_from_koreader_databases();
            return;
        }
        let (back, list_page) = match page {
            Page::Summary => (self.history_view.back, None),
            Page::CurrentStatistics => (Screen::ReadingHistory(Page::Summary), None),
            Page::Progress => (
                Screen::ReadingHistory(Page::Summary),
                Some(self.history_view.progress.summary_page),
            ),
            Page::ImportKoReader => {
                self.history_view.koreader_import = None;
                self.history_view.koreader_databases = None;
                (
                    Screen::ReadingHistory(Page::Summary),
                    Some(self.history_view.import_summary_page),
                )
            }
            Page::Day(day) => {
                if self.history_view.day_back == Page::Calendar {
                    self.history_view.month = day.first();
                }
                (Screen::ReadingHistory(self.history_view.day_back), None)
            }
            Page::BookDay(day, _) => (Screen::ReadingHistory(Page::Day(day)), None),
            Page::Range(page) => self.history_view.ranges.back(page),
            Page::Periods(_) => (Screen::ReadingHistory(Page::TimeRange), None),
            Page::Resets => (Screen::ReadingHistory(Page::Options), None),
            Page::CalendarChoice(_) => (
                Screen::ReadingHistory(Page::Options),
                Some(self.history_view.calendar_settings_page),
            ),
            Page::ResetBooks => (Screen::ReadingHistory(Page::Resets), None),
            Page::ConfirmReset(scope) => (
                Screen::ReadingHistory(self.history_reset_return(scope)),
                Some(self.history_view.reset_list_page),
            ),
            Page::PeriodBooks(period, _) => (
                Screen::ReadingHistory(Page::Periods(period)),
                Some(self.history_view.report.period_list_page),
            ),
            Page::PeriodBook(period, start, _) => (
                Screen::ReadingHistory(Page::PeriodBooks(period, start)),
                Some(self.history_view.report.book_list_page),
            ),
            _ => (Screen::ReadingHistory(Page::Summary), None),
        };
        if !self.return_to_reading_menu() {
            self.show(back);
        }
        if let Some(page) = list_page {
            self.list_page = page;
        }
    }
    pub(super) fn reading_history_items(&self, page: Page) -> Vec<Item> {
        let history = &self.reading_history;
        let book = self.history_view.book;
        let options = history.options();
        let show =
            |title: &str, page| Item::new(title, Action::ReadingHistory(Command::Show(page)));
        let mut rows = Vec::new();
        match page {
            Page::Summary => {
                let language = self.controls.interface_language;
                let summary = history.summary(book, None);
                rows.push(
                    Item::new(
                        book.map_or_else(
                            || language.history_summary_text("All books").into(),
                            |id| self.history_title(id),
                        ),
                        Action::ReadingHistory(Command::Show(Page::Books)),
                    )
                    .detail(language.history_summary_text("Choose books")),
                );
                rows.push(
                    Item::new(
                        language.history_summary_text("Recorded reading time"),
                        Action::Heading,
                    )
                    .detail(short_time(self.controls.duration_format, summary.seconds)),
                );
                rows.push(
                    Item::new(
                        language.history_summary_text("Distinct reading screens"),
                        Action::Heading,
                    )
                    .detail(format!(
                        "{} · {} {}",
                        summary.screens,
                        summary.books,
                        if summary.books == 1 { "book" } else { "books" }
                    )),
                );
                rows.push(
                    Item::new(
                        language.history_summary_text("Page time, capped per screen"),
                        Action::Heading,
                    )
                    .detail(short_time(
                        self.controls.duration_format,
                        summary.capped_seconds,
                    )),
                );
                let undated = history
                    .visits()
                    .iter()
                    .filter(|v| book.is_none_or(|b| v.book == b) && v.start.is_none())
                    .map(crate::reading_stats::history::Visit::duration_millis)
                    .sum::<u64>()
                    / 1000;
                rows.push(
                    Item::new(
                        language.history_summary_text("Earlier screen time · undated"),
                        Action::Heading,
                    )
                    .detail(short_time(
                        self.controls.duration_format,
                        history.prior(book),
                    )),
                );
                if undated > 0 {
                    rows.push(
                        Item::new(
                            language.history_summary_text("Uncertain clock · undated"),
                            Action::Heading,
                        )
                        .detail(short_time(self.controls.duration_format, undated)),
                    );
                }
                rows.extend([
                    show(language.history_summary_text("Daily history"), Page::Daily),
                    show(language.history_summary_text("Time range"), Page::TimeRange),
                    show(
                        language.history_summary_text("Reading progress"),
                        Page::Progress,
                    ),
                    show(language.history_summary_text("Calendar"), Page::Calendar),
                    Item::new(
                        language.history_summary_text("Today's timeline"),
                        Action::ReadingHistory(Command::Today),
                    ),
                    show(
                        language.history_summary_text("Statistics settings"),
                        Page::Options,
                    ),
                ]);
                if book.is_some() {
                    rows.push(show("Current statistics", Page::CurrentStatistics));
                }
                if self.koreader_statistics_book().is_some() {
                    rows.push(Item::new(
                        language.history_summary_text("Import KOReader statistics"),
                        Action::ReadingHistory(Command::BeginKoReaderImport),
                    ));
                }
                if let Some(warning) = history.warning() {
                    rows.push(Item::new(warning, Action::Heading));
                }
            }
            Page::Daily => {
                rows.extend(
                    history
                        .days(book, Zone::Local)
                        .into_iter()
                        .rev()
                        .map(|(day, s)| {
                            show(&day.label(), Page::Day(day)).detail(format!(
                                "{} · {} {} · {} {}",
                                short_time(self.controls.duration_format, s.seconds),
                                s.screens,
                                if s.screens == 1 { "screen" } else { "screens" },
                                s.books,
                                if s.books == 1 { "book" } else { "books" }
                            ))
                        }),
                );
                if rows.is_empty() {
                    rows.push(
                        Item::new("No dated reading sessions yet", Action::Heading)
                            .detail("Earlier aggregate time has no recorded dates."),
                    );
                }
            }
            Page::Books => {
                rows.push(Item::new(
                    self.controls
                        .interface_language
                        .history_summary_text("All books"),
                    Action::ReadingHistory(Command::Filter(None)),
                ));
                let mut books: Vec<_> = history
                    .books()
                    .into_iter()
                    .map(|id| (self.history_title(id), id))
                    .collect();
                books.sort();
                rows.extend(books.into_iter().map(|(title, id)| {
                    Item::new(title, Action::ReadingHistory(Command::Filter(Some(id)))).detail(
                        format!(
                            "{} recorded · {} earlier undated",
                            short_time(
                                self.controls.duration_format,
                                history.summary(Some(id), None).seconds
                            ),
                            short_time(self.controls.duration_format, history.prior(Some(id)))
                        ),
                    )
                }));
            }
            Page::BookDay(day, id) => {
                rows.push(Item::new(self.history_title(id), Action::Heading).detail(day.label()));
                rows.extend(runs(history, day, Some(id)).into_iter().map(|r| {
                    Item::new(
                        format!("{}–{}", clock(r.start), clock(r.end)),
                        Action::Heading,
                    )
                    .detail(short_time(self.controls.duration_format, r.seconds))
                }));
                if self.library.state(id).is_some() {
                    rows.push(
                        Item::new(
                            self.controls
                                .interface_language
                                .history_summary_text("Continue reading"),
                            Action::OpenTracked(id),
                        )
                        .detail(
                            self.controls
                                .interface_language
                                .history_summary_text("Resume this book's saved position"),
                        ),
                    );
                }
            }
            Page::CurrentStatistics => {
                let Some(id) = book else {
                    rows.push(
                        Item::new("Choose a book to view current statistics", Action::Heading)
                            .detail("Return to Reading statistics and select a book."),
                    );
                    return rows;
                };
                let now = Instant::now();
                let wall = crate::mark_time::now();
                let session = history.current_session_summary(id, now);
                let recorded = history.summary(Some(id), None);
                let today = self.history_timeline_today();
                let mut today_seconds = history.day_seconds(today, Some(id), Zone::Local);
                if wall.is_some_and(|wall| {
                    Zone::Local.date_with_origin(wall, options.day_start) == Some(today)
                }) {
                    today_seconds =
                        today_seconds.saturating_add(history.active_unrecorded_seconds(id, now));
                }
                let daily = history.days(Some(id), Zone::Local);
                let dated_seconds = daily.values().map(|day| day.seconds).sum::<u64>();
                let days_read = daily.values().filter(|day| day.seconds > 0).count();
                let average_day = if days_read > 0 {
                    dated_seconds / days_read as u64
                } else {
                    0
                };
                let average_screen = if recorded.screens > 0 {
                    recorded.seconds / recorded.screens as u64
                } else {
                    0
                };
                let state = self.library.state(id);
                let page_progress = self.current_statistics_page_progress(id);
                // KOReader's "Read pages": distinct pages with a recorded visit.
                let distinct = history
                    .visits()
                    .iter()
                    .filter(|visit| visit.book == id)
                    .map(|visit| visit.page)
                    .collect::<std::collections::BTreeSet<_>>()
                    .len();
                rows.extend([
                    Item::new("Reading session", Action::Heading)
                        .detail(short_time(self.controls.duration_format, session.seconds)),
                    Item::new("Today", Action::Heading)
                        .detail(short_time(self.controls.duration_format, today_seconds)),
                    Item::new("Pages read this session", Action::Heading)
                        .detail(session.screens.to_string()),
                    // KOReader's current book statistics.
                    Item::new("Pages read today", Action::Heading)
                        .detail(daily.get(&today).map_or(0, |day| day.screens).to_string()),
                    Item::new("Distinct pages read", Action::Heading).detail(
                        match page_progress
                            .map(|(_, total)| total)
                            .filter(|total| *total > 0)
                        {
                            Some(total) => format!(
                                "{distinct} · {}%",
                                (distinct.saturating_mul(100) / total as usize).min(100)
                            ),
                            None => distinct.to_string(),
                        },
                    ),
                    Item::new("Book start date", Action::Heading).detail(
                        daily.keys().next().map_or_else(
                            || "Not recorded yet".into(),
                            |start| match start.days_until(today) {
                                0 => format!("{} · today", start.label()),
                                1 => format!("{} · 1 day ago", start.label()),
                                days => format!("{} · {days} days ago", start.label()),
                            },
                        ),
                    ),
                    // KOReader's statistics for a book also give its last read date.
                    Item::new("Last read", Action::Heading).detail(
                        state
                            .and_then(|state| state.last_read_at)
                            .and_then(|time| Zone::Local.date_with_origin(time, options.day_start))
                            .map_or_else(
                                || "Not recorded yet".into(),
                                |last| match last.days_until(today) {
                                    0 => format!("{} · today", last.label()),
                                    1 => format!("{} · 1 day ago", last.label()),
                                    days => format!("{} · {days} days ago", last.label()),
                                },
                            ),
                    ),
                    Item::new("Saved reading progress", Action::Heading).detail(
                        page_progress.map_or_else(
                            || {
                                state.and_then(|state| state.reading_percent).map_or_else(
                                    || "Not available".into(),
                                    |percent| format!("{percent}%"),
                                )
                            },
                            |(current, total)| {
                                format!(
                                    "Page {current} of {total} · {}%",
                                    (current.saturating_mul(100) / total.max(1)).min(100)
                                )
                            },
                        ),
                    ),
                    Item::new("Total tracked reading time", Action::Heading).detail(short_time(
                        self.controls.duration_format,
                        recorded.seconds.saturating_add(history.prior(Some(id))),
                    )),
                    Item::new("Average per recorded reading day", Action::Heading).detail(
                        if days_read == 0 {
                            "Not available".into()
                        } else {
                            format!(
                                "{} · {days_read} days",
                                short_time(self.controls.duration_format, average_day)
                            )
                        },
                    ),
                    Item::new("Average per screen", Action::Heading).detail(
                        if recorded.screens == 0 {
                            "Not available".into()
                        } else {
                            short_time(self.controls.duration_format, average_screen)
                        },
                    ),
                ]);
                let finished = state
                    .filter(|state| state.status() == crate::library::ReadingStatus::Finished)
                    .map(|state| {
                        state
                            .status_changed_at
                            .and_then(|time| Zone::Local.date_with_origin(time, options.day_start))
                    });
                if let Some(date) = finished {
                    // KOReader replaces the estimates once the book is finished.
                    rows.push(
                        Item::new("Book marked as finished", Action::Heading).detail(
                            date.map_or_else(|| "Date not recorded".into(), |date| date.label()),
                        ),
                    );
                } else if let Some((current, total)) = page_progress
                    && self.pace.has_samples(id)
                {
                    let left = total.saturating_sub(current);
                    let seconds_left = (self.pace.rate(id) * left as f64)
                        .ceil()
                        .clamp(0.0, u64::MAX as f64) as u64;
                    rows.push(
                        Item::new("Estimated time left", Action::Heading).detail(format!(
                            "{} · based on this book's recorded page-time samples",
                            short_time(self.controls.duration_format, seconds_left)
                        )),
                    );
                    let finish = if average_day > 0 && seconds_left > 0 {
                        let days = seconds_left.saturating_add(average_day - 1) / average_day;
                        i32::try_from(days)
                            .ok()
                            .and_then(|days| today.add_days(days))
                            .map_or_else(|| "Unavailable".into(), |date| date.label())
                    } else if seconds_left == 0 {
                        today.label()
                    } else {
                        "Need recorded reading days".into()
                    };
                    rows.push(Item::new("Estimated finish", Action::Heading).detail(finish));
                } else {
                    let unavailable = if page_progress.is_some() {
                        "Unavailable until this book has page-time samples."
                    } else {
                        "Unavailable until a whole-book page count is ready."
                    };
                    rows.extend([
                        Item::new("Estimated time left", Action::Heading).detail(unavailable),
                        Item::new("Estimated finish", Action::Heading).detail(unavailable),
                    ]);
                }
                if finished.is_none() {
                    // KOReader explains its estimates when their rows are tapped.
                    rows.push(Item::new("About the estimates", Action::Heading).detail(
                        "Time left is the pages left times this book's recorded time per page; \
                         the finish date spreads it over the average reading day",
                    ));
                }
                let bookmarks = state.map_or(0, |state| state.bookmarks.len());
                let highlights = state.map_or(0, |state| {
                    state.highlights.len() + state.pdf_highlights.len()
                });
                let notes = state.map_or(0, |state| {
                    state
                        .bookmarks
                        .iter()
                        .filter(|mark| {
                            mark.note
                                .as_deref()
                                .is_some_and(|note| !note.trim().is_empty())
                        })
                        .count()
                        + state
                            .highlights
                            .iter()
                            .filter(|mark| {
                                mark.note
                                    .as_deref()
                                    .is_some_and(|note| !note.trim().is_empty())
                            })
                            .count()
                        + state
                            .pdf_highlights
                            .iter()
                            .filter(|mark| {
                                mark.note
                                    .as_deref()
                                    .is_some_and(|note| !note.trim().is_empty())
                            })
                            .count()
                });
                rows.extend([
                    Item::new("Bookmarks", Action::Heading).detail(bookmarks.to_string()),
                    Item::new("Highlights", Action::Heading).detail(highlights.to_string()),
                    Item::new("Notes", Action::Heading).detail(notes.to_string()),
                ]);
            }
            Page::ConfirmPeriodReset => return self.period_reset_items(),
            Page::Resets | Page::ResetBooks | Page::ConfirmReset(_) => {
                return self.history_reset_items(page);
            }
            Page::Options => {
                let language = self.controls.interface_language;
                let opt = |title: &str, value: String, next: Options| {
                    Item::new(
                        language.history_settings_text(title),
                        Action::ReadingHistory(Command::Configure(next)),
                    )
                    .detail(value)
                };
                rows.push(opt(
                    "Reading statistics",
                    language
                        .history_settings_text(if options.enabled { "On" } else { "Off" })
                        .into(),
                    Options {
                        enabled: !options.enabled,
                        ..options
                    },
                ));
                rows.push(
                    Item::new(
                        language.history_settings_text("Read page duration limits"),
                        Action::ReadingHistory(Command::EditDurationLimits),
                    )
                    .detail(format!(
                        "{} s - {} s",
                        format_duration_setting(options.min_duration_millis()),
                        format_duration_setting(options.max_duration_millis())
                    )),
                );
                rows.push(opt(
                    "Freeze finished books",
                    language
                        .history_settings_text(if options.freeze_finished { "On" } else { "Off" })
                        .into(),
                    Options {
                        freeze_finished: !options.freeze_finished,
                        ..options
                    },
                ));
                rows.extend(self.calendar_setting_items());
                rows.push(opt(
                    "Hourly histogram",
                    language
                        .history_settings_text(if options.histogram { "On" } else { "Off" })
                        .into(),
                    Options {
                        histogram: !options.histogram,
                        ..options
                    },
                ));
                rows.push(opt(
                    "Browse future months",
                    language
                        .history_settings_text(if options.future_months { "On" } else { "Off" })
                        .into(),
                    Options {
                        future_months: !options.future_months,
                        ..options
                    },
                ));
                rows.push(show(
                    language.history_settings_text("Reset statistics"),
                    Page::Resets,
                ));
                rows.push(
                    Item::new(
                        language.history_settings_text("Visit filters apply to new reading"),
                        Action::Heading,
                    )
                    .detail(language.history_settings_text(
                        "Quick skims are ignored. Rereads retain their own sessions.",
                    )),
                );
            }
            Page::CalendarChoice(choice) => return self.calendar_choice_items(choice),
            Page::ImportKoReader => return self.koreader_statistics_import_items(),
            Page::ChooseKoReaderDatabase => return self.koreader_database_items(),
            Page::TimeRange
            | Page::Range(_)
            | Page::Periods(_)
            | Page::PeriodBooks(_, _)
            | Page::PeriodBook(_, _, _) => {
                return self.history_report_window(page, 0, usize::MAX).unwrap().1;
            }
            Page::Calendar | Page::Day(_) | Page::Progress => {}
        }
        rows
    }
    pub(super) fn reading_history_input(&mut self, input: Input) -> Option<Change> {
        let Screen::ReadingHistory(page) = self.screen else {
            return None;
        };
        if page == Page::Progress {
            return self.reading_progress_input(input);
        }
        if let Some(change) = self.timeline_start_input(input) {
            return Some(change);
        }
        if let Some(change) = self.duration_limits_input(input) {
            return Some(change);
        }
        if page == Page::Calendar
            && let Some(change) = self.history_month_navigation_input(input)
        {
            return Some(change);
        }
        let back = if matches!(page, Page::ImportKoReader | Page::ChooseKoReaderDatabase) {
            self.navigation_layout().back()
        } else {
            back_button(WIDTH as i32)
        };
        if matches!(input, Input::Tap(x, y) if back.contains(x, y))
            || (page == Page::ChooseKoReaderDatabase
                && self.list_page == 0
                && input == Input::PageBack)
        {
            self.history_back();
            return Some(Change::Partial);
        }
        if let Some(change) = self.period_reset_input(page, input) {
            return Some(change);
        }
        let day_step = |delta| {
            if let Page::Day(day) = page {
                let count = runs(&self.reading_history, day, self.history_view.book).len();
                if (delta < 0 && self.history_view.run_page > 0)
                    || (delta > 0 && (self.history_view.run_page + 1) * RUN_ROWS < count)
                {
                    return Command::RunPage(delta);
                }
            }
            Command::Day(delta)
        };
        let command = match input {
            Input::PageBack if page == Page::Calendar => Some(Command::Month(-1)),
            Input::PageForward if page == Page::Calendar => Some(Command::Month(1)),
            Input::PageBack if matches!(page, Page::Day(_)) => Some(day_step(-1)),
            Input::PageForward if matches!(page, Page::Day(_)) => Some(day_step(1)),
            Input::Swipe { dx, dy, .. }
                if matches!(page, Page::Calendar | Page::Day(_))
                    && dx.abs() > 60.
                    && dx.abs() > dy.abs() =>
            {
                Some(if page == Page::Calendar {
                    Command::Month(if dx > 0. { -1 } else { 1 })
                } else {
                    Command::Day(if dx > 0. { -1 } else { 1 })
                })
            }
            Input::Tap(x, y) if matches!(page, Page::Calendar | Page::Day(_)) => {
                if page != Page::Calendar && PREVIOUS.contains(x, y) {
                    Some(Command::Day(-1))
                } else if page != Page::Calendar && NEXT.contains(x, y) {
                    Some(Command::Day(1))
                } else if SUMMARY.contains(x, y) {
                    Some(Command::Show(Page::Summary))
                } else if DAILY.contains(x, y) {
                    Some(Command::Show(Page::Daily))
                } else if TODAY.contains(x, y) {
                    Some(Command::Today)
                } else if OPTIONS.contains(x, y) {
                    Some(Command::Show(Page::Options))
                } else if FILTER.contains(x, y) {
                    Some(Command::Show(Page::Books))
                } else if let Page::Day(day) = page {
                    let rows = runs(&self.reading_history, day, self.history_view.book);
                    let first = self.history_view.run_page * RUN_ROWS;
                    if Rect::new(40, 1450, 330, 70).contains(x, y) && self.history_view.run_page > 0
                    {
                        Some(Command::RunPage(-1))
                    } else if Rect::new(894, 1450, 330, 70).contains(x, y)
                        && first + RUN_ROWS < rows.len()
                    {
                        Some(Command::RunPage(1))
                    } else {
                        rows.iter()
                            .skip(first)
                            .take(RUN_ROWS)
                            .enumerate()
                            .find(|(i, _)| {
                                Rect::new(40, RUN_Y + *i as i32 * 100, 1184, 96).contains(x, y)
                            })
                            .map(|(_, r)| Command::Show(Page::BookDay(day, r.book)))
                    }
                } else {
                    let month = self.history_view.month;
                    let offset =
                        (month.weekday() + 7 - self.reading_history.options().week_start) % 7;
                    (1..=month.month_days())
                        .find(|day| cell(usize::from(offset + *day - 1)).contains(x, y))
                        .map(|day| Date { day, ..month })
                        .filter(|d| *d <= Date::today())
                        .map(|day| Command::Show(Page::Day(day)))
                }
            }
            _ => None,
        };
        command.map(|command| match self.activate_reading_history(command) {
            Ok(()) => Change::Partial,
            Err(error) => self.report(error),
        })
    }
}
#[cfg(test)]
mod tests;
