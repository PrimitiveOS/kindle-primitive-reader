//! Dated, filtered page visits. Earlier aggregate screen time stays explicitly undated.
pub(crate) mod date;
pub(crate) mod report;
pub(crate) mod reset;
pub(crate) mod sqlite_import;
use date::{Date, Zone};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs,
    io::{self, Read, Write},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

const MAX_VISITS: usize = 100_000;
const MAX_BOOKS: usize = 10_000;
const MAX_BYTES: u64 = 16 * 1024 * 1024;
const CHECKPOINT: Duration = Duration::from_secs(60);
pub(crate) const MIN_DURATION_MILLIS_RANGE: std::ops::RangeInclusive<u32> = 0..=120_000;
pub(crate) const MAX_DURATION_MILLIS_RANGE: std::ops::RangeInclusive<u32> = 10_000..=7_200_000;
const MAX_VISIT_MILLIS: u64 = 7_200_000;
const MAX_VISIT_SECONDS: u32 = 7200;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default)]
pub(crate) struct Options {
    pub enabled: bool,
    pub min_seconds: u32,
    pub max_seconds: u32,
    /// Exact fractional-second override. Legacy journals keep whole-second
    /// fields; this additive value is used only when the setting has fractions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_duration_ms: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_duration_ms: Option<u32>,
    pub freeze_finished: bool,
    pub week_start: u8,
    pub day_start: u16,
    /// Older journals always applied a saved timeline shift to the month view.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shift_calendar: Option<bool>,
    pub calendar_book_spans: u8,
    pub histogram: bool,
    pub future_months: bool,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            enabled: true,
            min_seconds: 5,
            max_seconds: 120,
            min_duration_ms: None,
            max_duration_ms: None,
            freeze_finished: false,
            week_start: 1,
            day_start: 0,
            shift_calendar: None,
            calendar_book_spans: 3,
            histogram: true,
            future_months: false,
        }
    }
}
impl Options {
    pub(crate) fn min_duration_millis(self) -> u32 {
        self.min_duration_ms
            .unwrap_or_else(|| self.min_seconds.saturating_mul(1000))
    }

    pub(crate) fn max_duration_millis(self) -> u32 {
        self.max_duration_ms
            .unwrap_or_else(|| self.max_seconds.saturating_mul(1000))
    }

    pub(crate) fn min_duration_seconds_ceil(self) -> u32 {
        self.min_duration_millis().div_ceil(1000)
    }

    pub(crate) fn max_duration_seconds_floor(self) -> u32 {
        self.max_duration_millis() / 1000
    }

    pub(crate) fn set_min_duration_millis(&mut self, millis: u32) {
        self.min_seconds = millis / 1000;
        self.min_duration_ms = (millis % 1000 != 0).then_some(millis);
    }

    pub(crate) fn set_max_duration_millis(&mut self, millis: u32) {
        self.max_seconds = millis / 1000;
        self.max_duration_ms = (millis % 1000 != 0).then_some(millis);
    }

    fn duration_overrides_valid(self) -> bool {
        self.min_duration_ms
            .is_none_or(|millis| millis / 1000 == self.min_seconds && millis % 1000 != 0)
            && self
                .max_duration_ms
                .is_none_or(|millis| millis / 1000 == self.max_seconds && millis % 1000 != 0)
    }

    pub(crate) fn duration_limits_valid(self) -> bool {
        if !self.duration_overrides_valid() {
            return false;
        }
        let min = self.min_duration_millis();
        let max = self.max_duration_millis();
        let stock_limits =
            MIN_DURATION_MILLIS_RANGE.contains(&min) && MAX_DURATION_MILLIS_RANGE.contains(&max);
        let legacy_limits = min > 0 && min <= max && max <= 3_600_000;
        stock_limits || legacy_limits
    }

    fn valid(self) -> bool {
        self.duration_limits_valid()
            && self.week_start <= 6
            && self.day_start < 1440
            && (1..=5).contains(&self.calendar_book_spans)
    }

    pub(crate) fn calendar_uses_shift(self) -> bool {
        self.shift_calendar.unwrap_or(self.day_start > 0)
    }

    fn calendar_start(self) -> u16 {
        if self.calendar_uses_shift() {
            self.day_start
        } else {
            0
        }
    }
}

