//! Background snapshots for exact screen pagination of bounded reflowable books.
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use primitive_app::with_storage;

use super::{
    CustomTarget, FileStamp, Generation, HeadingPages, PageSample, ScreenPageSources, ScreenPages,
    checked_prefix, custom_pages, heading_pages, same_spine,
};
use crate::epub::{Book, Chapter};
use crate::session::{Reading, hidden_flows::Resolved};
use crate::{Engine, Probe, Result, Settings, user_hyphenation, user_styles};

const FIRST_FRAME_DELAY: Duration = Duration::from_millis(380);
const TYPOGRAPHY_DELAY: Duration = Duration::from_secs(3);
const POLL_INTERVAL: Duration = Duration::from_millis(150);
const CHAPTER_YIELD: Duration = Duration::from_millis(20);
const STORAGE_CHUNK: usize = 128 * 1024;
pub(crate) const ARCHIVE_LIMIT: u64 = 8 * 1024 * 1024;
pub(super) const FONT_LIMIT: u64 = 16 * 1024 * 1024;
pub(super) const FONT_COUNT_LIMIT: usize = 64;
const SPINE_LIMIT: usize = 192;
const CHAPTER_BYTES_LIMIT: u64 = crate::long_chapter_plan::MAX_CHAPTER_BYTES as u64;
pub(super) const FIRMWARE_FONTS: &str = "/usr/java/lib/fonts";

#[derive(Default)]
pub(crate) struct Worker {
    waiting: Option<Waiting>,
    pending: Option<Pending>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Intent {
    Visible,
    Typography,
}

struct Waiting {
    layout: ScreenPages,
    intent: Intent,
    after: Instant,
}

impl Waiting {
    fn matches(&self, reading: &Reading, intent: Intent) -> bool {
        Rc::ptr_eq(&self.layout.0, &reading.config.screen_pages.0) && self.intent == intent
    }
}

struct ChapterSample {
    index: usize,
    pagination: PageSample,
    headings: HeadingPages,
    custom_pages: Vec<(usize, usize)>,
    flow_pages: Option<crate::library::hidden_flows::PageFlows>,
}

struct Pending {
    cancelled: Arc<AtomicBool>,
    generation: Rc<()>,
    poll_at: Instant,
    thread: JoinHandle<Result<Vec<ChapterSample>>>,
}

impl Worker {
    /// True while whole-book page numbers are being counted in the
    /// background (KOReader's background re-rendering icon).
    pub(crate) fn is_running(&self) -> bool {
        self.pending.is_some()
    }

    pub(crate) fn cancel(&mut self) {
        self.waiting = None;
        if let Some(pending) = &self.pending {
            pending.cancelled.store(true, Ordering::Relaxed);
        }
    }

    pub(crate) fn deadline(&self, request: Option<(&Reading, Intent)>) -> Option<Instant> {
        if let Some(pending) = &self.pending {
            return Some(pending.poll_at);
        }
        let (reading, intent) = request?;
        wants_background(reading).then(|| {
            self.waiting
                .as_ref()
                .filter(|waiting| waiting.matches(reading, intent))
                .map_or_else(Instant::now, |waiting| waiting.after)
        })
    }