#[derive(Default)]
pub(crate) struct CalendarDay {
    pub(crate) seconds: u64,
    /// Most reading time first, with a stable book-ID tiebreaker.
    pub(crate) books: Vec<u64>,
    pub(crate) hours: [u32; 24],
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct Visit {
    pub book: u64,
    pub page: u64,
    /// Number of adjacent physical pages visible at this position. None marks
    /// legacy/imported positions or reflow anchors whose page kind is unknown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fixed_page_span: Option<u8>,
    pub start: Option<i64>,
    pub seconds: u32,
    /// Fractional part of `seconds`, in milliseconds. Missing in old journals.
    #[serde(default, skip_serializing_if = "is_zero_u16")]
    pub fractional_millis: u16,
    /// Optional spine index recorded for newer reflow visits; old journals
    /// and fixed-document visits remain unassigned.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reflow_chapter: Option<ReflowChapter>,
    // Checkpoints can append to the same visit without making a second reread.
    id: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
pub(crate) struct ReflowChapter {
    pub publication: u64,
    pub chapter: u32,
}

impl Visit {
    fn valid(&self) -> bool {
        self.fixed_page_span
            .is_none_or(|span| (1..=2).contains(&span))
            && self.fractional_millis < 1000
            && (1..=MAX_VISIT_MILLIS)
                .contains(&(u64::from(self.seconds) * 1000 + u64::from(self.fractional_millis)))
            && self.start.is_none_or(valid_wall)
    }

    pub(crate) fn duration_millis(&self) -> u64 {
        u64::from(self.seconds) * 1000 + u64::from(self.fractional_millis)
    }

    fn set_duration_millis(&mut self, millis: u64) {
        self.seconds = (millis / 1000).min(u64::from(u32::MAX)) as u32;
        self.fractional_millis = (millis % 1000) as u16;
    }
}

fn is_zero_u16(value: &u16) -> bool {
    *value == 0
}
#[derive(Clone, Default, Deserialize, Serialize)]
struct Data {
    version: u8,
    #[serde(default)]
    options: Options,
    prior: BTreeMap<u64, u64>,
    titles: BTreeMap<u64, String>,
    visits: Vec<Visit>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    resets: BTreeMap<u64, reset::Baseline>,
}

pub(crate) fn backup_value(bytes: &[u8]) -> io::Result<serde_json::Value> {
    if bytes.len() as u64 > MAX_BYTES {
        return Err(invalid());
    }
    let data: Data = serde_json::from_slice(bytes)?;
    if data.version != 1
        || !data.options.valid()
        || data.prior.len() > MAX_BOOKS
        || data.titles.len() > MAX_BOOKS
        || data.resets.len() > MAX_BOOKS
        || data.visits.len() > MAX_VISITS
        || data.titles.values().any(|s| s.len() > 1024)
        || data.visits.iter().any(|visit| !visit.valid())
    {
        return Err(invalid());
    }
    serde_json::to_value(data).map_err(io::Error::other)
}
#[derive(Clone)]
struct Part {
    start: Option<i64>,
    milliseconds: u32,
}
#[derive(Clone)]
struct Active {
    book: u64,
    page: u64,
    fixed_page_span: Option<u8>,
    reflow_chapter: Option<ReflowChapter>,
    id: u64,
    observed: Instant,
    last_wall: Option<i64>,
    cursor: Option<i64>,
    running: bool,
    elapsed: Duration,
    credited_millis: u64,
    pending: Vec<Part>,
    next_checkpoint: Instant,
}
impl Active {
    fn observe(&mut self, now: Instant, wall: Option<i64>, options: Options) {
        if !self.running {
            return;
        }
        let elapsed = now.saturating_duration_since(self.observed);
        let known = now >= self.observed
            && self.last_wall.zip(wall).is_some_and(|(a, b)| {
                b.checked_sub(a).is_some_and(|difference| {
                    difference >= 0 && difference.abs_diff(elapsed.as_secs() as i64) <= 2
                })
            });
        self.elapsed = self.elapsed.saturating_add(elapsed);
        let accounted = self.credited_millis
            + self
                .pending
                .iter()
                .map(|part| u64::from(part.milliseconds))
                .sum::<u64>();
        // KOReader's statistics plugin timestamps page changes to whole seconds;
        // retain that clock resolution while allowing its fractional max cap.
        let total = (self.elapsed.as_secs().saturating_mul(1000))
            .min(u64::from(options.max_duration_millis()));
        if total > accounted {
            let milliseconds = (total - accounted) as u32;
            let start = if known {
                self.cursor.or(self.last_wall)
            } else {
                None
            };
            if let Some(last) = self.pending.last_mut()
                && last
                    .start
                    .map(|s| s + i64::from(last.milliseconds.div_ceil(1000)))
                    == start
            {
                last.milliseconds += milliseconds;
            } else {
                self.pending.push(Part {
                    start,
                    milliseconds,
                });
            }
            self.cursor = if known {
                start.and_then(|s| s.checked_add(i64::from(milliseconds.div_ceil(1000))))
            } else {
                wall
            };
        } else if !known {
            self.cursor = None;
        }
        self.observed = now.max(self.observed);
        self.last_wall = wall;
    }
}

pub(crate) struct History {
    path: PathBuf,
    data: Data,
    saved_digest: Option<ring::digest::Digest>,
    saved_max_visit_id: u64,
    active: Option<Active>,
    next_id: u64,
    dirty: bool,
    read_only: bool,
    session_since: Option<i64>,
}
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub(crate) struct Summary {
    pub seconds: u64,
    pub screens: usize,
    pub capped_seconds: u64,
    pub books: usize,
}
impl History {
    pub(crate) fn load(path: PathBuf, prior: BTreeMap<u64, u64>) -> Self {
        let loaded = primitive_app::with_storage(|| {
            let bytes = read_journal(&path)?;
            let data: Data = serde_json::from_slice(&bytes).map_err(io::Error::other)?;
            if data.version != 1
                || !data.options.valid()
                || data.prior.len() > MAX_BOOKS
                || data.titles.len() > MAX_BOOKS
                || data.resets.len() > MAX_BOOKS
                || data.visits.len() > MAX_VISITS
                || data.titles.values().any(|s| s.len() > 1024)
                || data.visits.iter().any(|visit| !visit.valid())
            {
                return Err(invalid());
            }
            Ok((data, ring::digest::digest(&ring::digest::SHA256, &bytes)))
        });
        let missing = loaded
            .as_ref()
            .is_err_and(|e| e.kind() == io::ErrorKind::NotFound);
        let read_only = loaded.is_err() && !missing;
        let (data, saved_digest) = match loaded {
            Ok((data, digest)) => (data, Some(digest)),
            Err(_) => (
                Data {
                    version: 1,
                    prior,
                    options: Options::default(),
                    ..Default::default()
                },
                None,
            ),
        };
        let next_id = data
            .visits
            .iter()
            .map(|v| v.id)
            .max()
            .unwrap_or(0)
            .saturating_add(1);
        let saved_max_visit_id = data.visits.iter().map(|visit| visit.id).max().unwrap_or(0);
        Self {
            path,
            data,
            saved_digest,
            saved_max_visit_id,
            active: None,
            next_id,
            dirty: missing,
            read_only,
            session_since: crate::mark_time::now(),
        }
    }
    pub(crate) fn options(&self) -> Options {
        self.data.options
    }
    /// Use the same dated-visit rule as the current-session statistics report.
    pub(crate) fn visit_in_current_session(&self, visit: &Visit, now: i64) -> bool {
        visit.start.is_some_and(|start| {
            start <= now && self.session_since.is_some_and(|since| start >= since)
        })
    }
    pub(crate) fn begin_session(&mut self, wall: Option<i64>) {
        self.session_since = wall.filter(|&time| valid_wall(time));
    }
    pub(crate) fn configure(
        &mut self,
        options: Options,
        now: Instant,
        wall: Option<i64>,
    ) -> io::Result<()> {
        if !options.valid() {
            return Err(invalid());
        }
        self.set_page_at(None, now, wall);
        self.active = None;
        if self.read_only {
            return Err(invalid());
        }
        let previous = std::mem::replace(&mut self.data.options, options);
        self.dirty = true;
        if let Err(error) = self.save(now, wall, true) {
            self.data.options = previous;
            return Err(error);
        }
        if !previous.enabled && options.enabled {
            self.begin_session(wall);
        }
        Ok(())
    }
    pub(crate) fn remember_title(&mut self, book: u64, title: &str) {
        if !self.read_only
            && title.len() <= 1024
            && (self.data.titles.len() < MAX_BOOKS || self.data.titles.contains_key(&book))
            && self.data.titles.get(&book).is_none_or(|old| old != title)
        {
            self.data.titles.insert(book, title.to_owned());
            self.dirty = true;
        }
    }
    pub(crate) fn title(&self, book: u64) -> Option<&str> {
        self.data.titles.get(&book).map(String::as_str)
    }
    pub(crate) fn prior(&self, book: Option<u64>) -> u64 {
        self.data
            .prior
            .iter()
            .filter(|(id, _)| book.is_none_or(|b| b == **id))
            .fold(0u64, |a, (_, b)| a.saturating_add(*b))
    }
    pub(crate) fn warning(&self) -> Option<&'static str> {
        if self.read_only {
            Some("Stored history is unrecognized and has been preserved.")
        } else if self.data.visits.len() >= MAX_VISITS || self.next_id == u64::MAX {
            Some("Reading history is full. Existing records have been preserved.")
        } else {
            None
        }
    }
    pub(crate) fn set_page(&mut self, page: Option<(u64, u64)>, now: Instant) {
        self.set_page_at(page, now, crate::mark_time::now());
    }
    pub(crate) fn set_page_at(
        &mut self,
        page: Option<(u64, u64)>,
        now: Instant,
        wall: Option<i64>,
    ) {
        self.set_page_at_with_chapter(page, None, None, now, wall);
    }

    /// Attribute newly observed reflow visits and tag fixed-page spans without
    /// changing page keys or the interpretation of existing journal entries.
    pub(crate) fn set_page_with_chapter(
        &mut self,
        page: Option<(u64, u64)>,
        chapter: Option<ReflowChapter>,
        fixed_page_span: Option<u8>,
        now: Instant,
    ) {
        self.set_page_at_with_chapter(page, chapter, fixed_page_span, now, crate::mark_time::now());
    }

    fn set_page_at_with_chapter(
        &mut self,
        page: Option<(u64, u64)>,
        chapter: Option<ReflowChapter>,
        fixed_page_span: Option<u8>,
        now: Instant,
        wall: Option<i64>,
    ) {
        let fixed_page_span = fixed_page_span.filter(|span| (1..=2).contains(span));
        let wall = wall.filter(|&w| valid_wall(w));
        if let Some(active) = &mut self.active
            && page == Some((active.book, active.page))
            && chapter == active.reflow_chapter
            && fixed_page_span.is_some() == active.fixed_page_span.is_some()
            && !active.running
        {
            active.fixed_page_span = match (active.fixed_page_span, fixed_page_span) {
                (Some(current), Some(next)) => Some(current.max(next)),
                (current, _) => current,
            };
            active.running = true;
            active.observed = now;
            active.last_wall = wall;
            active.cursor = wall;
            active.next_checkpoint = now + CHECKPOINT;
            return;
        }
        self.accrue(now, wall);
        if page.is_none() {
            if let Some(active) = &mut self.active {
                active.running = false;
            }
            return;
        }
        if self.active.as_ref().map(|a| {
            (
                a.book,
                a.page,
                a.reflow_chapter,
                a.fixed_page_span.is_some(),
            )
        }) == page.map(|(book, page)| (book, page, chapter, fixed_page_span.is_some()))
        {
            if let Some(active) = &mut self.active {
                active.fixed_page_span = match (active.fixed_page_span, fixed_page_span) {
                    (Some(current), Some(next)) => Some(current.max(next)),
                    (current, _) => current,
                };
            }
            return;
        }
        self.active = None;
        if self.data.options.enabled
            && self.warning().is_none()
            && let Some((book, page)) = page
        {
            self.active = Some(Active {
                book,
                page,
                fixed_page_span,
                reflow_chapter: chapter,
                id: self.next_id,
                observed: now,
                last_wall: wall,
                cursor: wall,
                running: true,
                elapsed: Duration::ZERO,
                credited_millis: 0,
                pending: Vec::new(),
                next_checkpoint: now + CHECKPOINT,
            });
            self.next_id = self.next_id.saturating_add(1);
        }
    }
    pub(crate) fn finish(&mut self, now: Instant) {
        self.set_page(None, now);
        self.active = None;
    }
    pub(crate) fn discard_active(&mut self) {
        self.active = None;
    }
    pub(crate) fn deadline(&self) -> Option<Instant> {
        self.active
            .as_ref()
            .filter(|a| a.running)
            .map(|a| a.next_checkpoint)
    }
    fn accrue(&mut self, now: Instant, wall: Option<i64>) {
        let Some(active) = &mut self.active else {
            return;
        };
        active.observe(now, wall.filter(|&w| valid_wall(w)), self.data.options);
        let elapsed_millis = active.elapsed.as_secs().saturating_mul(1000);
        // Stock counts a visit above the maximum at the cap, even when Min exceeds Max.
        if elapsed_millis < u64::from(self.data.options.min_duration_millis())
            && elapsed_millis <= u64::from(self.data.options.max_duration_millis())
        {
            return;
        }
        let mut consumed = 0;
        for part in &active.pending {
            if let Some(last) = self.data.visits.last_mut()
                && last.id == active.id
                && last
                    .start
                    .map(|s| s + last.duration_millis().div_ceil(1000) as i64)
                    == part.start
            {
                last.set_duration_millis(
                    last.duration_millis()
                        .saturating_add(u64::from(part.milliseconds)),
                );
                if let Some(span) = active.fixed_page_span {
                    last.fixed_page_span = Some(last.fixed_page_span.unwrap_or(1).max(span));
                }
            } else if self.data.visits.len() < MAX_VISITS {
                let mut visit = Visit {
                    book: active.book,
                    page: active.page,
                    fixed_page_span: active.fixed_page_span,
                    start: part.start,
                    seconds: 0,
                    fractional_millis: 0,
                    reflow_chapter: active.reflow_chapter,
                    id: active.id,
                };
                visit.set_duration_millis(u64::from(part.milliseconds));
                self.data.visits.push(visit);
            } else {
                break;
            }
            active.credited_millis += u64::from(part.milliseconds);
            consumed += 1;
            self.dirty = true;
        }
        active.pending.drain(..consumed);
    }
    pub(crate) fn save(
        &mut self,
        now: Instant,
        wall: Option<i64>,
        force: bool,
    ) -> io::Result<bool> {
        if self.read_only {
            return Ok(false);
        }
        if !force && self.deadline().is_none_or(|deadline| now < deadline) {
            return Ok(false);
        }
        // Roll back the projected active segment on I/O failure. A USB return
        // can then discard it without ever charging the disconnected interval.
        let before = self.data.visits.clone();
        let active = self.active.clone();
        let dirty = self.dirty;
        self.accrue(now, wall);
        let result = (|| {
            if !self.dirty {
                return Ok(false);
            }
            self.persist()?;
            Ok(true)
        })();
        if result.is_ok() {
            self.dirty = false;
        } else {
            self.data.visits = before;
            self.active = active;
            self.dirty = dirty;
        }
        if let Some(active) = &mut self.active {
            active.next_checkpoint = now + CHECKPOINT;
        }
        result
    }
    fn persist(&mut self) -> io::Result<()> {
        let mut bytes = serde_json::to_vec(&self.data).map_err(io::Error::other)?;
        let mut reduced = None;
        if bytes.len() as u64 > MAX_BYTES {
            // Never remove committed timing or attribution. If newly added
            // optional chapter metadata alone exceeds the journal budget,
            // retain the visits and persist those new records unassigned.
            let mut candidate = self.data.clone();
            let mut omitted = 0usize;
            for visit in &mut candidate.visits {
                if visit.id > self.saved_max_visit_id && visit.reflow_chapter.take().is_some() {
                    omitted += 1;
                }
            }
            if omitted == 0 {
                return Err(invalid());
            }
            bytes = serde_json::to_vec(&candidate).map_err(io::Error::other)?;
            if bytes.len() as u64 > MAX_BYTES {
                return Err(invalid());
            }
            reduced = Some((candidate, omitted));
        }
        primitive_app::with_storage(|| {
            let lock = journal_lock(&self.path)?;
            let on_disk = match read_journal(&self.path) {
                Ok(current) => Some(ring::digest::digest(&ring::digest::SHA256, &current)),
                Err(error) if error.kind() == io::ErrorKind::NotFound => None,
                Err(error) => return Err(error),
            };
            if on_disk.as_ref().map(AsRef::<[u8]>::as_ref)
                != self.saved_digest.as_ref().map(AsRef::<[u8]>::as_ref)
            {
                return Err(io::Error::other(
                    "Reading statistics changed on disk. Reopen Reader before saving.",
                ));
            }
            let result = write_journal(&self.path, &bytes);
            drop(lock);
            result
        })?;
        if let Some((candidate, omitted)) = reduced {
            self.data = candidate;
            eprintln!(
                "reader statistics_chapter_attribution_omitted={omitted} reason=journal_limit"
            );
        }
        self.saved_digest = Some(ring::digest::digest(&ring::digest::SHA256, &bytes));
        self.saved_max_visit_id = self
            .data
            .visits
            .iter()
            .map(|visit| visit.id)
            .max()
            .unwrap_or(0);
        Ok(())
    }
    pub(crate) fn visits(&self) -> &[Visit] {
        &self.data.visits
    }

    /// Count distinct physical fixed-document pages recorded in the bounded
    /// visit journal. Reflow page keys are source-anchor hashes and are not
    /// interpreted as page numbers here.
    pub(crate) fn fixed_page_read_counts(&self, page_totals: &[(u64, u32)]) -> HashMap<u64, u32> {
        fn record_page_span(
            pages: &mut HashMap<u64, BTreeSet<u32>>,
            totals: &HashMap<u64, u32>,
            book: u64,
            first: u64,
            span: u8,
        ) {
            let Some(&total) = totals.get(&book) else {
                return;
            };
            let Ok(first) = u32::try_from(first) else {
                return;
            };
            for offset in 0..u32::from(span.clamp(1, 2)) {
                let Some(page) = first.checked_add(offset).filter(|page| *page < total) else {
                    break;
                };
                pages.entry(book).or_default().insert(page);
            }
        }

        let totals: HashMap<_, _> = page_totals
            .iter()
            .copied()
            .filter(|(_, total)| (1..=10_000).contains(total))
            .collect();
        let mut pages: HashMap<u64, BTreeSet<u32>> = HashMap::new();
        for visit in self
            .data
            .visits
            .iter()
            .filter(|visit| visit.fixed_page_span.is_some())
        {
            record_page_span(
                &mut pages,
                &totals,
                visit.book,
                visit.page,
                visit.fixed_page_span.unwrap_or(1),
            );
        }
        if let Some(active) = self.active.as_ref().filter(|active| {
            active.fixed_page_span.is_some()
                && (active.credited_millis > 0
                    || !active.pending.is_empty()
                    || active.elapsed.as_millis()
                        >= u128::from(self.data.options.min_duration_millis()))
        }) {
            record_page_span(
                &mut pages,
                &totals,
                active.book,
                active.page,
                active.fixed_page_span.unwrap_or(1),
            );
        }
        totals
            .into_keys()
            .map(|book| {
                let count = pages
                    .remove(&book)
                    .map_or(0, |pages| pages.len().min(u32::MAX as usize) as u32);
                (book, count)
            })
            .collect()
    }

    /// Reading totals since this Reader process began. The currently visible
    /// page is projected through `now`, including dwell that has not reached a
    /// journal checkpoint yet.
    pub(crate) fn current_session_summary(&self, book: u64, now: Instant) -> Summary {
        let wall = crate::mark_time::now();
        let mut pages = BTreeSet::new();
        let mut total_millis = 0u64;
        let mut active_recorded_millis = 0u64;
        for visit in &self.data.visits {
            if visit.book != book {
                continue;
            }
            if self.visit_in_current_session(visit, wall.unwrap_or(i64::MIN)) {
                pages.insert(visit.page);
                total_millis = total_millis.saturating_add(visit.duration_millis());
            }
            if self
                .active
                .as_ref()
                .is_some_and(|active| active.book == book && active.id == visit.id)
            {
                active_recorded_millis =
                    active_recorded_millis.saturating_add(visit.duration_millis());
            }
        }
        if let Some(active) = self.active.as_ref().filter(|active| active.book == book) {
            let projected = projected_active_millis(
                active,
                now,
                self.data.options.min_duration_millis(),
                self.data.options.max_duration_millis(),
            );
            total_millis =
                total_millis.saturating_add(projected.saturating_sub(active_recorded_millis));
            if projected > 0 {
                pages.insert(active.page);
            }
        }
        Summary {
            seconds: total_millis / 1000,
            screens: pages.len(),
            ..Summary::default()
        }
    }

    /// Current-page dwell not yet represented in the saved visit journal.
    pub(crate) fn active_unrecorded_seconds(&self, book: u64, now: Instant) -> u64 {
        let Some(active) = self.active.as_ref().filter(|active| active.book == book) else {
            return 0;
        };
        let recorded_millis = self
            .data
            .visits
            .iter()
            .filter(|visit| visit.book == book && visit.id == active.id)
            .map(Visit::duration_millis)
            .sum::<u64>();
        projected_active_millis(
            active,
            now,
            self.data.options.min_duration_millis(),
            self.data.options.max_duration_millis(),
        )
        .saturating_sub(recorded_millis)
            / 1000
    }

    /// Sum only explicitly attributed visits for this edition. Older or
    /// imported page keys cannot be reversed to recover a spine chapter.
    pub(crate) fn reflow_chapter_totals(
        &self,
        book: u64,
        publication: u64,
        chapter_count: usize,
        now: Option<i64>,
    ) -> (HashMap<usize, (u64, bool)>, bool) {
        let mut totals = HashMap::new();
        let mut incomplete = false;
        if !self.data.options.enabled {
            return (totals, false);
        }
        for visit in self.data.visits.iter().filter(|visit| visit.book == book) {
            let Some(chapter) = visit
                .reflow_chapter
                .filter(|location| location.publication == publication)
                .map(|location| location.chapter as usize)
            else {
                incomplete = true;
                continue;
            };
            if chapter >= chapter_count {
                incomplete = true;
                continue;
            }
            let entry = totals.entry(chapter).or_insert((0u64, false));
            entry.0 = entry.0.saturating_add(visit.duration_millis());
            entry.1 |= now.is_some_and(|wall| self.visit_in_current_session(visit, wall));
        }
        for (millis, _) in totals.values_mut() {
            *millis /= 1000;
        }
        (totals, incomplete)
    }
    pub(crate) fn books(&self) -> BTreeSet<u64> {
        self.data
            .visits
            .iter()
            .map(|v| v.book)
            .chain(self.data.prior.keys().copied())
            .collect()
    }
    pub(crate) fn summary(&self, book: Option<u64>, range: Option<(i64, i64)>) -> Summary {
        let mut pages = BTreeMap::<(u64, u64), u64>::new();
        let mut total_millis = 0u64;
        let mut books = BTreeSet::new();
        for visit in &self.data.visits {
            if book.is_some_and(|b| b != visit.book)
                || range.is_some_and(|(a, b)| visit.start.is_none_or(|s| s < a || s >= b))
            {
                continue;
            }
            total_millis = total_millis.saturating_add(visit.duration_millis());
            books.insert(visit.book);
            *pages.entry((visit.book, visit.page)).or_default() += visit.duration_millis();
        }
        let capped_millis = pages
            .values()
            .map(|&millis| millis.min(u64::from(self.data.options.max_duration_millis())))
            .sum::<u64>();
        Summary {
            seconds: total_millis / 1000,
            screens: pages.len(),
            books: books.len(),
            capped_seconds: capped_millis / 1000,
        }
    }
    pub(crate) fn days(&self, book: Option<u64>, zone: Zone) -> BTreeMap<Date, Summary> {
        let calendar = zone.calendar();
        let mut grouped = BTreeMap::<Date, (u64, BTreeMap<(u64, u64), u64>, BTreeSet<u64>)>::new();
        for visit in &self.data.visits {
            if book.is_some_and(|b| b != visit.book) {
                continue;
            }
            let Some(date) = visit.start.and_then(|start| calendar.date(start)) else {
                continue;
            };
            let (seconds, pages, books) = grouped.entry(date).or_default();
            *seconds += visit.duration_millis();
            *pages.entry((visit.book, visit.page)).or_default() += visit.duration_millis();
            books.insert(visit.book);
        }
        grouped
            .into_iter()
            .map(|(date, (seconds, pages, books))| {
                (
                    date,
                    Summary {
                        seconds: seconds / 1000,
                        screens: pages.len(),
                        books: books.len(),
                        capped_seconds: pages
                            .values()
                            .map(|&millis| {
                                millis.min(u64::from(self.data.options.max_duration_millis()))
                            })
                            .sum::<u64>()
                            / 1000,
                    },
                )
            })
            .collect()
    }

    pub(crate) fn calendar_month(
        &self,
        month: Date,
        book: Option<u64>,
        zone: Zone,
    ) -> BTreeMap<Date, CalendarDay> {
        let calendar = zone.calendar();
        let origin = self.data.options.calendar_start();
        let ranges: Vec<_> = (1..=month.month_days())
            .filter_map(|day| {
                let date = Date { day, ..month };
                let (start, end) = calendar.range(date, origin)?;
                Some((date, start, end))
            })
            .collect();
        let mut days = BTreeMap::<Date, (BTreeMap<u64, u64>, [u64; 24])>::new();
        for visit in &self.data.visits {
            if book.is_some_and(|b| b != visit.book) {
                continue;
            }
            let Some(start) = visit.start else {
                continue;
            };
            let start_millis = start.saturating_mul(1000);
            let end_millis = start_millis.saturating_add(visit.duration_millis() as i64);
            let first =
                ranges.partition_point(|&(_, _, until)| until.saturating_mul(1000) <= start_millis);
            for &(date, from, until) in ranges[first..]
                .iter()
                .take_while(|&&(_, from, _)| from.saturating_mul(1000) < end_millis)
            {
                let lower = start_millis.max(from.saturating_mul(1000));
                let upper = end_millis.min(until.saturating_mul(1000));
                if lower < upper {
                    let (books, hours) = days.entry(date).or_default();
                    *books.entry(visit.book).or_default() += (upper - lower) as u64;
                    if self.data.options.histogram {
                        add_hourly_time_millis(&calendar, hours, origin, lower, upper);
                    }
                }
            }
        }
        days.into_iter()
            .map(|(date, (books, hours))| {
                let mut books: Vec<_> = books.into_iter().collect();
                books.sort_unstable_by_key(|&(id, seconds)| (std::cmp::Reverse(seconds), id));
                let day = CalendarDay {
                    seconds: books.iter().map(|&(_, millis)| millis).sum::<u64>() / 1000,
                    books: books.into_iter().map(|(id, _)| id).collect(),
                    hours: hours.map(|millis| (millis / 1000).min(u64::from(u32::MAX)) as u32),
                };
                (date, day)
            })
            .collect()
    }

    pub(crate) fn first_calendar_day(&self, book: Option<u64>, zone: Zone) -> Option<Date> {
        let start = self
            .data
            .visits
            .iter()
            .filter(|visit| book.is_none_or(|id| visit.book == id))
            .filter_map(|visit| visit.start)
            .min()?;
        zone.date_with_origin(start, self.data.options.calendar_start())
    }

    /// Calendar/timeline windows clip a visit across midnight; daily totals above
    /// intentionally use its start date like KOReader's SQL history query.
    pub(crate) fn timeline(&self, date: Date, book: Option<u64>, zone: Zone) -> Vec<&Visit> {
        let Some((start, end)) = zone.range(date, self.data.options.day_start) else {
            return Vec::new();
        };
        self.visits_in_window(book, start, end).collect()
    }

    fn visits_in_window(
        &self,
        book: Option<u64>,
        start: i64,
        end: i64,
    ) -> impl Iterator<Item = &Visit> {
        self.data.visits.iter().filter(move |v| {
            let start_millis = v.start.unwrap_or(i64::MIN).saturating_mul(1000);
            let end_millis = start_millis.saturating_add(v.duration_millis() as i64);
            book.is_none_or(|b| b == v.book)
                && v.start.is_some()
                && start_millis < end.saturating_mul(1000)
                && end_millis > start.saturating_mul(1000)
        })
    }

    pub(crate) fn day_seconds(&self, date: Date, book: Option<u64>, zone: Zone) -> u64 {
        let Some((start, end)) = zone.range(date, self.data.options.day_start) else {
            return 0;
        };
        self.visits_in_window(book, start, end)
            .map(|visit| {
                let start_millis = visit.start.unwrap().saturating_mul(1000);
                let end_millis = start_millis.saturating_add(visit.duration_millis() as i64);
                (end_millis.min(end.saturating_mul(1000))
                    - start_millis.max(start.saturating_mul(1000)))
                .max(0) as u64
            })
            .sum::<u64>()
            / 1000
    }
    /// Hourly bins are relative to the timeline origin, e.g. 04:20–05:20 is bin zero.
    pub(crate) fn hourly(&self, date: Date, book: Option<u64>, zone: Zone) -> [u32; 24] {
        let mut bins = [0u64; 24];
        let calendar = zone.calendar();
        let Some((start, end)) = calendar.range(date, self.data.options.day_start) else {
            return [0; 24];
        };
        for v in self.visits_in_window(book, start, end) {
            let visit_start = v.start.unwrap().saturating_mul(1000);
            let lower = visit_start.max(start.saturating_mul(1000));
            let upper = visit_start
                .saturating_add(v.duration_millis() as i64)
                .min(end.saturating_mul(1000));
            add_hourly_time_millis(
                &calendar,
                &mut bins,
                self.data.options.day_start,
                lower,
                upper,
            );
        }
        bins.map(|millis| (millis / 1000).min(u64::from(u32::MAX)) as u32)
    }
}

fn projected_active_millis(active: &Active, now: Instant, minimum: u32, maximum: u32) -> u64 {
    let elapsed = active.elapsed.saturating_add(if active.running {
        now.saturating_duration_since(active.observed)
    } else {
        Duration::ZERO
    });
    let raw = elapsed.as_secs().saturating_mul(1000);
    let maximum = u64::from(maximum);
    if raw < u64::from(minimum) && raw <= maximum {
        0
    } else {
        raw.min(maximum)
    }
}

fn read_journal(path: &Path) -> io::Result<Vec<u8>> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() || meta.len() > MAX_BYTES {
        return Err(invalid());
    }
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(invalid());
    }
    Ok(bytes)
}

fn journal_lock(path: &Path) -> io::Result<fs::File> {
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path.with_extension("lock"))?;
    let info = lock.metadata()?;
    if !info.is_file() || info.nlink() != 1 {
        return Err(invalid());
    }
    lock.lock()?;
    Ok(lock)
}

fn write_journal(path: &Path, bytes: &[u8]) -> io::Result<()> {
    use ring::rand::{SecureRandom, SystemRandom};

    let random = SystemRandom::new();
    for _ in 0..4 {
        let mut nonce = [0; 16];
        random
            .fill(&mut nonce)
            .map_err(|_| io::Error::other("Could not reserve a journal file"))?;
        let temp = path.with_file_name(format!(
            ".reading-history-{:032x}.tmp",
            u128::from_ne_bytes(nonce)
        ));
        let mut file = match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&temp)
        {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        };
        let node = file.metadata()?;
        let owns_path = || {
            fs::symlink_metadata(&temp).is_ok_and(|info| {
                info.is_file() && info.dev() == node.dev() && info.ino() == node.ino()
            })
        };
        let result = (|| {
            file.write_all(bytes)?;
            file.sync_all()?;
            if !owns_path() {
                return Err(io::Error::other("The temporary journal changed"));
            }
            fs::rename(&temp, path)
        })();
        if result.is_err() && owns_path() {
            let _ = fs::remove_file(&temp);
        }
        return result;
    }
    Err(io::Error::other("Could not reserve a unique journal file"))
}
fn add_hourly_time_millis(
    calendar: &date::Calendar,
    bins: &mut [u64; 24],
    origin: u16,
    mut at: i64,
    end: i64,
) {
    while at < end {
        let seconds = at.div_euclid(1000);
        let subsecond = at.rem_euclid(1000);
        let Some((h, m, s)) = calendar.clock(seconds) else {
            break;
        };
        let clock = i64::from(h * 3600 + m * 60 + s);
        let shifted = (clock - i64::from(origin) * 60).rem_euclid(86400);
        let bin = (shifted / 3600) as usize;
        // Stop at civil hour changes as well as the shifted hour boundary.
        let step_seconds = (3600 - shifted % 3600).min(3600 - clock % 3600).max(1);
        let boundary_millis = step_seconds * 1000 - subsecond;
        let step = boundary_millis.min(end - at);
        bins[bin] = bins[bin].saturating_add(step as u64);
        at += step;
    }
}
fn valid_wall(time: i64) -> bool {
    (946_684_800..=253_402_214_400).contains(&time)
}
fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "Reading history exceeds the supported format or limits",
    )
}
#[cfg(test)]
mod tests;