    /// True once page numbers available on the current screen have changed.
    pub(crate) fn tick(&mut self, now: Instant, request: Option<(&Reading, Intent)>) -> bool {
        let reading = request.map(|(reading, _)| reading);
        if let Some(pending) = &mut self.pending {
            let current =
                reading.is_some_and(|reading| current_generation(reading, &pending.generation));
            if !current {
                pending.cancelled.store(true, Ordering::Relaxed);
            }
            if !pending.thread.is_finished() {
                if now >= pending.poll_at {
                    pending.poll_at = now + POLL_INTERVAL;
                }
                return false;
            }
            let pending = self.pending.take().unwrap();
            let result = pending
                .thread
                .join()
                .ok()
                .and_then(|received| received.ok());
            if pending.cancelled.load(Ordering::Relaxed) || !current {
                return false;
            }
            return reading
                .is_some_and(|reading| accept_result(reading, &pending.generation, result));
        }

        let Some((reading, intent)) = request.filter(|(reading, _)| wants_background(reading))
        else {
            self.waiting = None;
            return false;
        };
        if self
            .waiting
            .as_ref()
            .is_none_or(|waiting| !waiting.matches(reading, intent))
        {
            self.waiting = Some(Waiting {
                layout: reading.config.screen_pages.clone(),
                intent,
                after: now
                    + match intent {
                        Intent::Visible => FIRST_FRAME_DELAY,
                        Intent::Typography => TYPOGRAPHY_DELAY,
                    },
            });
        }
        if now < self.waiting.as_ref().unwrap().after {
            return false;
        }
        self.waiting = None;

        let mut slot = reading.config.screen_pages.0.borrow_mut();
        let probe = &reading.probe;
        let config = &reading.config;
        let Some(sources) = &probe.screen_page_sources else {
            return false;
        };
        if slot
            .as_ref()
            .is_none_or(|generation| !generation.matches(config, probe))
        {
            *slot = Some(Generation::new(
                config,
                probe,
                sources,
                reading.config.screen_pages.custom_targets(),
            ));
        }
        let generation = slot.as_mut().unwrap();
        let request = Request::new(reading, generation);
        let cancelled = Arc::new(AtomicBool::new(false));
        let worker_cancelled = cancelled.clone();
        let thread = thread::Builder::new()
            .name("reader-screen-pages".into())
            .spawn(move || request.run(&worker_cancelled));
        match thread {
            Ok(thread) => {
                self.pending = Some(Pending {
                    generation: generation.id.clone(),
                    cancelled,
                    poll_at: now + POLL_INTERVAL,
                    thread,
                });
            }
            Err(error) => {
                generation.background_rejected = true;
                eprintln!("reader screen-page worker: {error}");
            }
        }
        false
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.cancel();
    }
}

pub(crate) fn wants_background(reading: &Reading) -> bool {
    let config = &reading.config;
    let probe = &reading.probe;
    let Some(sources) = &probe.screen_page_sources else {
        return false;
    };
    let font_files = config.font_files();
    if reading.quote_marker().is_some()
        || reading.hides_nonlinear()
        || super::layout_settings(super::configured_probe_settings(
            config,
            probe.is_vertical(),
        )) != super::layout_settings(probe.settings)
        || config.engine != Engine::Parley
        || probe.chapter_count() > SPINE_LIMIT
        || sources.book.len > ARCHIVE_LIMIT
        || sources.fonts.len() != font_files.len()
        || sources.fonts.len() > FONT_COUNT_LIMIT
        || config
            .font_files()
            .iter()
            .zip(&sources.fonts)
            .filter(|(path, _)| path.parent() != Some(Path::new(FIRMWARE_FONTS)))
            .try_fold(0_u64, |size, (_, stamp)| size.checked_add(stamp.len))
            .is_none_or(|size| size > FONT_LIMIT)
    {
        return false;
    }
    config
        .screen_pages
        .0
        .borrow()
        .as_ref()
        .is_none_or(|generation| {
            !generation.matches(config, probe)
                || (!generation.rejected
                    && !generation.background_rejected
                    && generation.missing > 0)
        })
}

/// Check the layout and owner before considering a worker result. The result
/// stays out of the cache while the background task is in progress.
fn current_generation(reading: &Reading, id: &Rc<()>) -> bool {
    if reading.quote_marker().is_some() {
        return false;
    }
    let slot = reading.config.screen_pages.0.borrow();
    slot.as_ref().is_some_and(|generation| {
        Rc::ptr_eq(&generation.id, id)
            && generation.matches(&reading.config, &reading.probe)
            && generation.missing > 0
            && !generation.rejected
    })
}

fn accept_result(reading: &Reading, id: &Rc<()>, result: Option<Vec<ChapterSample>>) -> bool {
    if !current_generation(reading, id) {
        return false;
    }
    let mut slot = reading.config.screen_pages.0.borrow_mut();
    let generation = slot.as_mut().unwrap();
    let Some(result) = result else {
        generation.background_rejected = true;
        return false;
    };
    if with_storage(|| Ok(ScreenPageSources::read(&reading.config)))
        .ok()
        .flatten()
        .as_ref()
        != Some(&generation.sources)
    {
        generation.background_rejected = true;
        return false;
    }
    let active = PageSample::new(&reading.probe);
    if result.iter().any(|part| {
        let ChapterSample {
            index,
            pagination: sample,
            flow_pages,
            ..
        } = part;
        sample.count == 0
            || generation.flow_indexed != flow_pages.is_some()
            || generation
                .samples
                .get(*index)
                .is_none_or(|prior| prior.is_some_and(|prior| prior != *sample))
            || (*index == reading.chapter && *sample != active)
            || (*index == reading.chapter && *flow_pages != reading.probe.flow_pages)
    }) {
        generation.background_rejected = true;
        return false;
    }
    let mut completed = generation.samples.clone();
    let mut completed_flows = generation.flow_pages.clone();
    for part in &result {
        completed[part.index] = Some(part.pagination);
        completed_flows[part.index] = part.flow_pages.clone();
    }
    let Some(prefix) = checked_prefix(&completed) else {
        generation.background_rejected = true;
        return false;
    };
    generation.samples = completed;
    generation.flow_pages = completed_flows;
    for part in result {
        generation.heading_pages[part.index] = Some(part.headings);
        generation.custom_pages[part.index] = Some(part.custom_pages);
    }
    generation.missing = 0;
    generation.prefix = Some(prefix);
    reading.config.screen_pages.complete_typography();
    true
}

struct Request {
    book: PathBuf,
    publication: u64,
    spine: Vec<Chapter>,
    settings: Settings,
    facing_settings: Option<Settings>,
    fonts: Vec<PathBuf>,
    font_files: Vec<PathBuf>,
    font_roles: crate::FontRoles,
    sources: ScreenPageSources,
    styles: user_styles::Snapshot,
    hyphenation: user_hyphenation::Rules,
    hide_nonlinear: bool,
    custom_targets: Vec<CustomTarget>,
    flow_layouts: Option<Resolved>,
    witness_flow_pages: Option<crate::library::hidden_flows::PageFlows>,
    chapters: Vec<usize>,
    witness: (usize, PageSample),
}

impl Request {
    fn new(reading: &Reading, generation: &Generation) -> Self {
        let witness = (reading.chapter, PageSample::new(&reading.probe));
        let settings = super::configured_layout_settings(&reading.config);
        Self {
            book: generation.book.clone(),
            publication: generation.publication,
            spine: generation.spine.clone(),
            settings,
            facing_settings: super::configured_facing_settings(&reading.config, settings),
            fonts: generation.fonts.clone(),
            font_files: reading.config.font_files(),
            font_roles: reading.config.font_roles.clone(),
            sources: generation.sources.clone(),
            styles: generation.styles.clone(),
            hyphenation: (*generation.hyphenation).clone(),
            hide_nonlinear: generation.hide_nonlinear,
            custom_targets: generation.custom_targets.clone(),
            flow_layouts: reading
                .uses_page_flows()
                .then(|| reading.custom_flows.clone()),
            witness_flow_pages: reading.probe.flow_pages.clone(),
            chapters: generation
                .samples
                .iter()
                .enumerate()
                .filter_map(|(index, sample)| {
                    (sample.is_none() || index == witness.0).then_some(index)
                })
                .collect(),
            witness,
        }
    }

    fn run(self, cancelled: &AtomicBool) -> Result<Vec<ChapterSample>> {
        let archive: Arc<[u8]> = read_snapshot(&self.book, &self.sources.book, cancelled)?.into();
        let mut result = Vec::with_capacity(self.chapters.len());
        let mut book = Book::open_snapshot_for_path(&self.book, Arc::clone(&archive))?;
        if book.revision() != self.publication
            || !book.supports_screen_page_count()
            || !same_spine(&self.spine, &book.chapters)
        {
            return Err("The book edition or topic order changed during indexing".into());
        }
        let chapter_sizes: Vec<_> = (0..book.chapters.len())
            .map(|index| book.chapter_member_size(index))
            .collect();
        if chapter_sizes
            .iter()
            .flatten()
            .any(|&size| size > CHAPTER_BYTES_LIMIT)
        {
            return Err("A reading section exceeds the background pagination limit".into());
        }
        let long_chapter_layout = book.is_reflowable_epub()
            && self.facing_settings.is_none()
            && self.flow_layouts.is_none();
        let needs_long_chapter_snapshot = !self.hide_nonlinear
            && !self.settings.embedded_fonts
            && !self.settings.in_page_footnotes
            && self.styles.supports_windowed_simple_chapter()
            && long_chapter_layout
            && chapter_sizes
                .iter()
                .flatten()
                .any(|&size| size > crate::parley_layout::MAX_TEXT_BYTES as u64)
            && self.font_files.len() <= crate::long_chapter_plan::index::MAX_FONT_SNAPSHOT_FILES;
        let long_chapter_font_bytes = if needs_long_chapter_snapshot {
            Some(
                crate::long_chapter_plan::font_snapshot::FontSnapshots::capture(
                    &self.font_files,
                    cancelled,
                )
                .map_err(|error| error.to_string())?
                .bytes(),
            )
        } else {
            None
        };
        let fonts = crate::font_context_with_roles_data(
            &self.fonts,
            Path::new(FIRMWARE_FONTS),
            &self.font_roles,
            |path| {
                let index = self
                    .font_files
                    .iter()
                    .position(|font| font == path)
                    .ok_or("The reading font changed during indexing")?;
                let bytes = match long_chapter_font_bytes
                    .as_ref()
                    .and_then(|bytes| bytes.get(index))
                {
                    Some(bytes) => Arc::clone(bytes),
                    None => Arc::new(read_snapshot(path, &self.sources.fonts[index], cancelled)?),
                };
                Ok(parley::fontique::Blob::new(bytes))
            },
        )?;
        let math_font_source =
            if let Some((path, face_index)) = self.font_roles.math_font_selection() {
                let index = self
                    .font_files
                    .iter()
                    .position(|font| font == &path)
                    .ok_or("The math font changed during indexing")?;
                let bytes: Arc<[u8]> =
                    read_snapshot(&path, &self.sources.fonts[index], cancelled)?.into();
                Some(crate::mathml::MathFontSource::Snapshot { bytes, face_index })
            } else {
                None
            };
        self.verify_sources(cancelled)?;
        let mut opened = Some(book);
        let check = || Ok(check_cancelled(cancelled)?);
        // Check the visible chapter first. This also guards against an ostensibly
        // equivalent worker font context making different page breaks.
        let indices = std::iter::once(self.witness.0).chain(
            self.chapters
                .iter()
                .copied()
                .filter(|index| *index != self.witness.0),
        );
        for index in indices {
            check()?;
            let long_chapter_inputs = if chapter_sizes
                .get(index)
                .copied()
                .flatten()
                .is_some_and(|size| size > crate::parley_layout::MAX_TEXT_BYTES as u64)
            {
                long_chapter_font_bytes.as_ref().map(|font_bytes| {
                    crate::long_chapter_plan::SnapshotInputs {
                        book_bytes: Arc::clone(&archive),
                        font_bytes: font_bytes.clone(),
                    }
                })
            } else {
                None
            };
            let narrow = self.facing_settings.is_some();
            let settings = self.facing_settings.unwrap_or(self.settings);
            let probe = match Probe::layout_opened_book_cancellable_with_snapshots_and_math_font(
                &mut opened,
                Engine::Parley,
                settings,
                index,
                None,
                &self.hyphenation,
                &self.styles,
                || Ok(fonts.clone()),
                true,
                &check,
                cancelled,
                long_chapter_inputs,
                math_font_source.clone(),
            ) {
                Ok(probe) if !narrow || !probe.requests_vertical => Ok(probe),
                Err(error) if !narrow => Err(error),
                _ => {
                    check()?;
                    if opened.is_none() {
                        opened = Some(Book::open_snapshot_for_path(
                            &self.book,
                            Arc::clone(&archive),
                        )?);
                    }
                    Probe::layout_opened_book_cancellable_with_math_font(
                        &mut opened,
                        Engine::Parley,
                        self.settings,
                        index,
                        None,
                        &self.hyphenation,
                        &self.styles,
                        || Ok(fonts.clone()),
                        true,
                        &check,
                        math_font_source.clone(),
                    )
                }
            }?;
            let sample = PageSample::new(&probe);
            if index == self.witness.0 && sample != self.witness.1 {
                return Err("The visible chapter's page count changed during indexing".into());
            }
            let flow_pages = self
                .flow_layouts
                .as_ref()
                .map(|flows| flows.map(index, sample.count));
            if index == self.witness.0 && flow_pages != self.witness_flow_pages {
                return Err("The visible chapter's flow map changed during indexing".into());
            }
            result.push(ChapterSample {
                index,
                pagination: sample,
                headings: heading_pages(&probe),
                custom_pages: custom_pages(&probe, &self.custom_targets, index),
                flow_pages,
            });
            drop(probe);
            thread::park_timeout(CHAPTER_YIELD);
        }
        self.verify_sources(cancelled)?;
        Ok(result)
    }

    fn verify_sources(&self, cancelled: &AtomicBool) -> io::Result<()> {
        check_cancelled(cancelled)?;
        with_storage(|| {
            check_cancelled(cancelled)?;
            (ScreenPageSources::read_paths(&self.book, &self.font_files).as_ref()
                == Some(&self.sources))
            .then_some(())
            .ok_or_else(changed_file)
        })
    }
}

fn changed_file() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "A book or reading font changed during indexing",
    )
}

pub(crate) fn check_cancelled(cancelled: &AtomicBool) -> io::Result<()> {
    if cancelled.load(Ordering::Relaxed) {
        Err(io::Error::new(
            io::ErrorKind::Interrupted,
            "Screen-page counting cancelled",
        ))
    } else {
        Ok(())
    }
}

/// A read lease never keeps a file handle across chunks, storage export, or layout.
pub(crate) fn read_snapshot(
    path: &Path,
    stamp: &FileStamp,
    cancelled: &AtomicBool,
) -> io::Result<Vec<u8>> {
    check_cancelled(cancelled)?;
    let mut bytes = vec![0; stamp.len as usize];
    for (index, chunk) in bytes.chunks_mut(STORAGE_CHUNK).enumerate() {
        check_cancelled(cancelled)?;
        with_storage(|| {
            check_cancelled(cancelled)?;
            let mut file = File::open(path)?;
            if FileStamp::from_metadata(&file.metadata()?).as_ref() != Some(stamp) {
                return Err(changed_file());
            }
            file.seek(SeekFrom::Start((index * STORAGE_CHUNK) as u64))?;
            file.read_exact(chunk)?;
            if FileStamp::from_metadata(&file.metadata()?).as_ref() != Some(stamp) {
                return Err(changed_file());
            }
            Ok(())
        })?;
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use primitive_app::App;
    use std::io::Write as _;

    #[test]
    fn screen_pages_background_snapshot_matches_normal_publisher_layouts() {
        for fixture in ["publisher-faces.epub", "field-notes-epub3.epub"] {
            let reading = Reading::open(super::super::tests::config(fixture)).unwrap();
            let slot = reading.config.screen_pages.0.borrow();
            let request = Request::new(&reading, slot.as_ref().unwrap());
            drop(slot);
            let counts = request.run(&AtomicBool::new(false)).unwrap();
            assert_eq!(counts.len(), reading.probe.chapter_count());
            for ChapterSample {
                index,
                pagination: sample,
                headings,
                ..
            } in counts
            {
                let loaded = reading.config.chapter(index).unwrap();
                assert!(
                    sample == PageSample::new(&loaded),
                    "{fixture} chapter {index}"
                );
                assert_eq!(
                    headings,
                    heading_pages(&loaded),
                    "{fixture} outline positions"
                );
            }
        }
    }

    #[test]
    fn background_screen_page_index_reproduces_vertical_spine_items() {
        let mut reading =
            Reading::open(super::super::tests::config("vertical-chapters.epub")).unwrap();
        reading.jump(1, None).unwrap();
        assert!(reading.probe.is_vertical());
        assert!(wants_background(&reading));

        let slot = reading.config.screen_pages.0.borrow();
        let mut combined = slot.as_ref().unwrap().samples.clone();
        let request = Request::new(&reading, slot.as_ref().unwrap());
        drop(slot);
        let counts = request.run(&AtomicBool::new(false)).unwrap();

        assert_eq!(combined.len(), reading.probe.chapter_count());
        for ChapterSample {
            index, pagination, ..
        } in counts
        {
            let loaded = reading.config.chapter(index).unwrap();
            assert_eq!(
                pagination,
                PageSample::new(&loaded),
                "vertical spine item {index}"
            );
            combined[index] = Some(pagination);
        }
        for (index, pagination) in combined.into_iter().enumerate() {
            let loaded = reading.config.chapter(index).unwrap();
            assert_eq!(
                pagination,
                Some(PageSample::new(&loaded)),
                "combined vertical spine item {index}"
            );
        }
    }

    #[test]
    fn scroll_page_index_uses_the_foreground_footnote_policy() {
        let mut config = super::super::tests::config("field-notes-epub3.epub");
        config.scroll = true;
        config.settings.in_page_footnotes = true;
        let reading = Reading::open(config).unwrap();
        assert!(!reading.probe.settings.in_page_footnotes);
        assert!(wants_background(&reading));

        let slot = reading.config.screen_pages.0.borrow();
        let request = Request::new(&reading, slot.as_ref().unwrap());
        drop(slot);
        let counts = request.run(&AtomicBool::new(false)).unwrap();

        assert_eq!(counts.len(), reading.probe.chapter_count());
        for ChapterSample {
            index, pagination, ..
        } in counts
        {
            let loaded = reading.config.chapter(index).unwrap();
            assert_eq!(
                pagination,
                PageSample::new(&loaded),
                "scroll chapter {index}"
            );
        }
    }

    #[test]
    fn facing_page_index_reuses_the_foreground_leaf_geometry() {
        let mut config = super::super::tests::config("field-notes-epub3.epub");
        config.facing_pages = true;
        let reading = Reading::open(config).unwrap();
        assert!(reading.uses_facing_pages());
        assert!(reading.can_index_document_screen_pages());
        assert!(wants_background(&reading));

        let slot = reading.config.screen_pages.0.borrow();
        let request = Request::new(&reading, slot.as_ref().unwrap());
        drop(slot);
        let counts = request.run(&AtomicBool::new(false)).unwrap();

        assert_eq!(counts.len(), reading.probe.chapter_count());
        for ChapterSample {
            index, pagination, ..
        } in counts
        {
            let loaded = reading.config.chapter(index).unwrap();
            assert_eq!(
                pagination,
                PageSample::new(&loaded),
                "facing leaf count for chapter {index}"
            );
        }
    }

    #[test]
    fn facing_index_falls_back_to_full_width_for_vertical_chapters() {
        let mut config = super::super::tests::config("vertical-chapters.epub");
        config.facing_pages = true;
        let mut reading = Reading::open(config).unwrap();
        // The fixture's first spine item is horizontal; its second is vertical.
        reading.jump(1, None).unwrap();
        assert!(reading.probe.is_vertical());
        assert!(!reading.uses_facing_pages());
        assert!(wants_background(&reading));

        let slot = reading.config.screen_pages.0.borrow();
        // Chapters already laid out in the foreground are sampled already, so the
        // background request counts only the rest; combine them as the app does.
        let mut combined = slot.as_ref().unwrap().samples.clone();
        let request = Request::new(&reading, slot.as_ref().unwrap());
        drop(slot);
        let counts = request.run(&AtomicBool::new(false)).unwrap();

        assert_eq!(combined.len(), reading.probe.chapter_count());
        for ChapterSample {
            index, pagination, ..
        } in counts
        {
            let loaded = reading.config.chapter(index).unwrap();
            assert_eq!(
                pagination,
                PageSample::new(&loaded),
                "vertical fallback count for chapter {index}"
            );
            combined[index] = Some(pagination);
        }
        for (index, pagination) in combined.into_iter().enumerate() {
            let loaded = reading.config.chapter(index).unwrap();
            assert_eq!(
                pagination,
                Some(PageSample::new(&loaded)),
                "combined vertical fallback count for chapter {index}"
            );
        }
    }

    #[test]
    fn hidden_flow_index_accumulates_flow_pages_across_the_spine() {
        use crate::library::hidden_flows::{FlowPoint, HiddenFlows};

        let mut reading =
            Reading::open(super::super::tests::config("field-notes-epub3.epub")).unwrap();
        assert!(reading.probe.chapter_count() > 1);
        assert!(reading.probe.page_count() > 1);
        let mut flows = HiddenFlows::default();
        flows.enabled = true;
        flows
            .insert(FlowPoint {
                position: crate::library::ReadingPosition {
                    chapter: 0,
                    page: 1,
                    anchor: reading.probe.page_anchor(1),
                },
                hidden: true,
            })
            .unwrap();
        reading.set_hidden_flows(flows).unwrap();
        reading.request_screen_page_navigation();
        reading.jump(1, Some("door")).unwrap();
        assert_eq!(reading.chapter, 1);
        assert_eq!(reading.custom_flow_map().unwrap().flow(reading.page), 1);

        let generation = Generation::new(
            &reading.config,
            &reading.probe,
            reading.probe.screen_page_sources.as_ref().unwrap(),
            Vec::new(),
        );
        let id = generation.id.clone();
        *reading.config.screen_pages.0.borrow_mut() = Some(generation);
        assert!(wants_background(&reading));
        let request = Request::new(
            &reading,
            reading.config.screen_pages.0.borrow().as_ref().unwrap(),
        );
        let result = request.run(&AtomicBool::new(false)).unwrap();
        assert_eq!(result.len(), reading.probe.chapter_count());
        for part in &result {
            let expected = reading.custom_flows.map(part.index, part.pagination.count);
            assert_eq!(part.flow_pages.as_ref(), Some(&expected));
        }
        assert!(accept_result(&reading, &id, Some(result)));

        let (current, total, flow) = reading.whole_book_flow_position().unwrap();
        assert_eq!(flow, 1);
        let local_flow_pages = reading
            .probe
            .flow_pages
            .as_ref()
            .unwrap()
            .count_in(1, 0..reading.probe.page_count());
        assert_eq!(current, local_flow_pages + 1);
        assert!(
            total > local_flow_pages,
            "whole-book flow pagination includes visible pages from the prior spine item"
        );
        let (markers, marker_total) = reading.whole_book_flow_marker_ordinals(flow).unwrap();
        assert_eq!(marker_total, total);
        assert_eq!(markers.first(), Some(&1));
        assert!(markers.windows(2).all(|pair| pair[0] < pair[1]));
    }

    #[test]
    fn screen_pages_background_indexes_bounded_chm_topics() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("reader-pagination-chm-{unique}.chm"));
        let bytes = crate::chm::tests::multi_topic_fixture_bytes();
        let mut file = File::options()
            .create_new(true)
            .write(true)
            .open(&path)
            .unwrap();
        file.write_all(&bytes).unwrap();
        drop(file);

        let mut config = super::super::tests::config("publisher-faces.epub");
        config.book = path.clone();
        let reading = Reading::open(config).unwrap();
        assert!(wants_background(&reading));
        assert_eq!(reading.probe.chapter_count(), 2);

        let slot = reading.config.screen_pages.0.borrow();
        let request = Request::new(&reading, slot.as_ref().unwrap());
        drop(slot);
        let counts = request.run(&AtomicBool::new(false)).unwrap();

        assert_eq!(counts.len(), 2);
        for ChapterSample {
            index,
            pagination,
            headings,
            ..
        } in counts
        {
            let loaded = reading.config.chapter(index).unwrap();
            assert_eq!(pagination, PageSample::new(&loaded), "CHM topic {index}");
            assert_eq!(headings, heading_pages(&loaded), "CHM topic {index}");
        }
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn screen_pages_worker_installs_the_completed_chm_topic_index() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("reader-pagination-worker-{unique}.chm"));
        std::fs::write(&path, crate::chm::tests::multi_topic_fixture_bytes()).unwrap();
        let mut config = super::super::tests::config("publisher-faces.epub");
        config.book = path.clone();
        let reading = Reading::open(config).unwrap();
        let mut worker = Worker::default();
        let now = Instant::now();

        assert!(!worker.tick(now, Some((&reading, Intent::Visible))));
        assert_eq!(
            worker.deadline(Some((&reading, Intent::Visible))),
            Some(now + FIRST_FRAME_DELAY)
        );
        assert!(!worker.tick(now + FIRST_FRAME_DELAY, Some((&reading, Intent::Visible))));
        assert!(worker.pending.is_some());

        let stop = Instant::now() + Duration::from_secs(4);
        while worker.pending.is_some() {
            assert!(Instant::now() < stop);
            worker.tick(Instant::now(), Some((&reading, Intent::Visible)));
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(reading.whole_book_screen_pages(), Some((1, 2)));

        drop(worker);
        drop(reading);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn screen_pages_background_replays_font_role_sources_and_effective_settings() {
        let mut config = super::super::tests::config("many-chapters.epub");
        let role_font = crate::test_fixture("fonts/NotoSans-Regular.ttf");
        config.font_roles =
            crate::FontRoles::new(vec![(parley::GenericFamily::Monospace, role_font.clone())])
                .with_size_adjustments(true, 83);
        let reading = Reading::open(config).unwrap();
        assert!(wants_background(&reading));

        let slot = reading.config.screen_pages.0.borrow();
        let generation = slot.as_ref().unwrap();
        assert_eq!(generation.font_roles, reading.config.font_roles);
        let request = Request::new(&reading, generation);
        drop(slot);
        assert!(request.settings.font_size_adjustments.adjust_fallback_sizes);
        assert_eq!(
            request
                .settings
                .font_size_adjustments
                .monospace_scaling_percent,
            83
        );
        assert!(request.font_files.contains(&role_font));

        let counts = request.run(&AtomicBool::new(false)).unwrap();
        assert_eq!(counts.len(), reading.probe.chapter_count());
        for ChapterSample {
            index, pagination, ..
        } in counts
        {
            let foreground = reading.config.chapter(index).unwrap();
            assert_eq!(pagination, PageSample::new(&foreground), "chapter {index}");
        }
    }

    #[test]
    fn screen_pages_background_discards_stale_work_on_visibility_reflow_and_usb() {
        let mut reading = Reading::open(super::super::tests::config("many-chapters.epub")).unwrap();
        let mut worker = Worker::default();
        let now = Instant::now();
        let begin = |worker: &mut Worker, reading: &Reading| {
            assert!(!worker.tick(now, Some((reading, Intent::Visible))));
            assert!(!worker.tick(now + FIRST_FRAME_DELAY, Some((reading, Intent::Visible))));
            assert!(worker.pending.is_some());
        };
        let drain = |worker: &mut Worker, reading: Option<&Reading>| {
            let timeout = Instant::now() + Duration::from_secs(4);
            while worker.pending.is_some() {
                assert!(Instant::now() < timeout);
                assert!(!worker.tick(
                    Instant::now(),
                    reading.map(|reading| (reading, Intent::Visible))
                ));
                thread::sleep(Duration::from_millis(5));
            }
        };

        begin(&mut worker, &reading);
        reading
            .reflow(Settings {
                font_gamma_index: 24,
                ..reading.config.settings
            })
            .unwrap();
        assert!(current_generation(
            &reading,
            &worker.pending.as_ref().unwrap().generation
        ));
        worker.cancel();
        drain(&mut worker, None);
        assert_eq!(reading.whole_book_screen_pages(), None);

        begin(&mut worker, &reading);
        reading
            .reflow(Settings {
                height: reading.config.settings.height - 48,
                ..reading.config.settings
            })
            .unwrap();
        drain(&mut worker, Some(&reading));
        assert_eq!(reading.whole_book_screen_pages(), None);

        begin(&mut worker, &reading);
        reading.storage_returned().unwrap();
        drain(&mut worker, Some(&reading));
        assert_eq!(reading.whole_book_screen_pages(), None);

        let placeholder = Reading::open(super::super::tests::config("many-chapters.epub")).unwrap();
        begin(&mut worker, &placeholder);
        drain(&mut worker, Some(&reading));
        assert_eq!(placeholder.whole_book_screen_pages(), None);
    }

    #[test]
    fn screen_pages_background_rejects_changed_and_cancelled_snapshot_reads() {
        let path = std::env::temp_dir().join(format!(
            "reader-pagination-snapshot-{}.epub",
            std::process::id()
        ));
        let source = vec![b'a'; STORAGE_CHUNK + 1];
        std::fs::write(&path, &source).unwrap();
        let stamp = FileStamp::read(&path).unwrap();
        let cancelled = AtomicBool::new(false);
        assert_eq!(read_snapshot(&path, &stamp, &cancelled).unwrap(), source);
        cancelled.store(true, Ordering::Relaxed);
        assert_eq!(
            read_snapshot(&path, &stamp, &cancelled).unwrap_err().kind(),
            io::ErrorKind::Interrupted
        );
        cancelled.store(false, Ordering::Relaxed);
        std::fs::write(&path, b"Different content").unwrap();
        let result = read_snapshot(&path, &stamp, &cancelled);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::InvalidData);
    }
}
