use std::io;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[cfg(test)]
mod css_flow_tests;
mod hidden_flows;
pub(crate) mod page_overlap;
pub(crate) mod quote_prefixes;
pub(crate) mod screen_pages;
mod spine_flow;
#[cfg(test)]
mod viewport_tests;

use crate::epub::{Book, Destination};
use crate::selection::{AdjacentWord, HighlightRect, TextSelection};
use crate::{Anchor, Engine, Probe, Result, Settings};
use primitive_app::{App, Change, HEIGHT, WIDTH, with_storage};
use primitive_ui::{CAPTION, Canvas, GrayImage, HAIRLINE, Input, Rect, TextStyle};

const FOOTER_HEIGHT: u32 = 74;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ReadingViewport {
    width: u32,
    height: u32,
}

impl ReadingViewport {
    pub(crate) const PORTRAIT: Self = Self {
        width: WIDTH,
        height: HEIGHT,
    };
    #[allow(dead_code)] // The app runtime opts in after the full viewport handshake is available.
    pub(crate) const LANDSCAPE: Self = Self {
        width: HEIGHT,
        height: WIDTH,
    };

    pub(crate) const fn dimensions(self) -> (u32, u32) {
        (self.width, self.height)
    }

    pub(crate) const fn page_height(self) -> u32 {
        self.height - FOOTER_HEIGHT
    }

    pub(crate) const fn document_height(self, overlap_footer: bool) -> u32 {
        if overlap_footer {
            self.height
        } else {
            self.page_height()
        }
    }

    pub(crate) const fn show_status(self) -> Rect {
        Rect::new(8, self.page_height() as i32 + 5, 148, 60)
    }

    pub(crate) const fn bottom_right(self, portrait: Rect) -> Rect {
        Rect::new(
            portrait.x + self.width as i32 - WIDTH as i32,
            portrait.y + self.height as i32 - HEIGHT as i32,
            portrait.w,
            portrait.h,
        )
    }

    pub(crate) const fn done(self) -> Rect {
        Rect::new(
            self.width as i32 - 154,
            self.page_height() as i32 + 5,
            148,
            60,
        )
    }

    pub(crate) fn caption(self, width: i32, font_size: i32) -> Rect {
        let caption_region = FOOTER_HEIGHT as i32 - 14;
        let height = font_size.saturating_add(20).clamp(30, caption_region);
        let top = self.page_height() as i32 + (caption_region - height) / 2;
        Rect::new(38, top, width, height)
    }
}

pub(crate) const PAGE_HEIGHT: u32 = ReadingViewport::PORTRAIT.page_height();
pub(crate) const SHOW_STATUS: Rect = ReadingViewport::PORTRAIT.show_status();
pub(crate) const DONE: Rect = ReadingViewport::PORTRAIT.done();
const FACING_GUTTER: u32 = 32;
const PREFETCH_DELAY: Duration = Duration::from_millis(480);
const MAX_EMPTY_SPINE_ITEMS: usize = 32;
// Give a partial E Ink update time to settle before submitting another.
pub(crate) const PAGE_REFRESH_GAP: Duration = Duration::from_millis(450);

pub(crate) fn footer_caption_rect(width: i32, font_size: i32) -> Rect {
    ReadingViewport::PORTRAIT.caption(width, font_size)
}

pub(crate) struct PagePaint {
    pub reading_guides: Option<crate::app::reading_guides::Lines>,
    pub selection_color: Option<crate::highlight_style::HighlightColor>,
    pub highlight_appearance: crate::highlight_style::Appearance,
    pub note_marker: crate::highlight_style::NoteMarker,
    pub visible: Range<u32>,
    pub passive_cover: Option<Rect>,
    // The status strip clips the bitmap without covering the regular footer.
    pub header_height: u32,
    /// Temporary screen-space translation for Find. Keep document geometry unchanged.
    pub find_offset: i32,
    pub inverted: bool,
    /// The page has a bookmark: its top-right corner gets KOReader's dog-ear in the page raster.
    pub bookmarked: bool,
    /// The larger of the top and right page margins in reflowable text, which sizes the dog-ear.
    pub dogear_margin: Option<u32>,
    /// KOReader's top-left state icon (page or bookmark flipping), painted into the page raster.
    pub corner_icon: Option<crate::app::corner_icon::CornerIcon>,
}

impl PagePaint {
    pub fn full(inverted: bool) -> Self {
        Self {
            reading_guides: None,
            selection_color: None,
            highlight_appearance: Default::default(),
            note_marker: Default::default(),
            visible: 0..PAGE_HEIGHT,
            passive_cover: None,
            header_height: 0,
            find_offset: 0,
            inverted,
            bookmarked: false,
            dogear_margin: None,
            corner_icon: None,
        }
    }

    pub(crate) fn apply(self, mut page: GrayImage) -> (Rect, GrayImage) {
        let Self {
            visible,
            header_height,
            inverted,
            reading_guides,
            ..
        } = self;
        let source = |y: u32| y.saturating_add_signed(-self.find_offset).min(page.height);
        let end = source(visible.end);
        let visible = source(visible.start.max(header_height)).min(end)..end;
        if let Some(guides) = reading_guides {
            guides.paint(&mut page, &visible);
        }
        if visible != (0..page.height) {
            let stride = page.width as usize;
            let rows = visible.start as usize * stride..visible.end as usize * stride;
            let length = rows.len();
            page.pixels.copy_within(rows, 0);
            page.pixels.truncate(length);
            page.height = visible.end - visible.start;
        }
        if inverted {
            for pixel in &mut page.pixels {
                *pixel = 255 - *pixel;
            }
        }
        let rect = Rect::new(
            0,
            visible.start as i32 + self.find_offset,
            page.width as i32,
            page.height as i32,
        );
        (rect, page)
    }
}

pub(crate) struct PageTurns<T = isize> {
    pub(crate) pending: Vec<T>,
    pub(crate) next_refresh: Instant,
}

impl<T> PageTurns<T> {
    pub(crate) fn new(now: Instant) -> Self {
        Self {
            pending: Vec::new(),
            next_refresh: now + PAGE_REFRESH_GAP,
        }
    }

    pub(crate) fn deadline(&self) -> Option<Instant> {
        (!self.pending.is_empty()).then_some(self.next_refresh)
    }

    pub(crate) fn take_due(&mut self, now: Instant) -> Vec<T> {
        if now < self.next_refresh {
            return Vec::new();
        }
        std::mem::take(&mut self.pending)
    }
}

#[derive(Clone)]
enum ReadingMotion {
    Page(isize),
    Pixels(f32),
    AutoPixels(f32),
}

pub(crate) struct VisiblePart {
    pub chapter: usize,
    pub page: usize,
    pub range: Range<f32>,
    pub x: u32,
    pub y: u32,
}

#[derive(Clone)]
pub(crate) struct BookConfig {
    pub(crate) viewport: ReadingViewport,
    pub(crate) user_styles: crate::user_styles::Snapshot,
    pub(crate) user_hyphenation: std::rc::Rc<crate::user_hyphenation::Rules>,
    pub(crate) engine: Engine,
    pub(crate) book: PathBuf,
    pub(crate) fonts: Vec<PathBuf>,
    /// Font files for generic families (monospace and the others). Empty keeps the default.
    pub(crate) font_roles: crate::FontRoles,
    pub(crate) settings: Settings,
    pub(crate) scroll: bool,
    pub(crate) facing_pages: bool,
    pub(crate) hide_nonlinear: bool,
    pub(crate) hidden_flows: std::rc::Rc<crate::library::hidden_flows::HiddenFlows>,
    // Shared across chapter layouts, previews and font changes for the same open publication.
    pub(crate) chapter_offsets: std::rc::Rc<std::cell::OnceCell<Vec<u64>>>,
    pub(crate) quote_prefixes: quote_prefixes::ForegroundQuotes,
    pub(crate) screen_pages: screen_pages::ScreenPages,
    pub(crate) eager_layouts: screen_pages::eager::Cached,
    /// Immutable, source-verified folder members, installed only after the
    /// asynchronous open and lifecycle checks complete.
    pub(crate) folder_snapshot: Option<std::sync::Arc<screen_pages::folder_sources::FolderProof>>,
}

/// Send-safe snapshot of the inputs that decide a chapter's raw layout. Rc
/// caches are recreated inside the worker rather than shared across threads.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SearchLayoutRecipe {
    viewport: ReadingViewport,
    user_styles: crate::user_styles::Snapshot,
    user_hyphenation: crate::user_hyphenation::Rules,
    engine: Engine,
    book: std::path::PathBuf,
    fonts: Vec<std::path::PathBuf>,
    font_files: Vec<std::path::PathBuf>,
    font_roles: crate::FontRoles,
    foreground_sources: Option<screen_pages::ScreenPageSources>,
    current_sources: Option<screen_pages::ScreenPageSources>,
    folder_snapshot: Option<std::sync::Arc<screen_pages::folder_sources::FolderProof>>,
    font_sources: Option<Vec<screen_pages::FileStamp>>,
    current_font_sources: Option<Vec<screen_pages::FileStamp>>,
    settings: Settings,
    scroll: bool,
    facing_pages: bool,
    hide_nonlinear: bool,
    hidden_flows: crate::library::hidden_flows::HiddenFlows,
}

/// An owned worker result whose chapter and flow map share one folder snapshot.
pub(crate) struct PreparedFolderChapter {
    chapter: crate::PreparedParleyChapter,
    flows: hidden_flows::Resolved,
}

impl SearchLayoutRecipe {
    /// The book stamp captured with the foreground layout, when all current
    /// publication and font stamps still match. Folder books need their own
    /// immutable snapshot proof and never use this path.
    pub(crate) fn verified_book_stamp(&self) -> Option<screen_pages::FileStamp> {
        if self.folder_snapshot.is_some() || self.foreground_sources != self.current_sources {
            return None;
        }
        self.foreground_sources
            .as_ref()
            .map(|sources| sources.book_stamp())
    }
    pub(crate) fn open_search_book(&self, path: &Path) -> Result<Book> {
        if path != self.book.as_path() {
            return Err("The search source changed".into());
        }
        match &self.folder_snapshot {
            Some(proof) => Book::open_folder_snapshot(proof.members()),
            None => Book::open(path),
        }
    }

    pub(crate) fn has_verified_fonts(&self) -> bool {
        self.font_sources.is_some() && self.font_sources == self.current_font_sources
    }

    /// Prepare raw-capable layout from the exact immutable folder snapshot.
    /// The caller binds it to the open library edition and current position
    /// before installing the returned chapter.
    pub(crate) fn prepare_folder_raw(
        &self,
        proof: std::sync::Arc<screen_pages::folder_sources::FolderProof>,
        index: usize,
        anchor: &Anchor,
        cancelled: &std::sync::atomic::AtomicBool,
    ) -> Result<PreparedFolderChapter> {
        self.verify_folder_proof(&proof, cancelled)?;
        let mut recipe = self.clone();
        recipe.folder_snapshot = Some(proof.clone());
        if anchor.raw_caret.is_some()
            || recipe
                .folder_chapter(&proof, index, cancelled)?
                .page_for(anchor)
                .is_none()
        {
            return Err(
                "The current reading position cannot be restored in the folder snapshot".into(),
            );
        }
        recipe.prepare_folder_chapter(&proof, index, cancelled)
    }

    pub(crate) fn prepare_folder_chapter(
        &self,
        proof: &screen_pages::folder_sources::FolderProof,
        index: usize,
        cancelled: &std::sync::atomic::AtomicBool,
    ) -> Result<PreparedFolderChapter> {
        let probe = self.folder_chapter(proof, index, cancelled)?;
        let config = BookConfig {
            viewport: self.viewport,
            user_styles: self.user_styles.clone(),
            user_hyphenation: std::rc::Rc::new(self.user_hyphenation.clone()),
            engine: self.engine,
            book: self.book.clone(),
            fonts: self.fonts.clone(),
            font_roles: self.font_roles.clone(),
            settings: self.settings,
            scroll: self.scroll,
            facing_pages: self.facing_pages,
            hide_nonlinear: self.hide_nonlinear,
            hidden_flows: std::rc::Rc::new(self.hidden_flows.clone()),
            chapter_offsets: Default::default(),
            quote_prefixes: Default::default(),
            screen_pages: Default::default(),
            eager_layouts: Default::default(),
            folder_snapshot: self
                .folder_snapshot
                .as_ref()
                .map(|_| std::sync::Arc::new(proof.clone())),
        };
        let flows = with_storage(|| {
            self.verify_folder_proof(proof, cancelled)
                .map_err(io::Error::other)?;
            let flows =
                hidden_flows::Resolved::new_with_folder(&config, &probe, index, proof, cancelled)
                    .map_err(io::Error::other)?;
            self.verify_folder_proof(proof, cancelled)
                .map_err(io::Error::other)?;
            Ok(flows)
        })?;
        Ok(PreparedFolderChapter {
            chapter: probe
                .into_prepared_parley()
                .ok_or("This chapter needs another renderer")?,
            flows,
        })
    }

    /// Verify a folder proof and the ordered fonts without reshaping. Run on a
    /// worker because enumerating the bounded folder inventory can take time.
    pub(crate) fn verify_folder_proof(
        &self,
        proof: &screen_pages::folder_sources::FolderProof,
        cancelled: &std::sync::atomic::AtomicBool,
    ) -> Result<()> {
        if !crate::epub_members::is_folder_book(&self.book) {
            return Err("This book is not a folder EPUB".into());
        }
        if !self.has_verified_fonts() {
            return Err("Reading fonts changed; reopen the book".into());
        }
        let expected = self
            .font_sources
            .as_ref()
            .ok_or("Reading fonts cannot be verified")?;
        Ok(with_storage(|| {
            proof.revalidate(&self.book, cancelled)?;
            if screen_pages::ScreenPageSources::read_fonts(&self.font_files).as_ref()
                != Some(expected)
            {
                return Err(io::Error::other(
                    "Reading fonts changed during bookmark search",
                ));
            }
            Ok(())
        })?)
    }

    /// Revalidate the folder snapshot already bound to this open reading layout.
    /// Call only from a worker: the bounded inventory scan can perform I/O.
    pub(crate) fn verify_bound_folder_snapshot(
        &self,
        cancelled: &std::sync::atomic::AtomicBool,
    ) -> Result<()> {
        let proof = self
            .folder_snapshot
            .as_ref()
            .ok_or("The open folder book has no verified snapshot")?;
        self.verify_folder_proof(proof, cancelled)
    }

    /// Lay out an immutable extracted EPUB snapshot on a worker while keeping
    /// the ordinary canonical path. Raw folder positions are not enabled here.
    pub(crate) fn folder_chapter(
        &self,
        proof: &screen_pages::folder_sources::FolderProof,
        index: usize,
        cancelled: &std::sync::atomic::AtomicBool,
    ) -> Result<Probe> {
        use std::sync::atomic::Ordering;
        if !crate::epub_members::is_folder_book(&self.book) {
            return Err("This book is not a folder EPUB".into());
        }
        if !self.has_verified_fonts() {
            return Err("Reading fonts changed; reopen the book".into());
        }
        if self
            .folder_snapshot
            .as_ref()
            .is_some_and(|saved| saved.as_ref() != proof)
        {
            return Err("The folder snapshot changed; reopen the book".into());
        }
        let expected_fonts = self
            .font_sources
            .as_ref()
            .ok_or("Reading fonts cannot be verified")?;
        let check = || -> Result<()> {
            if cancelled.load(Ordering::Relaxed) {
                Err("Search was cancelled".into())
            } else {
                Ok(())
            }
        };
        let config = BookConfig {
            viewport: self.viewport,
            user_styles: self.user_styles.clone(),
            user_hyphenation: std::rc::Rc::new(self.user_hyphenation.clone()),
            engine: self.engine,
            book: self.book.clone(),
            fonts: self.fonts.clone(),
            font_roles: self.font_roles.clone(),
            settings: self.settings,
            scroll: self.scroll,
            facing_pages: self.facing_pages,
            hide_nonlinear: self.hide_nonlinear,
            hidden_flows: std::rc::Rc::new(self.hidden_flows.clone()),
            chapter_offsets: Default::default(),
            quote_prefixes: Default::default(),
            screen_pages: Default::default(),
            eager_layouts: Default::default(),
            folder_snapshot: self
                .folder_snapshot
                .as_ref()
                .map(|_| std::sync::Arc::new(proof.clone())),
        };
        Ok(with_storage(|| {
            check().map_err(io::Error::other)?;
            proof.revalidate(&self.book, cancelled)?;
            if screen_pages::ScreenPageSources::read_fonts(&self.font_files).as_ref()
                != Some(expected_fonts)
            {
                return Err(io::Error::other(
                    "Reading fonts changed before bookmark search",
                ));
            }
            let book = Book::open_folder_snapshot(proof.members()).map_err(io::Error::other)?;
            let probe = config
                .layout_chapter_cancellable(book, index, None, cancelled, &check)
                .map_err(io::Error::other)?;
            proof.revalidate(&self.book, cancelled)?;
            if screen_pages::ScreenPageSources::read_fonts(&self.font_files).as_ref()
                != Some(expected_fonts)
            {
                return Err(io::Error::other(
                    "Reading fonts changed during bookmark search",
                ));
            }
            Ok(probe)
        })?)
    }

    pub(crate) fn has_verified_sources(&self) -> bool {
        if crate::epub_members::is_folder_book(&self.book) {
            self.folder_snapshot.is_some() && self.has_verified_fonts()
        } else {
            self.foreground_sources.is_some() && self.foreground_sources == self.current_sources
        }
    }

    /// Verify the exact publication and every chapter in a bounded quote span.
    /// Run only on a worker: opening a package and checking folder inventories
    /// can perform storage I/O. Recovered notice pages are not source text.
    pub(crate) fn verify_quote_span(
        &self,
        start: &Anchor,
        end: &Anchor,
        first: usize,
        last: usize,
        cancelled: &std::sync::atomic::AtomicBool,
    ) -> Result<()> {
        use std::sync::atomic::Ordering;
        if !self.has_verified_sources()
            || first > last
            || last.saturating_sub(first) >= 8
            || start.book != end.book
        {
            return Err("The saved passage cannot be verified".into());
        }
        let check = || -> io::Result<()> {
            if cancelled.load(Ordering::Relaxed) {
                Err(io::Error::other("Verification was cancelled"))
            } else {
                Ok(())
            }
        };
        if self.folder_snapshot.is_some() {
            self.verify_bound_folder_snapshot(cancelled)?;
        }
        with_storage(|| {
            check()?;
            let expected = self.foreground_sources.as_ref();
            if self.folder_snapshot.is_none()
                && screen_pages::ScreenPageSources::read_paths(&self.book, &self.font_files)
                    .as_ref()
                    != expected
            {
                return Err(io::Error::other("The book or fonts changed"));
            }
            let book = self
                .open_search_book(&self.book)
                .map_err(io::Error::other)?;
            let span = book
                .chapters
                .get(first..=last)
                .ok_or_else(|| io::Error::other("The saved passage is unavailable"))?;
            if book.revision() != start.book
                || span.first().is_none_or(|entry| entry.href != start.chapter)
                || span.last().is_none_or(|entry| entry.href != end.chapter)
                || span.iter().any(|entry| {
                    book.recovered_placeholder(entry)
                        || book
                            .chapters
                            .iter()
                            .filter(|other| other.href == entry.href)
                            .take(2)
                            .count()
                            != 1
                })
            {
                return Err(io::Error::other("The saved passage is unavailable"));
            }
            check()?;
            if self.folder_snapshot.is_none()
                && screen_pages::ScreenPageSources::read_paths(&self.book, &self.font_files)
                    .as_ref()
                    != expected
            {
                return Err(io::Error::other("The book or fonts changed"));
            }
            Ok(())
        })?;
        if self.folder_snapshot.is_some() {
            self.verify_bound_folder_snapshot(cancelled)?;
        }
        check()?;
        Ok(())
    }

    pub(crate) fn chapter(
        &self,
        index: usize,
        cancelled: &std::sync::atomic::AtomicBool,
    ) -> Result<Probe> {
        self.chapter_with_quote_status(index, cancelled)
            .map(|(probe, _)| probe)
    }

    /// Whether a worker-prepared chapter can be restored without resolving
    /// other live chapters for hidden or nonlinear flows on the UI thread.
    pub(crate) fn allows_prepared_navigation(&self) -> bool {
        !self.hidden_flows.enabled && !self.hide_nonlinear
    }

    /// Retain the worker layout only when its generated-quote prefix is exact.
    /// A provisional marker belongs to the worker and cannot be committed.
    pub(crate) fn chapter_with_quote_status(
        &self,
        index: usize,
        cancelled: &std::sync::atomic::AtomicBool,
    ) -> Result<(Probe, bool)> {
        if let Some(proof) = &self.folder_snapshot {
            return self
                .folder_chapter(proof, index, cancelled)
                .map(|probe| (probe, false));
        }
        let check = || -> Result<()> {
            if cancelled.load(std::sync::atomic::Ordering::Relaxed) {
                Err("Search was cancelled".into())
            } else {
                Ok(())
            }
        };
        check()?;
        let expected = self.foreground_sources.as_ref();
        if self.current_sources.as_ref() != expected {
            return Err(
                "The book or reading fonts changed; reopen the book before searching".into(),
            );
        }
        let config = BookConfig {
            viewport: self.viewport,
            user_styles: self.user_styles.clone(),
            user_hyphenation: std::rc::Rc::new(self.user_hyphenation.clone()),
            engine: self.engine,
            book: self.book.clone(),
            fonts: self.fonts.clone(),
            font_roles: self.font_roles.clone(),
            settings: self.settings,
            scroll: self.scroll,
            facing_pages: self.facing_pages,
            hide_nonlinear: self.hide_nonlinear,
            hidden_flows: std::rc::Rc::new(self.hidden_flows.clone()),
            chapter_offsets: Default::default(),
            quote_prefixes: Default::default(),
            screen_pages: Default::default(),
            eager_layouts: Default::default(),
            folder_snapshot: None,
        };
        let probe = with_storage(|| {
            check().map_err(io::Error::other)?;
            if screen_pages::ScreenPageSources::read_paths(&config.book, &config.font_files())
                .as_ref()
                != expected
            {
                return Err(io::Error::other(
                    "The book or reading fonts changed before search",
                ));
            }
            let sources = screen_pages::ScreenPageSources::read(&config);
            let book = config.open_book().map_err(io::Error::other)?;
            let probe = config
                .layout_chapter_cancellable(book, index, sources, cancelled, &check)
                .map_err(io::Error::other)?;
            if probe.raw_layout_sources.as_ref() != expected
                || screen_pages::ScreenPageSources::read_paths(&config.book, &config.font_files())
                    .as_ref()
                    != expected
            {
                return Err(io::Error::other(
                    "The book or reading fonts changed during search",
                ));
            }
            // Only an archive with an established quote checkpoint can prove
            // this layout exact; other providers retain foreground restoration.
            let exact = config.quote_prefixes.stamp().is_some()
                && config.quote_prefixes.marker(probe.book, index).is_none();
            Ok((probe, exact))
        })?;
        check()?;
        Ok(probe)
    }
}

#[derive(Clone, Copy)]
struct FacingGeometry {
    width: u32,
}

impl FacingGeometry {
    const fn leaf_width(self) -> u32 {
        (self.width - FACING_GUTTER) / 2
    }

    fn right_origin(self) -> u32 {
        self.width - self.leaf_width()
    }
}

impl BookConfig {
    pub(crate) fn font_files(&self) -> Vec<PathBuf> {
        let mut paths = self.fonts.clone();
        for (_, path) in self.font_roles.entries() {
            if !paths.contains(path) {
                paths.push(path.clone());
            }
        }
        paths
    }

    pub(crate) fn effective_settings(&self) -> Settings {
        Settings {
            font_size_adjustments: self.font_roles.size_adjustments(),
            ignore_publisher_font_names: self.font_roles.ignore_publisher_font_names(),
            ..self.settings
        }
    }

    /// Open the immutable member set for a snapshot-backed folder session.
    /// Ordinary books continue through their existing provider.
    pub(crate) fn open_book(&self) -> Result<Book> {
        match &self.folder_snapshot {
            Some(proof) if crate::epub_members::is_folder_book(&self.book) => {
                Book::open_folder_snapshot(proof.members())
            }
            Some(_) => Err("Folder snapshot does not match the book".into()),
            None => Book::open(&self.book),
        }
    }

    fn folder_snapshot_chapter(
        &self,
        proof: &screen_pages::folder_sources::FolderProof,
        index: usize,
        cancelled: &std::sync::atomic::AtomicBool,
    ) -> Result<Probe> {
        let check = || -> Result<()> {
            if cancelled.load(std::sync::atomic::Ordering::Relaxed) {
                Err("Folder verification cancelled".into())
            } else {
                Ok(())
            }
        };
        let book = Book::open_folder_snapshot(proof.members())?;
        self.layout_chapter_cancellable(book, index, None, cancelled, &check)
    }

    pub(crate) fn search_layout_recipe(&self, probe: &Probe) -> SearchLayoutRecipe {
        let font_files = self.font_files();
        SearchLayoutRecipe {
            viewport: self.viewport,
            user_styles: self.user_styles.clone(),
            user_hyphenation: self.user_hyphenation.as_ref().clone(),
            engine: self.engine,
            book: self.book.clone(),
            fonts: self.fonts.clone(),
            font_files: font_files.clone(),
            font_roles: self.font_roles.clone(),
            foreground_sources: probe.raw_layout_sources.clone(),
            current_sources: screen_pages::ScreenPageSources::read_paths(&self.book, &font_files),
            folder_snapshot: probe.raw_folder_sources.clone(),
            font_sources: probe.foreground_font_sources.clone(),
            current_font_sources: screen_pages::ScreenPageSources::read_fonts(&font_files),
            settings: self.settings,
            scroll: self.scroll,
            facing_pages: self.facing_pages,
            hide_nonlinear: self.hide_nonlinear,
            hidden_flows: self.hidden_flows.as_ref().clone(),
        }
    }

    /// Keep a prepared layout's measurements separate until its frame commits.
    /// Only actual typography changes request a fresh background count.
    pub(crate) fn prepare_page_layout(&mut self, previous: &Self) {
        let next = screen_pages::layout_settings(self.settings);
        let prior = screen_pages::layout_settings(previous.settings);
        let resources_changed = self.fonts != previous.fonts
            || self.font_roles != previous.font_roles
            || self.user_styles != previous.user_styles
            || self.user_hyphenation != previous.user_hyphenation;
        if self.settings != previous.settings
            || resources_changed
            || self.scroll != previous.scroll
            || self.facing_pages != previous.facing_pages
            || !std::rc::Rc::ptr_eq(&self.hidden_flows, &previous.hidden_flows)
        {
            self.eager_layouts = Default::default();
        }
        if next == prior
            && !resources_changed
            && self.scroll == previous.scroll
            && self.facing_pages == previous.facing_pages
        {
            return;
        }
        let typography = resources_changed
            || Settings {
                width: prior.width,
                height: prior.height,
                status_header_height: prior.status_header_height,
                ..next
            } != prior;
        let eligible = self.engine == Engine::Parley
            && !self.scroll
            && (crate::epub_members::is_epub_path(&self.book)
                || crate::loose::Format::for_path(&self.book) == Some(crate::loose::Format::Chm));
        self.screen_pages = previous.screen_pages.for_relayout(typography, eligible);
    }

    fn requested_facing_geometry(&self) -> Option<FacingGeometry> {
        let width = self.settings.width;
        (self.facing_pages && !self.scroll && width >= FACING_GUTTER + 2)
            .then_some(FacingGeometry { width })
    }

    fn facing_geometry(&self, probe: &Probe) -> Option<FacingGeometry> {
        self.requested_facing_geometry().filter(|geometry| {
            !probe.is_vertical() && probe.settings.width == geometry.leaf_width()
        })
    }

    pub(crate) fn chapter(&self, index: usize) -> Result<Probe> {
        let start = Instant::now();
        let probe = with_storage(|| {
            let sources = screen_pages::ScreenPageSources::read(self);
            let book = match &self.folder_snapshot {
                Some(proof) if crate::epub_members::is_folder_book(&self.book) => {
                    Book::open_folder_snapshot(proof.members())
                }
                Some(_) => return Err(io::Error::other("Folder snapshot does not match the book")),
                None => Book::open(&self.book),
            }
            .map_err(io::Error::other)?;
            self.layout_chapter(book, index, sources)
                .map_err(io::Error::other)
        });
        if probe.is_err() {
            self.screen_pages.reset();
            self.quote_prefixes.clear();
        }
        let probe = probe?;
        eprintln!(
            "reader engine={:?} chapter={} layout_us={} pages={}",
            self.engine,
            index + 1,
            start.elapsed().as_micros(),
            probe.page_count(),
        );
        Ok(probe)
    }

    pub(crate) fn chapter_layout(&self, index: usize) -> Result<ChapterLayout> {
        let probe = self.chapter(index)?;
        let marker = self.quote_prefixes.marker(probe.book, index);
        Ok(ChapterLayout { probe, marker })
    }

    fn reading_chapter(&self, index: usize) -> Result<ChapterLayout> {
        match self.eager_layouts.take(self, index) {
            Ok(Some(probe)) => Ok(ChapterLayout {
                probe,
                marker: None,
            }),
            Ok(None) => self.chapter_layout(index),
            Err(error) => {
                self.screen_pages.reset();
                Err(error)
            }
        }
    }

    fn layout_chapter(
        &self,
        book: Book,
        index: usize,
        sources: Option<screen_pages::ScreenPageSources>,
    ) -> Result<Probe> {
        let not_cancelled = std::sync::atomic::AtomicBool::new(false);
        self.layout_chapter_cancellable(book, index, sources, &not_cancelled, &|| Ok(()))
    }

    fn layout_chapter_cancellable(
        &self,
        mut book: Book,
        index: usize,
        sources: Option<screen_pages::ScreenPageSources>,
        long_chapter_cancelled: &std::sync::atomic::AtomicBool,
        check_cancelled: &dyn Fn() -> Result<()>,
    ) -> Result<Probe> {
        check_cancelled()?;
        let folder_snapshot = book.folder_snapshot();
        let folder_raw = crate::parley_layout::RAW_LAYOUT_ENABLED
            && self.folder_snapshot.as_ref().is_some_and(|proof| {
                folder_snapshot
                    .as_ref()
                    .is_some_and(|members| std::sync::Arc::ptr_eq(members, &proof.members()))
            });
        let font_files = self.font_files();
        let font_sources = crate::epub_members::is_folder_book(&self.book)
            .then(|| screen_pages::ScreenPageSources::read_fonts(&font_files))
            .flatten();
        if folder_raw && font_sources.is_none() {
            return Err("Reading fonts cannot be verified for the folder snapshot".into());
        }
        let raw_sources = crate::parley_layout::RAW_LAYOUT_ENABLED
            .then(|| screen_pages::ScreenPageSources::read_paths(&self.book, &font_files))
            .flatten();
        let eligible = sources.is_some() && book.supports_screen_page_count();
        let quote_stamp = if self.engine == Engine::Parley {
            self.quote_prefixes.prepare(&self.book, &mut book)?
        } else {
            None
        };
        check_cancelled()?;
        self.chapter_offsets
            .get_or_init(|| book.chapter_offsets().unwrap_or_default());
        let facing = self.requested_facing_geometry();
        // Each facing leaf is composed at leaf width with the same note bands, so the
        // note styles, in-page bands and publisher render modes stay on for two-page layout.
        let note_layout = !self.scroll && !self.hidden_flows.enabled;
        let user_styles = self
            .user_styles
            .for_note_layout(note_layout)
            .for_nonlinear_notes(self.hide_nonlinear);
        // KOReader's render-mode flags are document-wide, so the mode applies in every view,
        // including custom hidden flows, scrolling and two-page spreads.
        let full = Settings {
            in_page_footnotes: self.settings.in_page_footnotes && note_layout,
            ..self.effective_settings()
        };
        let settings = screen_pages::configured_facing_settings(self, full).unwrap_or(full);
        settings.validate()?;
        let long_chapter_inputs = if self.engine == Engine::Parley
            && book.is_reflowable_epub()
            && !crate::epub_members::is_folder_book(&self.book)
            && !self.scroll
            && facing.is_none()
            && !self.hidden_flows.enabled
            && !self.hide_nonlinear
            && !settings.in_page_footnotes
            && !settings.embedded_fonts
            && user_styles.supports_windowed_simple_chapter()
            && book
                .chapter_member_size(index)
                .is_some_and(|size| size > crate::parley_layout::MAX_TEXT_BYTES as u64)
        {
            check_cancelled()?;
            let Some(sources) =
                screen_pages::ScreenPageSources::read_paths(&self.book, &font_files)
            else {
                return Err("The large chapter source cannot be verified".into());
            };
            let book_stamp = sources.book_stamp();
            if book.quote_file_stamp() != Some(&book_stamp) {
                return Err("The EPUB changed before long-chapter layout".into());
            }
            if book_stamp.len() > crate::long_chapter_plan::index::MAX_BOOK_SNAPSHOT_BYTES as u64 {
                return Err("The EPUB exceeds the long-chapter snapshot limit".into());
            }
            let book_bytes = screen_pages::background::read_snapshot(
                &self.book,
                &book_stamp,
                long_chapter_cancelled,
            )
            .map_err(|error| error.to_string())?;
            let fonts = crate::long_chapter_plan::font_snapshot::FontSnapshots::capture(
                &font_files,
                long_chapter_cancelled,
            )
            .map_err(|error| error.to_string())?;
            check_cancelled()?;
            if screen_pages::ScreenPageSources::read_paths(&self.book, &font_files).as_ref()
                != Some(&sources)
                || book.quote_file_stamp() != Some(&book_stamp)
            {
                return Err("The EPUB or reading fonts changed during long-chapter layout".into());
            }
            Some(crate::long_chapter_plan::SnapshotInputs {
                book_bytes: std::sync::Arc::from(book_bytes),
                font_bytes: fonts.bytes(),
            })
        } else {
            None
        };
        let math_font_source = self
            .font_roles
            .math_font_selection()
            .map(|(path, face_index)| crate::mathml::MathFontSource::File { path, face_index });
        let narrow = facing.is_some();
        let mut opened = Some(book);
        let mut probe = match Probe::layout_opened_book_cancellable_with_snapshots_and_math_font(
            &mut opened,
            self.engine,
            settings,
            index,
            None,
            &self.user_hyphenation,
            &user_styles,
            || crate::font_context_with_roles(&self.fonts, &self.font_roles),
            raw_sources.is_some() || folder_raw,
            check_cancelled,
            long_chapter_cancelled,
            long_chapter_inputs,
            math_font_source.clone(),
        ) {
            Ok(probe) if !narrow || !probe.requests_vertical => Ok(probe),
            Err(error) if !narrow => Err(error),
            _ => {
                check_cancelled()?;
                // A vertical source needs the full viewport even when the
                // narrow attempt already fell back to horizontal rendering.
                if opened.is_none() {
                    opened = Some(
                        match &folder_snapshot {
                            Some(members) => Book::open_folder_snapshot(members.clone()),
                            None => Book::open(&self.book),
                        }
                        .map_err(|e| e.to_string())?,
                    );
                }
                Probe::layout_opened_book_cancellable_with_math_font(
                    &mut opened,
                    self.engine,
                    full,
                    index,
                    None,
                    &self.user_hyphenation,
                    &user_styles,
                    || crate::font_context_with_roles(&self.fonts, &self.font_roles),
                    raw_sources.is_some() || folder_raw,
                    check_cancelled,
                    math_font_source,
                )
            }
        }?;
        check_cancelled()?;
        if font_sources.is_some()
            && font_sources == screen_pages::ScreenPageSources::read_fonts(&font_files)
        {
            probe.foreground_font_sources = font_sources;
        }
        if folder_raw && probe.foreground_font_sources.is_none() {
            return Err("Reading fonts changed during folder snapshot layout".into());
        }
        if folder_raw && probe.foreground_font_sources.is_some() {
            probe.raw_folder_sources = self.folder_snapshot.clone();
        }
        if raw_sources.is_some()
            && !probe.has_windowed_layout()
            && raw_sources == screen_pages::ScreenPageSources::read_paths(&self.book, &font_files)
        {
            probe.raw_layout_sources = raw_sources;
        }
        if let (Some(stamp), Some(book)) = (quote_stamp, opened.as_mut()) {
            self.quote_prefixes.save(&self.book, book, stamp)?;
        }
        if eligible
            && (!probe.has_windowed_layout() || probe.long_page_verified)
            && probe.in_page_notes.is_none()
            && !(self.hide_nonlinear && probe.has_nonlinear_chapters())
            && sources == screen_pages::ScreenPageSources::read(self)
        {
            probe.screen_page_sources = sources;
        }
        Ok(probe)
    }
}

/// A candidate keeps the quote status produced by its own final layout.
/// Preview candidates cannot replace the marker of the committed Reading.
pub(crate) struct ChapterLayout {
    pub(crate) probe: Probe,
    marker: Option<quote_prefixes::Marker>,
}

impl std::ops::Deref for ChapterLayout {
    type Target = Probe;

    fn deref(&self) -> &Self::Target {
        &self.probe
    }
}

impl std::ops::DerefMut for ChapterLayout {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.probe
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SpineSeamState {
    AtBoundary,
    InFollowingChapter,
}

struct SpineSeam {
    state: SpineSeamState,
    previous_chapter: usize,
    previous_page: usize,
    previous_marker: Option<quote_prefixes::Marker>,
    next_chapter: usize,
    next_marker: Option<quote_prefixes::Marker>,
    boundary: spine_flow::BoundaryPage,
    frame: GrayImage,
    previous_probe: Option<Probe>,
    next_probe: Option<Probe>,
}

struct AdjacentFrame {
    page: usize,
    scroll_top: Option<f32>,
    frame: GrayImage,
}

pub(crate) struct Reading {
    pub(crate) config: BookConfig,
    pub(crate) chapter: usize,
    pub(crate) probe: Probe,
    pub(crate) page: usize,
    quote_marker: Option<quote_prefixes::Marker>,
    scroll_top: Option<f32>,
    focus_anchor: Option<Anchor>,
    frame: GrayImage,
    error: Option<String>,
    adjacent: Vec<AdjacentFrame>,
    prefetch: Option<Instant>,
    turns: PageTurns<ReadingMotion>,
    end_attempt: bool,
    flow_weights: Vec<u64>,
    custom_flows: hidden_flows::Resolved,
    seam: Option<SpineSeam>,
}

impl Reading {
    pub(crate) fn is_unsupported_spine_notice(&self) -> bool {
        self.probe
            .chapters
            .get(self.chapter)
            .is_some_and(|chapter| chapter.unsupported)
    }

    pub(crate) fn quote_marker(&self) -> Option<&quote_prefixes::Marker> {
        self.quote_marker.as_ref()
    }

    pub(crate) fn is_continuous(&self) -> bool {
        (self.config.scroll || self.uses_page_flows()) && self.scroll_top.is_some()
    }

    #[cfg(test)]
    pub(crate) fn set_continuous(&mut self, enabled: bool) -> Result<()> {
        self.config.scroll = enabled;
        let scroll_top = (enabled && !self.probe.is_vertical()).then(|| {
            let page_start = self.probe.page_range(self.page).start;
            self.scroll_top
                .unwrap_or(page_start)
                .clamp(0.0, self.probe.scroll_end().max(page_start))
        });
        self.page = scroll_top.map_or(self.page, |top| self.probe.page_at(top));
        self.scroll_top = scroll_top;
        self.frame = capture(
            &self.config,
            &mut self.probe,
            self.chapter,
            self.page,
            self.scroll_top,
        )?;
        self.adjacent.clear();
        Ok(())
    }

    /// Whether saved-selection controls can move and reveal an endpoint on
    /// another screen page through rolling text or a selected custom flow.
    pub(crate) fn can_reveal_rolling_anchor(&self) -> bool {
        self.config.scroll && !self.probe.is_vertical() && self.scroll_top.is_some()
    }

    /// Find the adjacent word for a saved highlight edge, including adjacent
    /// pages and spine chapters when the caller explicitly allows navigation
    /// beyond the current page.
    pub(crate) fn adjacent_saved_word(
        &self,
        anchor: &Anchor,
        relation: AdjacentWord,
        allow_other_pages: bool,
        allowed_flow: Option<usize>,
    ) -> Option<TextSelection> {
        if anchor.raw_caret.is_some() || anchor.illustration.is_some() {
            return None;
        }
        let chapter = self.probe.chapter_index(&anchor.chapter)?;
        let chapter_is_retained_at_seam = self.probe_for_chapter(chapter).is_some();
        if chapter != self.chapter && !allow_other_pages && !chapter_is_retained_at_seam {
            return None;
        }
        let mut loaded;
        let probe = if let Some(probe) = self.probe_for_chapter(chapter) {
            probe
        } else {
            loaded = self.config.chapter(chapter).ok()?;
            if self.uses_page_flows() {
                loaded.flow_pages = Some(self.custom_flows.map(chapter, loaded.page_count()));
            }
            &loaded
        };
        let page = probe.page_for(anchor)?;
        if allowed_flow.is_some_and(|flow| {
            probe
                .flow_pages
                .as_ref()
                .is_none_or(|pages| !pages.allows_flow_page(page, flow))
        }) {
            return None;
        }
        if let Some(word) =
            probe.adjacent_reading_word(anchor, page, relation, allow_other_pages, allowed_flow)
        {
            return Some(word);
        }
        if !allow_other_pages {
            return None;
        }

        let direction = if matches!(relation, AdjacentWord::Before) {
            -1
        } else {
            1
        };
        let edge = probe.reading_edge_word_in_flow(direction > 0, allowed_flow)?;
        let at_edge = if direction < 0 {
            self.compare_text_anchors(anchor, &edge.start)
                .is_some_and(|order| order.is_le())
        } else {
            self.compare_text_anchors(anchor, &edge.end)
                .is_some_and(|order| order.is_ge())
        };
        if !at_edge {
            return None;
        }

        let mut next = chapter;
        for _ in 0..MAX_EMPTY_SPINE_ITEMS {
            next = next.checked_add_signed(direction)?;
            if next >= self.probe.chapter_count()
                || self
                    .probe
                    .chapters
                    .get(next)
                    .is_some_and(|item| item.unsupported)
            {
                return None;
            }
            let mut candidate = self.config.chapter(next).ok()?;
            if self.uses_page_flows() {
                candidate.flow_pages = Some(self.custom_flows.map(next, candidate.page_count()));
            }
            if let Some(word) = candidate.reading_edge_word_in_flow(direction > 0, allowed_flow) {
                return Some(word);
            }
        }
        None
    }

    /// Find the adjacent grapheme for a saved-highlight edge. When the caller
    /// permits it, the search can continue across pages and the visible text
    /// edge of neighboring spine chapters.
    pub(crate) fn adjacent_saved_grapheme(
        &self,
        anchor: &Anchor,
        direction: i8,
        allow_other_pages: bool,
        allowed_flow: Option<usize>,
    ) -> Option<Anchor> {
        if anchor.raw_caret.is_some() || anchor.illustration.is_some() || direction == 0 {
            return None;
        }
        let chapter = self.probe.chapter_index(&anchor.chapter)?;
        if chapter != self.chapter && !allow_other_pages {
            return None;
        }
        let mut loaded;
        let probe = if chapter == self.chapter {
            &self.probe
        } else {
            loaded = self.config.chapter(chapter).ok()?;
            if self.uses_page_flows() {
                loaded.flow_pages = Some(self.custom_flows.map(chapter, loaded.page_count()));
            }
            &loaded
        };
        let page = probe.page_for(anchor)?;
        if allowed_flow.is_some_and(|flow| {
            probe
                .flow_pages
                .as_ref()
                .is_none_or(|pages| !pages.allows_flow_page(page, flow))
        }) {
            return None;
        }
        if let Some(next) = probe.adjacent_reading_grapheme(
            anchor,
            page,
            direction,
            allow_other_pages,
            allowed_flow,
        ) {
            return Some(next);
        }
        if !allow_other_pages {
            return None;
        }

        let edge = probe.reading_edge_grapheme_in_flow(direction > 0, allowed_flow)?;
        let at_edge = if direction < 0 {
            self.compare_text_anchors(anchor, &edge.start)
                .is_some_and(|order| order.is_le())
        } else {
            self.compare_text_anchors(anchor, &edge.end)
                .is_some_and(|order| order.is_ge())
        };
        if !at_edge {
            return None;
        }
        let mut next = chapter;
        for _ in 0..MAX_EMPTY_SPINE_ITEMS {
            next = next.checked_add_signed(direction as isize)?;
            if next >= self.probe.chapter_count()
                || self
                    .probe
                    .chapters
                    .get(next)
                    .is_some_and(|item| item.unsupported)
            {
                return None;
            }
            let mut candidate = self.config.chapter(next).ok()?;
            if self.uses_page_flows() {
                candidate.flow_pages = Some(self.custom_flows.map(next, candidate.page_count()));
            }
            if let Some(grapheme) =
                candidate.reading_edge_grapheme_in_flow(direction > 0, allowed_flow)
            {
                return Some(if direction < 0 {
                    grapheme.start
                } else {
                    grapheme.end
                });
            }
        }
        None
    }

    /// Compare canonical reading anchors in publication order.
    pub(crate) fn compare_text_anchors(
        &self,
        first: &Anchor,
        second: &Anchor,
    ) -> Option<std::cmp::Ordering> {
        if first.book != second.book || first.raw_caret.is_some() || second.raw_caret.is_some() {
            return None;
        }
        let first_chapter = self.probe.chapter_index(&first.chapter)?;
        let second_chapter = self.probe.chapter_index(&second.chapter)?;
        if first_chapter != second_chapter {
            return Some(first_chapter.cmp(&second_chapter));
        }
        let loaded;
        let probe = if first_chapter == self.chapter {
            &self.probe
        } else {
            loaded = self.config.chapter(first_chapter).ok()?;
            &loaded
        };
        probe.compare_text_anchors(first, second)
    }

    /// Keep a nudged rolling-text boundary on screen, using the same reading
    /// placement as KOReader: a moved start returns to its anchor, while an
    /// off-screen end is placed about two thirds down the viewport.
    pub(crate) fn reveal_rolling_anchor(
        &mut self,
        anchor: &Anchor,
        start: bool,
        allowed_flow: Option<usize>,
    ) -> Result<()> {
        if !self.can_reveal_rolling_anchor() {
            return Ok(());
        }
        let target_chapter = self
            .probe
            .chapter_index(&anchor.chapter)
            .ok_or("The highlight edge belongs to an unavailable chapter")?;
        if target_chapter != self.chapter {
            let direction = if target_chapter < self.chapter { -1 } else { 1 };
            let mut between = self.chapter;
            let mut reached = false;
            for _ in 0..MAX_EMPTY_SPINE_ITEMS {
                between = between
                    .checked_add_signed(direction)
                    .ok_or("The highlight edge is outside the reading flow")?;
                if between >= self.probe.chapter_count()
                    || self
                        .probe
                        .chapters
                        .get(between)
                        .is_some_and(|item| item.unsupported)
                {
                    return Err("The highlight edge is outside the supported reading flow".into());
                }
                if between == target_chapter {
                    reached = true;
                    break;
                }
                let mut skipped = self.config.chapter(between)?;
                if self.uses_page_flows() {
                    skipped.flow_pages = Some(self.custom_flows.map(between, skipped.page_count()));
                }
                if skipped
                    .reading_edge_word_in_flow(true, allowed_flow)
                    .is_some()
                    || skipped
                        .reading_edge_word_in_flow(false, allowed_flow)
                        .is_some()
                {
                    return Err("The highlight edge is not in an adjacent reading chapter".into());
                }
            }
            if !reached {
                return Err(
                    "The highlight edge is too far from the current reading chapter".into(),
                );
            }
            let candidate = self.config.reading_chapter(target_chapter)?;
            let target_page = candidate
                .probe
                .page_for(anchor)
                .ok_or("The highlight edge has no rendered position")?;
            let target_flows = self.uses_page_flows().then(|| {
                self.custom_flows
                    .map(target_chapter, candidate.page_count())
            });
            if allowed_flow.is_some_and(|flow| {
                target_flows
                    .as_ref()
                    .is_none_or(|pages| !pages.allows_flow_page(target_page, flow))
            }) {
                return Err("The highlight edge has no rendered position".into());
            }
            self.seam = None;
            self.use_chapter(candidate, target_chapter, Some(anchor), 0)?;
            if self.uses_page_flows() {
                self.reveal_anchor_in_custom_flow(
                    anchor,
                    start,
                    allowed_flow.ok_or("The active reading flow is unavailable")?,
                )?;
            } else if !start {
                let current = self.scroll_top.unwrap_or(0.0);
                let viewport = (self.config.settings.text_height() as f32 - 90.0).max(1.0);
                let target = (current - viewport * (2.0 / 3.0)).max(0.0);
                self.drag_scroll(target - current)?;
            }
            return Ok(());
        }
        if self.uses_page_flows() {
            return self.reveal_anchor_in_custom_flow(
                anchor,
                start,
                allowed_flow.ok_or("The active reading flow is unavailable")?,
            );
        }
        let target_page = self
            .probe
            .page_for(anchor)
            .ok_or("The highlight edge has no rendered position")?;
        if allowed_flow.is_some_and(|flow| {
            self.custom_flow_map()
                .is_none_or(|pages| !pages.allows_flow_page(target_page, flow))
        }) {
            return Err("The highlight edge is outside the active reading flow".into());
        }
        let current = self
            .scroll_top
            .ok_or("The scrolling position is unavailable")?;
        let anchor_top = self
            .probe
            .anchor_top(anchor)
            .ok_or("The highlight edge has no rendered position")?;
        let viewport = (self.config.settings.text_height() as f32 - 90.0).max(1.0);
        if current <= anchor_top && anchor_top <= current + viewport {
            return Ok(());
        }
        let target = if start {
            anchor_top
        } else {
            anchor_top - viewport * (2.0 / 3.0)
        }
        .clamp(0.0, self.probe.scroll_end());
        self.drag_scroll(target - current)?;
        Ok(())
    }

    pub(crate) fn automatic_turn(&mut self, distance_tenths: i16) -> Change {
        if distance_tenths == 0 {
            return Change::None;
        }
        let distance = f32::from(distance_tenths) / 10.0;
        if (self.config.scroll || self.uses_page_flows()) && self.scroll_top.is_some() {
            let viewport = (self.config.settings.text_height() as f32 - 90.0).max(1.0);
            self.turns
                .pending
                .push(ReadingMotion::AutoPixels(distance * viewport));
        } else {
            let direction = if distance > 0.0 { 1 } else { -1 };
            let pages = distance.abs().ceil().max(1.0) as usize;
            self.turns
                .pending
                .extend(std::iter::repeat(ReadingMotion::Page(direction)).take(pages));
        }
        self.present_page_turns(Instant::now())
    }

    pub(crate) fn open(config: BookConfig) -> Result<Self> {
        let chapter = if !config.hidden_flows.enabled
            && config.hide_nonlinear
            && !config.scroll
            && !config.facing_pages
        {
            with_storage(|| {
                let book = config.open_book().map_err(io::Error::other)?;
                Ok(book
                    .chapters
                    .iter()
                    .position(|chapter| !chapter.nonlinear)
                    .unwrap_or(0))
            })?
        } else {
            0
        };
        let mut reading = Self::restore(config, chapter, 0, None)?;
        if reading
            .custom_flow_map()
            .is_some_and(|flows| flows.flow(0) != 0)
        {
            // A book whose every page is hidden remains openable so the markers can be edited.
            if let Err(error) = reading.jump_custom_progress(0.0) {
                eprintln!("reader could not select a regular-flow start: {error}");
            }
        }
        Ok(reading)
    }

    pub(crate) fn restore(
        config: BookConfig,
        chapter: usize,
        fallback_page: usize,
        anchor: Option<&Anchor>,
    ) -> Result<Self> {
        Self::restore_with_scroll_top(config, chapter, fallback_page, anchor, None)
    }

    pub(crate) fn scroll_history_top(&self) -> Option<f32> {
        if self.is_continuous() {
            self.scroll_top
        } else {
            None
        }
    }

    pub(crate) fn restore_with_scroll_top(
        config: BookConfig,
        chapter: usize,
        fallback_page: usize,
        anchor: Option<&Anchor>,
        scroll_history_top: Option<f32>,
    ) -> Result<Self> {
        let layout = config.reading_chapter(chapter)?;
        Self::restore_from_layout(
            config,
            chapter,
            fallback_page,
            anchor,
            scroll_history_top,
            layout,
            None,
        )
    }

    /// Install an already verified, worker-prepared horizontal chapter without
    /// reopening the publication on the UI thread.
    pub(crate) fn restore_prepared(
        config: BookConfig,
        chapter: usize,
        fallback_page: usize,
        anchor: Option<&Anchor>,
        prepared: crate::PreparedParleyChapter,
    ) -> Result<Self> {
        // Resolving hidden flows may synchronously reopen other chapters from
        // the live folder. Until those layouts use the same snapshot, reject
        // this path rather than mix publications or block the foreground.
        if config.hidden_flows.enabled || config.hide_nonlinear {
            return Err("This reading layout needs live chapter verification".into());
        }
        let layout = ChapterLayout {
            probe: prepared.into_probe(),
            marker: None,
        };
        Self::restore_from_layout(config, chapter, fallback_page, anchor, None, layout, None)
    }

    /// Restore a chapter and its flow map prepared against the same immutable
    /// folder snapshot. Caller must revalidate the proof before installation.
    pub(crate) fn restore_prepared_folder(
        config: BookConfig,
        chapter: usize,
        fallback_page: usize,
        anchor: Option<&Anchor>,
        prepared: PreparedFolderChapter,
    ) -> Result<Self> {
        Self::restore_prepared_folder_at(config, chapter, fallback_page, anchor, None, prepared)
    }

    pub(crate) fn restore_prepared_folder_at(
        config: BookConfig,
        chapter: usize,
        fallback_page: usize,
        anchor: Option<&Anchor>,
        scroll_history_top: Option<f32>,
        prepared: PreparedFolderChapter,
    ) -> Result<Self> {
        let layout = ChapterLayout {
            probe: prepared.chapter.into_probe(),
            marker: None,
        };
        Self::restore_from_layout(
            config,
            chapter,
            fallback_page,
            anchor,
            scroll_history_top,
            layout,
            Some(prepared.flows),
        )
    }

    fn restore_from_layout(
        mut config: BookConfig,
        chapter: usize,
        fallback_page: usize,
        anchor: Option<&Anchor>,
        scroll_history_top: Option<f32>,
        layout: ChapterLayout,
        prepared_flows: Option<hidden_flows::Resolved>,
    ) -> Result<Self> {
        let start = Instant::now();
        let ChapterLayout {
            mut probe,
            mut marker,
        } = layout;
        // Do not reinterpret a previously saved synthetic notice as a page
        // in real content if a later Reader version supports that format.
        if anchor.is_some_and(|anchor| {
            anchor.revision == crate::revision(crate::epub::UNSUPPORTED_SPINE_NOTICE)
                && probe.page_for(anchor).is_none()
        }) {
            return Err("The unsupported chapter notice is not a reading position".into());
        }
        if anchor
            .is_some_and(|anchor| anchor.raw_caret.is_some() && probe.page_for(anchor).is_none())
        {
            return Err("The raw whitespace position cannot be restored in this layout".into());
        }
        let typography = &mut config.settings.typography;
        if typography.fallback.is_some() {
            // Once opened, each chapter and subsequent reflow use the book's
            // resolved locale independently of the defaults for new books.
            typography.main = probe.main_language;
            typography.fallback = None;
            probe.settings.typography = *typography;
            if let Some(marker) = &mut marker {
                marker.need.settings.typography = *typography;
            }
        }
        let custom_flows = match prepared_flows {
            Some(flows) => flows,
            None => hidden_flows::Resolved::new(&config, &probe, chapter)?,
        };
        if config.hidden_flows.enabled || custom_flows.has_automatic_notes() {
            probe.flow_pages = Some(custom_flows.map(chapter, probe.page_count()));
        }
        let display_anchor = anchor.and_then(|anchor| probe.restore_anchor(anchor));
        let focused_page = display_anchor.as_ref().and_then(|anchor| {
            if probe.page_displays_anchor(fallback_page, anchor) {
                Some(fallback_page)
            } else {
                probe.page_for(anchor)
            }
        });
        // Keep a valid canonical focus while CSS temporarily hides its passage.
        // A real reading motion clears this focus; layout changes alone do not.
        let anchor = anchor.filter(|anchor| {
            if anchor.raw_caret.is_some() {
                probe.page_for(anchor).is_some()
            } else {
                probe.project_anchor(anchor).is_some()
            }
        });
        let page = focused_page.unwrap_or(fallback_page.min(probe.page_count() - 1));
        let scroll_top = (config.scroll && !probe.is_vertical()).then(|| {
            let page_start = probe.page_range(page).start;
            let scroll_end = probe.scroll_end();
            if let Some(top) = scroll_history_top
                && top.is_finite()
                && (0.0..=scroll_end.max(page_start)).contains(&top)
                && probe.page_at(top) == fallback_page
                && display_anchor.as_ref().is_none_or(|anchor| {
                    let range = probe.scroll_range(top);
                    probe.anchor_in(range.clone()).as_ref() == Some(anchor)
                        || probe
                            .anchor_top(anchor)
                            .is_some_and(|at| range.contains(&at))
                })
            {
                return top;
            }
            // An explicit jump can leave a short final page at the top. Keep
            // that saved page on history return and reopen.
            if page == fallback_page && page_start > scroll_end {
                return page_start;
            }
            let top = display_anchor
                .as_ref()
                .and_then(|anchor| probe.anchor_top(anchor))
                .unwrap_or(page_start);
            if config.hidden_flows.enabled {
                top.max(0.0)
            } else {
                top.clamp(0.0, scroll_end)
            }
        });
        let page = scroll_top.map_or(page, |top| probe.page_at(top));
        let frame = capture(&config, &mut probe, chapter, page, scroll_top)?;
        eprintln!(
            "reader first_frame_ready_us={}",
            start.elapsed().as_micros()
        );
        let mut session = Self {
            config,
            chapter,
            probe,
            page,
            quote_marker: marker,
            scroll_top,
            focus_anchor: anchor.cloned(),
            frame,
            error: None,
            adjacent: Vec::new(),
            prefetch: None,
            turns: PageTurns::new(Instant::now()),
            end_attempt: false,
            flow_weights: Vec::new(),
            custom_flows,
            seam: None,
        };
        if session.quote_marker.is_none() {
            session
                .config
                .screen_pages
                .observe(&session.config, &session.probe, chapter);
        }
        session.refresh_flow_weights();
        session.schedule_prefetch();
        Ok(session)
    }

    #[cfg(test)]
    pub(crate) fn turn_for_test(&mut self, direction: isize) -> Result<Change> {
        self.turn(direction)
    }

    #[cfg(test)]
    pub(crate) fn frame_for_test(&self) -> &GrayImage {
        &self.frame
    }

    fn turn(&mut self, direction: isize) -> Result<Change> {
        if let Some(change) = self.turn_spine_seam(direction)? {
            return Ok(change);
        }
        if self.uses_page_flows() {
            return self.turn_in_custom_flow(direction);
        }
        let start = Instant::now();
        let mut crossed_chapter = false;
        let mut cache_hit = false;
        let span = frame_span(&self.config, &self.probe);
        let frame_page = first_frame_page(&self.config, &self.probe, self.page);
        if let Some(page) = frame_page
            .checked_add_signed(direction * span as isize)
            .filter(|page| *page < self.probe.page_count())
        {
            let next = if let Some(index) = self
                .adjacent
                .iter()
                .position(|cached| cached.page == page && cached.scroll_top.is_none())
            {
                cache_hit = true;
                self.adjacent.swap_remove(index).frame
            } else {
                capture(&self.config, &mut self.probe, self.chapter, page, None)?
            };
            let prior = std::mem::replace(&mut self.frame, next);
            self.adjacent
                .retain(|cached| cached.scroll_top.is_none() && cached.page.abs_diff(page) == span);
            self.adjacent.push(AdjacentFrame {
                page: frame_page,
                scroll_top: None,
                frame: prior,
            });
            self.page = page;
        } else if let Some(chapter) = self.adjacent_reading_chapter(direction) {
            let probe = self.config.reading_chapter(chapter)?;
            self.land_at_chapter_edge(probe, chapter, direction)?;
            crossed_chapter = true;
        } else {
            return Ok(Change::None);
        }
        self.focus_anchor = None;
        self.error = None;
        eprintln!(
            "reader turn_frame_ready_us={} chapter_transition={crossed_chapter} cache_hit={cache_hit}",
            start.elapsed().as_micros(),
        );
        Ok(Change::Partial)
    }

    /// The shared boundary page is a source-aware transition between two
    /// ordinary chapter layouts. The following chapter's first page continues
    /// from the exact source range already painted in the boundary page.
    fn turn_spine_seam(&mut self, direction: isize) -> Result<Option<Change>> {
        let Some(state) = self.seam.as_ref().map(|seam| seam.state) else {
            return Ok(None);
        };
        match state {
            SpineSeamState::AtBoundary if direction < 0 => {
                let mut seam = self.seam.take().expect("checked above");
                let frame = match capture(
                    &self.config,
                    &mut self.probe,
                    seam.previous_chapter,
                    seam.previous_page,
                    None,
                ) {
                    Ok(frame) => frame,
                    Err(error) => {
                        self.seam = Some(seam);
                        return Err(error);
                    }
                };
                if let Some(next) = seam.next_probe.take()
                    && seam.next_marker.is_none()
                {
                    self.config.eager_layouts.put(seam.next_chapter, next);
                }
                self.frame = frame;
                self.page = seam.previous_page;
                // Let ordinary pagination restore the previous page below.
                Ok(None)
            }
            SpineSeamState::AtBoundary if direction > 0 => {
                let mut seam = self.seam.take().expect("checked above");
                let mut following = seam
                    .next_probe
                    .take()
                    .ok_or("The following spine layout is unavailable")?;
                let top = seam.boundary.following_offset;
                let page = following.page_at(top);
                let frame = match capture(
                    &self.config,
                    &mut following,
                    seam.next_chapter,
                    page,
                    Some(top),
                ) {
                    Ok(frame) => frame,
                    Err(error) => {
                        seam.next_probe = Some(following);
                        self.seam = Some(seam);
                        return Err(error);
                    }
                };
                seam.previous_marker = self.quote_marker.take();
                self.quote_marker = seam.next_marker.take();
                let previous = std::mem::replace(&mut self.probe, following);
                seam.previous_probe = Some(previous);
                seam.state = SpineSeamState::InFollowingChapter;
                self.chapter = seam.next_chapter;
                self.page = page;
                self.scroll_top = Some(top);
                self.frame = frame;
                self.seam = Some(seam);
                self.adjacent.clear();
                self.focus_anchor = None;
                self.refresh_flow_weights();
                Ok(Some(Change::Partial))
            }
            SpineSeamState::InFollowingChapter => {
                let top = self.scroll_top.unwrap_or_else(|| {
                    self.seam
                        .as_ref()
                        .expect("checked above")
                        .boundary
                        .following_offset
                });
                let offset = self
                    .seam
                    .as_ref()
                    .expect("checked above")
                    .boundary
                    .following_offset;
                let height = self.probe.settings.text_height() as f32;
                if direction < 0 && top <= offset {
                    let mut seam = self.seam.take().expect("checked above");
                    let previous = seam
                        .previous_probe
                        .take()
                        .ok_or("The previous spine layout is unavailable")?;
                    seam.next_marker = self.quote_marker.take();
                    seam.next_probe = Some(std::mem::replace(&mut self.probe, previous));
                    self.chapter = seam.previous_chapter;
                    self.page = seam.previous_page;
                    self.scroll_top = None;
                    self.quote_marker = seam.previous_marker.take();
                    self.frame = seam.frame.clone();
                    seam.state = SpineSeamState::AtBoundary;
                    self.seam = Some(seam);
                    self.adjacent.clear();
                    self.focus_anchor = None;
                    self.refresh_flow_weights();
                    return Ok(Some(Change::Partial));
                }

                if direction < 0 {
                    let next_top = (top - height).max(offset);
                    let page = self.probe.page_at(next_top);
                    let frame = capture(
                        &self.config,
                        &mut self.probe,
                        self.chapter,
                        page,
                        Some(next_top),
                    )?;
                    self.frame = frame;
                    self.page = page;
                    self.scroll_top = Some(next_top);
                    self.focus_anchor = None;
                    self.adjacent.clear();
                    return Ok(Some(Change::Partial));
                }

                let next_top = top + height;
                if next_top <= self.probe.scroll_end() {
                    let page = self.probe.page_at(next_top);
                    let frame = capture(
                        &self.config,
                        &mut self.probe,
                        self.chapter,
                        page,
                        Some(next_top),
                    )?;
                    self.frame = frame;
                    self.page = page;
                    self.scroll_top = Some(next_top);
                    self.focus_anchor = None;
                    self.adjacent.clear();
                    return Ok(Some(Change::Partial));
                }

                let Some(chapter) = self.adjacent_reading_chapter(1) else {
                    return Ok(Some(Change::None));
                };
                let mut seam = self.seam.take().expect("checked above");
                if let Some(previous) = seam.previous_probe.take()
                    && seam.previous_marker.is_none()
                {
                    self.config
                        .eager_layouts
                        .put(seam.previous_chapter, previous);
                }
                self.scroll_top = None;
                let candidate = self.config.reading_chapter(chapter)?;
                self.land_at_chapter_edge(candidate, chapter, 1)?;
                self.focus_anchor = None;
                Ok(Some(Change::Partial))
            }
            _ => Ok(None),
        }
    }

    /// Consecutive nonlinear spine items form one flow. A link may enter it;
    /// ordinary turns then traverse that flow before rejoining linear pages.
    fn adjacent_reading_chapter(&self, direction: isize) -> Option<usize> {
        let mut chapter = self.chapter;
        loop {
            chapter = chapter.checked_add_signed(direction)?;
            if chapter >= self.probe.chapter_count() {
                return None;
            }
            if !self.hides_nonlinear()
                || self.probe.chapter_is_nonlinear(self.chapter)
                || !self.probe.chapter_is_nonlinear(chapter)
            {
                return Some(chapter);
            }
        }
    }

    pub(crate) fn hides_nonlinear(&self) -> bool {
        !self.config.hidden_flows.enabled
            && self.config.hide_nonlinear
            && !self.config.scroll
            && !self.config.facing_pages
            && (self.probe.has_nonlinear_chapters() || self.custom_flows.has_automatic_notes())
    }

    pub(crate) fn request_screen_page_navigation(&mut self) {
        if !self.can_index_document_screen_pages() {
            return;
        }
        self.config.screen_pages.request_navigation();
        if self.probe.screen_page_sources.is_none() {
            // The open chapter predates this on-demand index. The worker must
            // reproduce its page breaks and source revision before publishing it.
            self.probe.screen_page_sources =
                with_storage(|| Ok(screen_pages::ScreenPageSources::read(&self.config)))
                    .ok()
                    .flatten();
        }
    }

    /// Let a visible feature request the bounded whole-book index without
    /// repeating source discovery on every application tick.
    pub(crate) fn request_screen_page_navigation_if_needed(&mut self) {
        if !self.config.screen_pages.requested() {
            self.request_screen_page_navigation();
        }
    }

    pub(crate) fn request_alternative_marker_pages(&mut self, required: bool) {
        self.config.screen_pages.request_markers(required);
        if required
            && self.probe.screen_page_sources.is_none()
            && self.has_exact_local_screen_pages()
            && !self.hides_nonlinear()
        {
            self.probe.screen_page_sources =
                with_storage(|| Ok(screen_pages::ScreenPageSources::read(&self.config)))
                    .ok()
                    .flatten();
        }
    }

    pub(crate) fn request_custom_page_locations(
        &mut self,
        targets: Vec<screen_pages::CustomTarget>,
    ) {
        self.config.screen_pages.request_custom_targets(targets);
    }

    pub(crate) fn jump_to_screen_ordinal(&mut self, ordinal: usize) -> Result<()> {
        if self.quote_marker.is_some() {
            return Err("The current chapter layout is still being prepared".into());
        }
        let sources = with_storage(|| Ok(screen_pages::ScreenPageSources::read(&self.config)))?;
        if sources.is_none() || sources != self.probe.screen_page_sources {
            self.config.screen_pages.reset();
            self.probe.screen_page_sources = None;
            return Err(
                "The book or reading fonts changed. Reopen the book to use document pages.".into(),
            );
        }
        let target = self
            .config
            .screen_pages
            .target(&self.config, &self.probe, self.chapter, self.page, ordinal)
            .ok_or("That screen page is unavailable")?;
        let candidate = if target.chapter == self.chapter {
            None
        } else {
            Some(self.config.reading_chapter(target.chapter)?)
        };
        let provisional = candidate
            .as_ref()
            .is_some_and(|candidate| candidate.marker.is_some());
        let probe = candidate
            .as_ref()
            .map(|candidate| &candidate.probe)
            .unwrap_or(&self.probe);
        let valid = if provisional {
            self.config
                .screen_pages
                .validates_provisional_target(&self.config, probe, target)
        } else {
            self.config
                .screen_pages
                .validates_target(&self.config, probe, target)
        };
        if !valid {
            self.config.screen_pages.reset();
            return Err("The book layout changed. Open Go to page and try again.".into());
        }
        let page = target.page.min(probe.page_count().saturating_sub(1));
        self.go_to_laid_out_page(target.chapter, page, candidate)
    }

    pub(crate) fn jump_to_flow_ordinal(&mut self, flow: usize, ordinal: usize) -> Result<()> {
        if self.quote_marker.is_some() {
            return Err("The current chapter layout is still being prepared".into());
        }
        let sources = with_storage(|| Ok(screen_pages::ScreenPageSources::read(&self.config)))?;
        if sources.is_none() || sources != self.probe.screen_page_sources {
            self.config.screen_pages.reset();
            self.probe.screen_page_sources = None;
            return Err(
                "The book or reading fonts changed. Reopen the book to use flow pages.".into(),
            );
        }
        let target = self
            .config
            .screen_pages
            .target_in_flow(
                &self.config,
                &self.probe,
                self.chapter,
                self.page,
                flow,
                ordinal,
            )
            .ok_or("That page is unavailable in this flow")?;
        let candidate = if target.chapter == self.chapter {
            None
        } else {
            Some(self.config.reading_chapter(target.chapter)?)
        };
        let provisional = candidate
            .as_ref()
            .is_some_and(|candidate| candidate.marker.is_some());
        let probe = candidate
            .as_ref()
            .map(|candidate| &candidate.probe)
            .unwrap_or(&self.probe);
        let valid = if provisional {
            self.config
                .screen_pages
                .validates_provisional_target(&self.config, probe, target)
        } else {
            self.config
                .screen_pages
                .validates_target(&self.config, probe, target)
        };
        if !valid {
            self.config.screen_pages.reset();
            return Err("The book layout changed. Open Go to page and try again.".into());
        }
        let page = target.page.min(probe.page_count().saturating_sub(1));
        self.go_to_laid_out_page(target.chapter, page, candidate)
    }

    pub(crate) fn has_exact_local_screen_pages(&self) -> bool {
        self.quote_marker.is_none() && self.has_local_screen_pages()
    }

    /// Whole-book counts are valid for vertical-text, scroll and facing-page
    /// EPUB layouts. Keep the narrower local-page predicate for controls whose
    /// page motion assumes a single horizontal leaf.
    pub(crate) fn can_index_document_screen_pages(&self) -> bool {
        self.quote_marker.is_none() && !self.hides_nonlinear()
    }

    pub(crate) fn has_local_screen_pages(&self) -> bool {
        !self.config.scroll
            && !self.config.facing_pages
            && !self.probe.is_vertical()
            && !self.uses_page_flows()
    }

    pub(crate) fn whole_book_screen_pages(&self) -> Option<(usize, usize)> {
        if self.quote_marker.is_some() {
            return None;
        }
        self.config
            .screen_pages
            .position(&self.config, &self.probe, self.chapter, self.page)
    }

    pub(crate) fn whole_book_flow_position(&self) -> Option<(usize, usize, usize)> {
        if self.quote_marker.is_some() {
            return None;
        }
        self.config
            .screen_pages
            .flow_position(&self.config, &self.probe, self.chapter, self.page)
    }

    pub(crate) fn whole_book_flow_count(&self, flow: usize) -> Option<usize> {
        if self.quote_marker.is_some() {
            return None;
        }
        self.config.screen_pages.flow_count(
            &self.config,
            &self.probe,
            self.chapter,
            self.page,
            flow,
        )
    }

    pub(crate) fn whole_book_flow_position_for_screen_ordinal(
        &self,
        ordinal: usize,
    ) -> Option<(usize, usize, usize)> {
        if self.quote_marker.is_some() {
            return None;
        }
        self.config.screen_pages.flow_position_for_ordinal(
            &self.config,
            &self.probe,
            self.chapter,
            self.page,
            ordinal,
        )
    }

    pub(crate) fn whole_book_flow_marker_ordinals(
        &self,
        flow: usize,
    ) -> Option<(Vec<usize>, usize)> {
        if self.quote_marker.is_some() {
            return None;
        }
        self.config.screen_pages.flow_marker_ordinals(
            &self.config,
            &self.probe,
            self.chapter,
            self.page,
            flow,
        )
    }

    pub(crate) fn whole_book_screen_position(
        &self,
        chapter: usize,
        page: usize,
    ) -> Option<(usize, usize)> {
        if self.quote_marker.is_some() {
            return None;
        }
        self.config.screen_pages.position_in_chapter(
            &self.config,
            &self.probe,
            self.chapter,
            chapter,
            page,
        )
    }

    pub(crate) fn screen_page_location(&self, ordinal: usize) -> Option<(usize, usize)> {
        if self.quote_marker.is_some() {
            return None;
        }
        let target = self.config.screen_pages.target(
            &self.config,
            &self.probe,
            self.chapter,
            self.page,
            ordinal,
        )?;
        Some((target.chapter, target.page))
    }

    pub(crate) fn whole_book_publisher_markers(
        &self,
        allow_depth: impl Fn(usize) -> bool,
    ) -> Option<(Vec<usize>, usize)> {
        if self.quote_marker.is_some() {
            return None;
        }
        self.config.screen_pages.publisher_markers(
            &self.config,
            &self.probe,
            self.chapter,
            self.page,
            allow_depth,
        )
    }

    pub(crate) fn whole_book_publisher_locations(
        &self,
        allow_depth: impl Fn(usize) -> bool,
    ) -> Option<screen_pages::AlternativeLocations> {
        if self.quote_marker.is_some() {
            return None;
        }
        self.config.screen_pages.publisher_locations(
            &self.config,
            &self.probe,
            self.chapter,
            self.page,
            allow_depth,
        )
    }

    pub(crate) fn whole_book_alternative_locations(
        &self,
        entries: &[crate::generated_contents::OutlineEntry],
        allow_depth: impl Fn(usize) -> bool,
    ) -> Option<screen_pages::AlternativeLocations> {
        if self.quote_marker.is_some() {
            return None;
        }
        self.config.screen_pages.alternative_locations(
            &self.config,
            &self.probe,
            self.chapter,
            self.page,
            entries,
            allow_depth,
        )
    }

    pub(crate) fn whole_book_custom_locations(
        &self,
        targets: &[screen_pages::CustomTarget],
    ) -> Option<screen_pages::CustomLocations> {
        if self.quote_marker.is_some() {
            return None;
        }
        self.config.screen_pages.custom_locations(
            &self.config,
            &self.probe,
            self.chapter,
            self.page,
            targets,
        )
    }

    pub(crate) fn progress_weights(&self) -> &[u64] {
        if self.hides_nonlinear() || self.uses_page_flows() {
            &self.flow_weights
        } else {
            self.config
                .chapter_offsets
                .get()
                .map(Vec::as_slice)
                .unwrap_or_default()
        }
    }

    pub(crate) fn set_hide_nonlinear(&mut self, enabled: bool) -> Result<()> {
        if self.config.hide_nonlinear != enabled && self.config.can_separate_note_flows() {
            let config = BookConfig {
                hide_nonlinear: enabled,
                screen_pages: Default::default(),
                eager_layouts: Default::default(),
                ..self.config.clone()
            };
            *self = Self::restore(config, self.chapter, self.page, self.anchor().as_ref())?;
            return Ok(());
        }
        if self.config.hide_nonlinear != enabled {
            self.config.screen_pages.reset();
            self.config.eager_layouts = Default::default();
        }
        self.config.hide_nonlinear = enabled;
        self.pause_turns();
        self.refresh_flow_weights();
        Ok(())
    }

    fn refresh_flow_weights(&mut self) {
        self.flow_weights.clear();
        if self.uses_page_flows() {
            self.flow_weights = self.custom_weights();
            return;
        }
        if !self.hides_nonlinear() {
            return;
        }
        let hidden = self.probe.chapter_is_nonlinear(self.chapter);
        let mut start = self.chapter;
        let mut end = self.chapter + 1;
        if hidden {
            while start > 0 && self.probe.chapter_is_nonlinear(start - 1) {
                start -= 1;
            }
            while end < self.probe.chapter_count() && self.probe.chapter_is_nonlinear(end) {
                end += 1;
            }
        }
        let weights = self
            .config
            .chapter_offsets
            .get()
            .map(Vec::as_slice)
            .unwrap_or_default();
        let mut total = 0;
        self.flow_weights.push(0);
        for (chapter, span) in weights.windows(2).enumerate() {
            let belongs_to_flow = if hidden {
                (start..end).contains(&chapter)
            } else {
                !self.probe.chapter_is_nonlinear(chapter)
            };
            if belongs_to_flow {
                total += span[1] - span[0];
            }
            self.flow_weights.push(total);
        }
    }

    fn present_page_turns(&mut self, now: Instant) -> Change {
        let pending = self.turns.take_due(now);
        if pending.is_empty() {
            return Change::None;
        }
        let count = pending.len();
        let previous = (self.chapter, self.page, self.scroll_top);
        let mut change = Change::None;
        for motion in pending {
            let forward = match motion {
                ReadingMotion::Page(direction) => direction > 0,
                ReadingMotion::Pixels(distance) | ReadingMotion::AutoPixels(distance) => {
                    distance > 0.0
                }
            };
            let before = (self.chapter, self.page, self.scroll_top);
            let mut overlap = 0;
            let mut show_overlap_marker = false;
            let result = match (motion, self.scroll_top) {
                (ReadingMotion::Page(direction), Some(top))
                    if self.config.scroll || self.uses_page_flows() =>
                {
                    let distance = (self.config.settings.text_height() as f32 - 90.0).max(1.0);
                    let (distance, height) = self.scroll_page_distance(direction as f32 * distance);
                    overlap = height;
                    show_overlap_marker = true;
                    self.scroll(top, distance)
                }
                (ReadingMotion::Page(direction), Some(_)) => self.turn(direction),
                (ReadingMotion::Page(direction), None) => self.turn(direction),
                (ReadingMotion::Pixels(distance), Some(top))
                    if self.config.scroll || self.uses_page_flows() =>
                {
                    self.scroll(top, distance)
                }
                (ReadingMotion::AutoPixels(distance), Some(top))
                    if self.config.scroll || self.uses_page_flows() =>
                {
                    let viewport = (self.config.settings.text_height() as f32 - 90.0).max(1.0);
                    show_overlap_marker = distance.abs() >= viewport - 0.01;
                    let (distance, height) = self.scroll_page_distance(distance);
                    overlap = height;
                    self.scroll(top, distance)
                }
                (ReadingMotion::Pixels(_), None) => continue,
                (ReadingMotion::AutoPixels(_), None) => continue,
                (ReadingMotion::Pixels(_), Some(_)) | (ReadingMotion::AutoPixels(_), Some(_)) => {
                    continue;
                }
            };
            let near_end = before.2.is_some_and(|top| {
                top > (self.probe.scroll_end() - self.frame.height as f32 / 2.0).max(0.0)
            });
            if show_overlap_marker
                && !near_end
                && overlap > 0
                && self.chapter == before.0
                && self.scroll_top != before.2
                && matches!(result, Ok(Change::Partial))
            {
                self.paint_page_overlap_indicator(forward, overlap);
            }
            self.end_attempt = forward && matches!(result, Ok(Change::None));
            match result {
                Ok(Change::Partial) => change = Change::Partial,
                Ok(_) => {}
                Err(error) => {
                    eprintln!("reader could not turn the page: {error}");
                    self.error = Some("Could not open that page".into());
                    change = Change::Partial;
                    break;
                }
            }
        }
        if previous == (self.chapter, self.page, self.scroll_top) && self.error.is_none() {
            change = Change::None;
        }
        if change == Change::Partial {
            self.turns.next_refresh = Instant::now() + PAGE_REFRESH_GAP;
            eprintln!(
                "reader page refresh chapter={} page={} input_count={count}",
                self.chapter + 1,
                self.page + 1
            );
        }
        self.schedule_prefetch();
        change
    }

    fn scroll_page_distance(&self, distance: f32) -> (f32, u32) {
        let settings = self.config.settings;
        if !settings.page_overlap_enabled || !distance.is_finite() {
            return (distance, 0);
        }
        let overlap = settings.page_overlap_height();
        if overlap <= 0.0 || distance.abs() <= overlap {
            return (distance, 0);
        }
        let adjusted = distance.signum() * (distance.abs() - overlap);
        (adjusted, overlap.round() as u32)
    }

    fn paint_page_overlap_indicator(&mut self, forward: bool, height: u32) {
        paint_page_overlap(
            &mut self.frame,
            forward,
            height,
            self.config.settings.page_overlap_style,
        );
    }

    pub(crate) fn reflow(&mut self, settings: Settings) -> Result<()> {
        if (Settings {
            page_overlap_enabled: settings.page_overlap_enabled,
            page_overlap_lines: settings.page_overlap_lines,
            page_overlap_style: settings.page_overlap_style,
            font_gamma_index: settings.font_gamma_index,
            text_contrast: settings.text_contrast,
            ..self.config.settings
        }) == settings
            && settings != self.config.settings
        {
            let previous = self.probe.settings;
            self.probe.settings = Settings {
                page_overlap_enabled: settings.page_overlap_enabled,
                page_overlap_lines: settings.page_overlap_lines,
                page_overlap_style: settings.page_overlap_style,
                font_gamma_index: settings.font_gamma_index,
                text_contrast: settings.text_contrast,
                ..previous
            };
            let frame = match capture(
                &self.config,
                &mut self.probe,
                self.chapter,
                self.page,
                self.scroll_top,
            ) {
                Ok(frame) => frame,
                Err(error) => {
                    self.probe.settings = previous;
                    return Err(error);
                }
            };
            self.config.settings = settings;
            self.config.eager_layouts = Default::default();
            if let Some(marker) = &mut self.quote_marker {
                marker.need.settings = self.probe.settings;
            }
            self.frame = frame;
            self.adjacent.clear();
            self.schedule_prefetch();
            return Ok(());
        }
        if (Settings {
            invert_night_images: settings.invert_night_images,
            link_vertical_margins: settings.link_vertical_margins,
            ..self.config.settings
        }) == settings
        {
            if self.config.settings != settings {
                self.config.eager_layouts = Default::default();
            }
            self.config.settings.invert_night_images = settings.invert_night_images;
            self.probe.settings.invert_night_images = settings.invert_night_images;
            self.config.settings.link_vertical_margins = settings.link_vertical_margins;
            self.probe.settings.link_vertical_margins = settings.link_vertical_margins;
            if let Some(marker) = &mut self.quote_marker {
                marker.need.settings = self.probe.settings;
            }
            return Ok(());
        }
        let anchor = self.anchor();
        let mut config = self.config.clone();
        config.settings = settings;
        config.prepare_page_layout(&self.config);
        *self = Self::restore(config, self.chapter, self.page, anchor.as_ref())?;
        Ok(())
    }

    pub(crate) fn page_turn_pending(&self) -> bool {
        self.turns.deadline().is_some()
    }

    /// Prepare a resized session without replacing the frame or reading position.
    /// The runtime can commit it after its new canvas and the panel both accept it.
    #[allow(dead_code)] // The first caller will be the negotiated viewport runtime.
    pub(crate) fn prepare_viewport(&self, viewport: ReadingViewport) -> Result<Self> {
        let anchor = self
            .anchor()
            .ok_or("The current reading position is unavailable")?;
        let mut config = self.config.clone();
        config.viewport = viewport;
        config.settings.width = viewport.dimensions().0;
        config.settings.height =
            viewport.document_height(self.config.settings.height == self.config.viewport.height);
        // Counts and sample positions came from the old geometry. A failed
        // attempt must leave the currently visible session's cache untouched.
        config.prepare_page_layout(&self.config);
        let candidate = Self::restore(config, self.chapter, self.page, Some(&anchor))?;
        if candidate.probe.is_vertical() != self.probe.is_vertical() {
            return Err("The new viewport could not keep this chapter's writing mode".into());
        }
        let preserved = if candidate.probe.is_vertical() {
            // Vertical columns use a logical page axis independent of screen y.
            candidate.probe.page_for(&anchor) == Some(candidate.page)
        } else {
            candidate.probe.anchor_top(&anchor).is_some_and(|top| {
                candidate
                    .visible_columns()
                    .any(|(visible, _)| visible.contains(&top))
            })
        };
        if !preserved || candidate.anchor().as_ref() != Some(&anchor) {
            return Err("The new reading layout could not keep the current position".into());
        }
        Ok(candidate)
    }

    pub(crate) fn set_fonts(
        &mut self,
        fonts: Vec<PathBuf>,
        font_roles: crate::FontRoles,
    ) -> Result<()> {
        let mut config = self.config.clone();
        config.fonts = fonts;
        config.font_roles = font_roles;
        config.prepare_page_layout(&self.config);
        let anchor = self.anchor();
        let candidate = Self::restore(config, self.chapter, self.page, anchor.as_ref())?;
        if anchor.is_some() && candidate.anchor() != anchor {
            return Err("The selected font could not keep the current reading position".into());
        }
        *self = candidate;
        Ok(())
    }

    pub(crate) fn set_scroll(&mut self, scroll: bool) -> Result<()> {
        self.set_scroll_and_header(scroll, self.config.settings.status_header_height)
    }

    pub(crate) fn set_scroll_and_header(
        &mut self,
        scroll: bool,
        status_header_height: u32,
    ) -> Result<()> {
        if scroll && self.probe.is_vertical() {
            return Err("Vertical EPUB chapters use page turns".into());
        }
        let anchor = self.anchor();
        // Keep the top of the view, as KOReader does: entering scroll mode starts at the
        // top of the page that was showing, not at its first text line (which sits below
        // any top spacing); an existing scroll position is kept as it is.
        let view_top = if self.is_continuous() {
            self.scroll_history_top()
        } else if scroll && !self.probe.is_vertical() {
            Some(self.probe.page_range(self.page).start)
        } else {
            None
        };
        let mut config = self.config.clone();
        config.scroll = scroll;
        config.settings.status_header_height = status_header_height;
        config.prepare_page_layout(&self.config);
        *self = Self::restore_with_scroll_top(
            config,
            self.chapter,
            self.page,
            anchor.as_ref(),
            view_top,
        )?;
        Ok(())
    }

    pub(crate) fn set_status_header_height(&mut self, status_header_height: u32) -> Result<()> {
        if self.config.settings.status_header_height == status_header_height {
            return Ok(());
        }
        let anchor = self.anchor();
        let mut config = self.config.clone();
        config.settings.status_header_height = status_header_height;
        config.prepare_page_layout(&self.config);
        *self = Self::restore(config, self.chapter, self.page, anchor.as_ref())?;
        Ok(())
    }

    pub(crate) fn set_facing_pages(&mut self, facing_pages: bool) -> Result<()> {
        if self.config.facing_pages == facing_pages {
            return Ok(());
        }
        if facing_pages && (self.config.scroll || self.probe.is_vertical()) {
            return Err("Two pages require horizontal text in page-turn mode".into());
        }
        let mut config = self.config.clone();
        config.facing_pages = facing_pages;
        config.prepare_page_layout(&self.config);
        let next = Self::restore(config, self.chapter, self.page, self.anchor().as_ref())?;
        if facing_pages && !next.uses_facing_pages() {
            return Err("Two-page layout is unavailable for this chapter".into());
        }
        *self = next;
        Ok(())
    }

    pub(crate) fn has_page_error(&self) -> bool {
        self.error.is_some()
    }

    pub(crate) fn frame_height(&self) -> u32 {
        self.frame.height
    }

    pub(crate) fn paged_frame_ready(&self) -> bool {
        !self.is_continuous() && self.error.is_none()
    }

    pub(crate) fn first_visible_page(&self) -> usize {
        first_frame_page(&self.config, &self.probe, self.page)
    }

    pub(crate) fn last_visible_page(&self) -> usize {
        frame_columns(&self.config, &self.probe, self.page)
            .map(|(page, _)| page)
            .max()
            .unwrap_or(self.page)
    }

    pub(crate) fn uses_facing_pages(&self) -> bool {
        frame_span(&self.config, &self.probe) == 2
    }

    pub(crate) fn go_to_page(&mut self, chapter: usize, page: usize) -> Result<()> {
        let next = Self::restore(self.config.clone(), chapter, page, None)?;
        if page >= next.probe.page_count() {
            return Err("That page is outside the chapter".into());
        }
        let previous = std::mem::replace(self, next);
        if previous.chapter != chapter {
            previous
                .config
                .eager_layouts
                .put(previous.chapter, previous.probe);
        }
        Ok(())
    }

    pub(crate) fn visible_end(&self) -> f32 {
        if let Some(pages) = &self.probe.in_page_notes {
            return pages
                .iter()
                .take(self.last_visible_page() + 1)
                .rev()
                .find_map(|page| {
                    page.parts
                        .first()
                        .filter(|part| part.y == 0)
                        .map(|part| part.source.end)
                })
                .unwrap_or(0.0);
        }
        self.visible_columns()
            .map(|(range, _)| range.end)
            .fold(0.0, f32::max)
    }

    /// KOReader refreshes when image coverage is large enough or changes
    /// substantially from the page that was just left.
    pub(crate) fn page_image_coverage(&self) -> f32 {
        let mut per_page: Vec<((usize, usize), f32)> = Vec::new();
        for part in self.visible_parts() {
            let Some(probe) = self.probe_for_chapter(part.chapter) else {
                continue;
            };
            let coverage = match &probe.renderer {
                crate::Renderer::Parley(layout) => {
                    layout.visible_picture_coverage(part.range, probe.settings)
                }
                crate::Renderer::Vertical(layout) => {
                    layout.visible_picture_coverage(part.range, probe.settings)
                }
                crate::Renderer::Blitz(_) => continue,
            };
            if let Some((_, total)) = per_page
                .iter_mut()
                .find(|((chapter, page), _)| *chapter == part.chapter && *page == part.page)
            {
                *total += coverage;
            } else {
                per_page.push(((part.chapter, part.page), coverage));
            }
        }

        if per_page.is_empty() {
            return 0.0;
        }
        let visible_pages = if self.seam.is_some() {
            1
        } else {
            per_page.len()
        };
        per_page.iter().map(|(_, coverage)| *coverage).sum::<f32>() / visible_pages as f32
    }

    /// The body text range of each leaf on screen. Note bands follow the body part, so
    /// search boundaries use only the first part of each leaf.
    fn search_columns(&self) -> Vec<(usize, Range<f32>)> {
        if self.probe.in_page_notes.is_some() {
            return frame_columns(&self.config, &self.probe, self.page)
                .filter_map(|(column, _)| {
                    self.probe
                        .page_parts(column)
                        .next()
                        .map(|(range, _)| (self.chapter, range))
                })
                .collect();
        }
        self.visible_parts()
            .into_iter()
            .map(|part| (part.chapter, part.range))
            .collect()
    }

    pub(crate) fn visible_columns(&self) -> impl Iterator<Item = (Range<f32>, u32)> + '_ {
        self.visible_parts()
            .into_iter()
            .map(|part| (part.range, part.x))
    }

    pub(crate) fn visible_parts(&self) -> Vec<VisiblePart> {
        if let Some(seam) = self
            .seam
            .as_ref()
            .filter(|seam| seam.state == SpineSeamState::AtBoundary)
        {
            return vec![
                VisiblePart {
                    chapter: seam.boundary.previous.chapter,
                    page: seam.boundary.previous.page,
                    range: seam.boundary.previous.range.clone(),
                    x: 0,
                    y: seam.boundary.previous.y,
                },
                VisiblePart {
                    chapter: seam.boundary.following.chapter,
                    page: seam.boundary.following.page,
                    range: seam.boundary.following.range.clone(),
                    x: 0,
                    y: seam.boundary.following.y,
                },
            ];
        }
        if self.probe.in_page_notes.is_some() {
            // Every leaf on screen keeps its own horizontal origin, as in the ordinary path.
            return frame_columns(&self.config, &self.probe, self.page)
                .flat_map(|(column, x)| {
                    self.probe
                        .page_parts(column)
                        .map(move |(range, y)| VisiblePart {
                            chapter: self.chapter,
                            page: column,
                            range,
                            x,
                            y,
                        })
                })
                .collect();
        }
        if let Some(top) = self.scroll_top
            && self.probe.flow_pages.is_some()
        {
            return hidden_flows::scroll_parts(&self.probe, top);
        }
        frame_columns(&self.config, &self.probe, self.page)
            .map(|(page, x)| {
                let range = self.scroll_top.map_or_else(
                    || self.probe.page_range(page),
                    |top| self.probe.scroll_range(top),
                );
                VisiblePart {
                    chapter: self.chapter,
                    page,
                    range,
                    x,
                    y: 0,
                }
            })
            .collect()
    }

    pub(crate) fn probe_for_chapter(&self, chapter: usize) -> Option<&Probe> {
        if chapter == self.chapter {
            return Some(&self.probe);
        }
        let seam = self.seam.as_ref()?;
        if chapter == seam.previous_chapter {
            return seam.previous_probe.as_ref();
        }
        if chapter == seam.next_chapter {
            return seam.next_probe.as_ref();
        }
        None
    }

    fn column_at(&self, x: f32, y: f32) -> Option<(&Probe, Range<f32>, f32, f32)> {
        // A foreign note owns its entire band, including blank margins.
        // Never interpret a touch behind that band as host-chapter text.
        if self.visible_parts().iter().any(|part| {
            self.probe_for_chapter(part.chapter)
                .is_some_and(|probe| probe.foreign_band_at(part.page, x, y).is_some())
        }) {
            return None;
        }
        if self.probe.is_vertical() {
            let settings = self.probe.settings;
            let columns = settings.text_columns();
            let rows =
                settings.top_margin() as f32..(settings.height - settings.bottom_margin()) as f32;
            return ((columns.start as f32..columns.end as f32).contains(&x) && rows.contains(&y))
                .then(|| (&self.probe, self.probe.page_range(self.page), x, y));
        }
        self.visible_parts().into_iter().find_map(|part| {
            let relative = x - part.x as f32;
            let top = part.y as f32 + self.probe.settings.top_margin() as f32;
            let bottom = top + part.range.end - part.range.start;
            (0.0..self.probe.settings.width as f32)
                .contains(&relative)
                .then_some(())
                .filter(|_| y >= top && y < bottom)
                .and_then(|_| {
                    self.probe_for_chapter(part.chapter)
                        .map(|probe| (probe, part.range, relative, y - part.y as f32))
                })
        })
    }

    pub(crate) fn word_at(&self, x: f32, y: f32) -> Option<TextSelection> {
        if let Some(band) = self.probe.foreign_band_at(self.page, x, y) {
            let (x, y) = band.coordinates(self.page, x, y)?;
            return band.layout.note_word_at(x, y);
        }
        let (probe, range, x, y) = self.column_at(x, y)?;
        probe.word_in(range, x, y)
    }

    /// Include the saved selection, the newly touched word and the intervening source.
    pub(crate) fn extend_saved_quote(
        &self,
        saved: &TextSelection,
        word: &TextSelection,
    ) -> Result<TextSelection> {
        let anchors = [&saved.start, &saved.end, &word.start, &word.end];
        if anchors.iter().any(|anchor| anchor.raw_caret.is_some()) {
            let compare = |a: &Anchor, b: &Anchor| -> Option<std::cmp::Ordering> {
                let a_chapter = self.probe.chapter_index(&a.chapter)?;
                let b_chapter = self.probe.chapter_index(&b.chapter)?;
                let verify = |anchor: &Anchor, chapter: usize| {
                    let loaded;
                    let probe = if chapter == self.chapter {
                        &self.probe
                    } else {
                        loaded = self.config.chapter(chapter).ok()?;
                        &loaded
                    };
                    if let Some(caret) = &anchor.raw_caret {
                        let mut canonical = anchor.clone();
                        canonical.raw_caret = None;
                        probe.validate_raw_whitespace_anchor(
                            &crate::source::raw_whitespace::RawAnchor {
                                canonical,
                                caret: caret.clone(),
                            },
                        )?;
                    } else {
                        probe.project_anchor(anchor)?;
                    }
                    Some(())
                };
                if a_chapter != b_chapter {
                    verify(a, a_chapter)?;
                    verify(b, b_chapter)?;
                    return Some(a_chapter.cmp(&b_chapter));
                }
                if a_chapter == self.chapter {
                    self.probe.compare_text_anchors(a, b)
                } else {
                    self.config
                        .chapter(a_chapter)
                        .ok()?
                        .compare_text_anchors(a, b)
                }
            };
            let start_order = compare(&saved.start, &word.start)
                .ok_or("These raw selection positions cannot be compared safely")?;
            let end_order = compare(&saved.end, &word.end)
                .ok_or("These raw selection positions cannot be compared safely")?;
            let start = if start_order.is_le() {
                &saved.start
            } else {
                &word.start
            };
            let end = if end_order.is_ge() {
                &saved.end
            } else {
                &word.end
            };
            return self.collect_anchored_quote(start, end, true);
        }
        if let Some(band) = self.probe.foreign_note_bands.iter().find(|band| {
            anchors
                .iter()
                .any(|anchor| band.layout.note_contains_anchor(anchor))
        }) {
            let in_note = anchors.map(|anchor| band.layout.note_contains_anchor(anchor));
            if in_note.iter().any(|inside| *inside) {
                if !in_note.iter().all(|inside| *inside) {
                    return Err("Selection cannot cross between the note and page text".into());
                }
                let start = if (saved.start.block, saved.start.offset)
                    <= (word.start.block, word.start.offset)
                {
                    &saved.start
                } else {
                    &word.start
                };
                let end =
                    if (saved.end.block, saved.end.offset) >= (word.end.block, word.end.offset) {
                        &saved.end
                    } else {
                        &word.end
                    };
                return band
                    .layout
                    .note_select_range(start, end)
                    .ok_or_else(|| "The note selection no longer resolves".into());
            }
        }
        let order = |anchor: &Anchor| -> Result<(usize, usize, usize)> {
            let chapter = self
                .probe
                .chapter_index(&anchor.chapter)
                .ok_or("The saved section is unavailable")?;
            Ok((chapter, anchor.block, anchor.offset))
        };
        let start = if order(&saved.start)? <= order(&word.start)? {
            &saved.start
        } else {
            &word.start
        };
        let end = if order(&saved.end)? >= order(&word.end)? {
            &saved.end
        } else {
            &word.end
        };
        self.rendered_quote(start, end)
    }

    /// KOReader saves a highlight extended to its sentence segment: the
    /// opening and closing punctuation around a selection that starts a
    /// sentence (`extendXPointersToSentenceSegment`).
    pub(crate) fn sentence_segment_quote(
        &self,
        selection: &TextSelection,
    ) -> Option<TextSelection> {
        let (start, end) = (&selection.start, &selection.end);
        if start.illustration.is_some()
            || end.illustration.is_some()
            || start.chapter != end.chapter
            || start.chapter != self.probe.chapter
            || self.probe.foreign_band_for_anchors(start, end).is_some()
        {
            return None;
        }
        let text = |key: usize| {
            self.probe
                .source
                .blocks
                .iter()
                .find(|block| block.key == key)
                .map(|block| block.text.as_str())
        };
        let (first, last) = crate::sentence_segment::extend(
            text(start.block)?,
            start.offset,
            text(end.block)?,
            end.offset,
        )?;
        let start = self.probe.anchor(start.block, first);
        let end = self.probe.anchor(end.block, last);
        self.rendered_quote(&start, &end).ok()
    }

    pub(crate) fn rendered_quote(&self, start: &Anchor, end: &Anchor) -> Result<TextSelection> {
        if let Some(band) = self.probe.foreign_band_for_anchors(start, end) {
            return band
                .layout
                .note_select_range(start, end)
                .ok_or_else(|| "The note selection no longer resolves".into());
        }
        self.collect_anchored_quote(start, end, false)
    }

    pub(crate) fn anchored_quote(&self, start: &Anchor, end: &Anchor) -> Result<TextSelection> {
        if let Some(band) = self.probe.foreign_band_for_anchors(start, end) {
            return band
                .layout
                .note_select_range(start, end)
                .ok_or_else(|| "The note selection no longer resolves".into());
        }
        self.collect_anchored_quote(start, end, true)
    }

    pub(crate) fn ensure_supported_quote_span(&self, start: &Anchor, end: &Anchor) -> Result<()> {
        let first = self
            .probe
            .chapter_index(&start.chapter)
            .ok_or("The saved section is unavailable")?;
        let last = self
            .probe
            .chapters
            .iter()
            .rposition(|chapter| chapter.href == end.chapter)
            .ok_or("The saved section is unavailable")?;
        let chapters = self
            .probe
            .chapters
            .get(first..=last)
            .ok_or("The passage endpoints are out of order")?;
        if chapters.iter().any(|chapter| chapter.unsupported) {
            return Err("A passage cannot include an unsupported chapter notice".into());
        }
        Ok(())
    }

    fn collect_anchored_quote(
        &self,
        start: &Anchor,
        end: &Anchor,
        canonical: bool,
    ) -> Result<TextSelection> {
        self.ensure_supported_quote_span(start, end)?;
        if start.raw_caret.is_some() || end.raw_caret.is_some() {
            let first = self
                .probe
                .chapter_index(&start.chapter)
                .ok_or("The saved section is unavailable")?;
            let last = self
                .probe
                .chapter_index(&end.chapter)
                .ok_or("The saved section is unavailable")?;
            if first > last || start.book != end.book {
                return Err("The passage endpoints are out of order".into());
            }
            if first == last {
                let loaded;
                let probe = if first == self.chapter {
                    &self.probe
                } else {
                    loaded = self.config.chapter(first)?;
                    &loaded
                };
                let selection = probe
                    .select_raw_anchors(start, end)
                    .ok_or("The raw whitespace selection cannot be resolved safely")?;
                if selection.text.len() > crate::library::MAX_HIGHLIGHT_TEXT_BYTES {
                    return Err("This selection exceeds the saved highlight size limit".into());
                }
                return Ok(selection);
            }
            let mut text = String::new();
            for index in first..=last {
                let loaded;
                let probe = if index == self.chapter {
                    &self.probe
                } else {
                    loaded = self.config.chapter(index)?;
                    &loaded
                };
                let fragment = probe
                    .raw_chapter_fragment(start, end)
                    .ok_or("A raw selection section cannot be resolved safely")?;
                let joins = self
                    .probe
                    .odt_continued_before
                    .get(index)
                    .copied()
                    .unwrap_or(false);
                let extra = usize::from(!text.is_empty() && !joins);
                if text
                    .len()
                    .saturating_add(extra)
                    .saturating_add(fragment.text.len())
                    > crate::library::MAX_HIGHLIGHT_TEXT_BYTES
                {
                    return Err("This selection exceeds the saved highlight size limit".into());
                }
                if extra != 0 {
                    text.push('\n');
                }
                text.push_str(&fragment.text);
            }
            if text.trim().is_empty() {
                return Err("The passage is empty".into());
            }
            return Ok(TextSelection {
                start: start.clone(),
                end: end.clone(),
                text,
            });
        }
        if start.illustration.is_some() || end.illustration.is_some() {
            if start.illustration.is_none()
                || start.illustration != end.illustration
                || start.chapter != end.chapter
                || start.block != end.block
                || start.offset != end.offset
            {
                return Err("The illustrated formula selection no longer resolves".into());
            }
            let chapter = self
                .probe
                .chapter_index(&start.chapter)
                .ok_or("The saved section is unavailable")?;
            let loaded;
            let probe = if chapter == self.chapter {
                &self.probe
            } else {
                loaded = self.config.chapter(chapter)?;
                &loaded
            };
            return if canonical {
                probe
                    .select_source_range(start, end)
                    .ok_or_else(|| "The formula selection no longer resolves".into())
            } else {
                probe
                    .select_range(start, end)
                    .ok_or_else(|| "The formula selection no longer resolves".into())
            };
        }
        let first = self
            .probe
            .chapter_index(&start.chapter)
            .ok_or("The saved section is unavailable")?;
        let last = self
            .probe
            .chapter_index(&end.chapter)
            .ok_or("The saved section is unavailable")?;
        if (first, start.block, start.offset) >= (last, end.block, end.offset) {
            return Err("The passage endpoints are out of order".into());
        }
        let mut text = String::new();
        for index in first..=last {
            let loaded;
            let probe = if index == self.chapter {
                &self.probe
            } else {
                loaded = self.config.chapter(index)?;
                &loaded
            };
            let part = if canonical {
                probe.select_source_range(start, end)
            } else {
                probe.select_range(start, end)
            };
            if let Some(part) = part {
                let joins_paragraph = self
                    .probe
                    .odt_continued_before
                    .get(index)
                    .copied()
                    .unwrap_or(false);
                let extra = usize::from(!text.is_empty() && !joins_paragraph);
                if text.len() + extra + part.text.len() > crate::library::MAX_HIGHLIGHT_TEXT_BYTES {
                    return Err("This selection exceeds the saved highlight size limit".into());
                }
                if extra != 0 {
                    text.push('\n');
                }
                text.push_str(&part.text);
            } else if probe.has_raw_layout() {
                return Err("A selection spanning raw text cannot be resolved safely".into());
            } else if index == last
                && index != first
                && probe
                    .anchor_in(probe.page_range(0))
                    .is_none_or(|first_text| {
                        (end.block, end.offset) <= (first_text.block, first_text.offset)
                    })
            {
                // The end sits at or before the last chapter's first text: the passage
                // ends with the previous chapter (a boundary shrunk back across the edge).
            } else if index == first || index == last {
                if canonical || probe.select_source_range(start, end).is_none() {
                    return Err("The saved selection no longer resolves in this edition".into());
                }
            }
        }
        if text.trim().is_empty() {
            return Err("The passage is hidden by the current stylesheet".into());
        }
        Ok(TextSelection {
            start: start.clone(),
            end: end.clone(),
            text,
        })
    }

    pub(crate) fn highlight_rects(&self, selection: &TextSelection) -> Vec<HighlightRect> {
        if selection.start.chapter != selection.end.chapter
            && (selection.start.raw_caret.is_some() || selection.end.raw_caret.is_some())
        {
            let Ok(verified) = self.anchored_quote(&selection.start, &selection.end) else {
                return Vec::new();
            };
            if verified != *selection {
                return Vec::new();
            }
            let Some(fragment) = self
                .probe
                .raw_chapter_fragment(&selection.start, &selection.end)
            else {
                return Vec::new();
            };
            return self
                .visible_parts()
                .into_iter()
                .flat_map(|part| {
                    self.probe_for_chapter(part.chapter)
                        .map(|probe| probe.selection_rects_in(part.range, &fragment))
                        .unwrap_or_default()
                        .into_iter()
                        .map(move |mut rect| {
                            rect.x += part.x as i32;
                            rect.y += part.y as i32;
                            rect
                        })
                })
                .collect();
        }
        let mut rects: Vec<_> = self
            .visible_parts()
            .into_iter()
            .flat_map(|part| {
                self.probe_for_chapter(part.chapter)
                    .map(|probe| probe.selection_rects_in(part.range, selection))
                    .unwrap_or_default()
                    .into_iter()
                    .map(move |mut rect| {
                        rect.x += part.x as i32;
                        rect.y += part.y as i32;
                        rect
                    })
            })
            .collect();
        for band in self.probe.foreign_bands(self.page) {
            rects.extend(band.layout.note_selection_rects(selection).into_iter().map(
                |mut rect| {
                    rect.y += band.y_offset(self.page) as i32;
                    rect
                },
            ));
        }
        rects
    }

    /// Return visible text links in document order for KOReader-style
    /// next/previous link selection. Fixed-page and image-only links use their
    /// existing link lists and hit targets instead.
    pub(crate) fn page_link_selections(&self) -> Vec<TextSelection> {
        let mut links = Vec::new();
        for part in self.visible_parts() {
            let Some(probe) = self.probe_for_chapter(part.chapter) else {
                continue;
            };
            for (selection, _) in probe.link_selections_in(part.range) {
                if !links.contains(&selection) {
                    links.push(selection);
                }
            }
        }
        for band in self.probe.foreign_bands(self.page) {
            for (selection, _) in band.layout.note_link_selections() {
                if !links.contains(&selection) {
                    links.push(selection);
                }
            }
        }
        links
    }

    pub(crate) fn note_reference_at(
        &self,
        x: f32,
        y: f32,
    ) -> Option<(crate::footnotes::ReferenceContext, TextSelection)> {
        if let Some(band) = self.probe.foreign_band_at(self.page, x, y) {
            let (x, y) = band.coordinates(self.page, x, y)?;
            return band.layout.note_reference_at(x, y);
        }
        let (probe, range, x, y) = self.column_at(x, y)?;
        let (key, offset) = probe.source_at(range, x, y)?;
        let block = probe.source.blocks.iter().find(|b| b.key == key)?;
        let link = block.links.iter().find(|l| l.bytes.contains(&offset))?;
        let linked = &block.text[link.bytes.clone()];
        let label = linked.trim();
        let first = link.bytes.start + linked.len() - linked.trim_start().len();
        let selection = probe.select_range(
            &probe.anchor(key, first),
            &probe.anchor(key, first + label.len()),
        )?;
        Some((
            crate::footnotes::ReferenceContext {
                kind: link.note_reference,
                label: label.chars().take(64).collect(),
                in_prose: block.text[..link.bytes.start]
                    .chars()
                    .chain(block.text[link.bytes.end..].chars())
                    .any(char::is_alphanumeric),
                source_is_whole_block: block.text == linked,
                source_block: key,
            },
            selection,
        ))
    }

    #[cfg(feature = "kindle")]
    pub(crate) fn note_image_reference_at(
        &self,
        target: &Destination,
        x: f32,
        y: f32,
    ) -> Option<crate::footnotes::ReferenceContext> {
        if let Some(band) = self.probe.foreign_band_at(self.page, x, y) {
            let (x, y) = band.coordinates(self.page, x, y)?;
            let context = band.layout.image_note_reference_at(target, x, y)?;
            return matches!(
                context.kind,
                crate::footnotes::Reference::Explicit | crate::footnotes::Reference::Ordinary
            )
            .then_some(context);
        }
        let (probe, range, x, y) = self.column_at(x, y)?;
        let (key, ordinal, href) = probe.image_link_context_in(range, x, y)?;
        let resolved = Book::resolve_link(&probe.chapter, href).ok()?;
        if &resolved != target {
            return None;
        }
        crate::footnotes::image_reference_context(&probe.source, key, ordinal, href)
    }

    pub(crate) fn link_at(&self, x: f32, y: f32) -> Option<Destination> {
        let (chapter, href) = self.link_context_at(x, y)?;
        Book::resolve_link(chapter, href).ok()
    }

    pub(crate) fn link_context_in_selection(
        &self,
        selection: &TextSelection,
    ) -> Option<(String, String)> {
        if let Some(band) = self
            .probe
            .foreign_bands(self.page)
            .into_iter()
            .find(|band| {
                band.layout.note_contains_anchor(&selection.start)
                    && band.layout.note_contains_anchor(&selection.end)
            })
        {
            return band.layout.note_link_context_in_selection(selection);
        }
        if selection.start.book != selection.end.book
            || selection.start.raw_caret.is_some()
            || selection.end.raw_caret.is_some()
        {
            return None;
        }
        let first_chapter = self.probe.chapter_index(&selection.start.chapter)?;
        let last_chapter = self.probe.chapter_index(&selection.end.chapter)?;
        if first_chapter > last_chapter || last_chapter - first_chapter > 64 {
            return None;
        }
        for chapter_index in first_chapter..=last_chapter {
            let loaded;
            let probe = if let Some(probe) = self.probe_for_chapter(chapter_index) {
                probe
            } else {
                loaded = self.config.chapter(chapter_index).ok()?;
                &loaded
            };
            let chapter_href = if chapter_index == first_chapter {
                &selection.start.chapter
            } else if chapter_index == last_chapter {
                &selection.end.chapter
            } else {
                &probe.chapter
            };
            if probe.chapter != *chapter_href
                || (chapter_index == first_chapter
                    && selection.start.revision != probe.source.revision)
                || (chapter_index == last_chapter
                    && selection.end.revision != probe.source.revision)
            {
                return None;
            }
            let blocks = &probe.source.blocks;
            if blocks.is_empty() {
                if chapter_index == first_chapter || chapter_index == last_chapter {
                    return None;
                }
                continue;
            }
            let first = if chapter_index == first_chapter {
                blocks
                    .binary_search_by_key(&selection.start.block, |block| block.key)
                    .ok()?
            } else {
                0
            };
            let last = if chapter_index == last_chapter {
                blocks
                    .binary_search_by_key(&selection.end.block, |block| block.key)
                    .ok()?
            } else {
                blocks.len() - 1
            };
            if first > last
                || (chapter_index == first_chapter
                    && (selection.start.offset > blocks[first].text.len()
                        || !blocks[first].text.is_char_boundary(selection.start.offset)))
                || (chapter_index == last_chapter
                    && (selection.end.offset > blocks[last].text.len()
                        || !blocks[last].text.is_char_boundary(selection.end.offset)))
            {
                return None;
            }
            for (index, block) in blocks[first..=last].iter().enumerate() {
                let index = first + index;
                let start = if chapter_index == first_chapter && index == first {
                    selection.start.offset
                } else {
                    0
                };
                let end = if chapter_index == last_chapter && index == last {
                    selection.end.offset
                } else {
                    block.text.len()
                };
                if end > block.text.len() {
                    return None;
                }
                if start >= end {
                    continue;
                }
                if let Some(link) = block
                    .links
                    .iter()
                    .find(|link| link.bytes.start < end && link.bytes.end > start)
                {
                    return Some((probe.chapter.clone(), link.href.clone()));
                }
            }
        }
        None
    }

    pub(crate) fn link_href_in_selection(&self, selection: &TextSelection) -> Option<String> {
        self.link_context_in_selection(selection)
            .map(|(_, href)| href)
    }

    pub(crate) fn link_href_at(&self, x: f32, y: f32) -> Option<&str> {
        self.link_context_at(x, y).map(|(_, href)| href)
    }

    /// A foreign note link is resolved relative to its own canonical chapter.
    pub(crate) fn link_context_at(&self, x: f32, y: f32) -> Option<(&str, &str)> {
        if let Some(band) = self.probe.foreign_band_at(self.page, x, y) {
            return band.link_at(self.page, x, y);
        }
        let (probe, range, x, y) = self.column_at(x, y)?;
        Some((&probe.chapter, probe.link_href_in(range, x, y)?))
    }

    pub(crate) fn illustration_at(&self, x: f32, y: f32) -> Option<&str> {
        let (probe, range, x, y) = self.column_at(x, y)?;
        probe.illustration_in(range, x, y)
    }

    pub(crate) fn open_illustration(&self, package_path: &str) -> Result<crate::comic::ImagePage> {
        let probe = self
            .visible_parts()
            .into_iter()
            .filter_map(|part| self.probe_for_chapter(part.chapter))
            .find(|probe| {
                matches!(&probe.renderer, crate::Renderer::Parley(layout)
                    if layout.has_illustration(package_path))
                    || probe.links_to_image(package_path)
            })
            .unwrap_or(&self.probe);
        Ok(with_storage(|| {
            probe
                .open_illustration(&self.config.book, package_path)
                .map_err(io::Error::other)
        })?)
    }

    pub(crate) fn search_boundary(
        &self,
        direction: crate::search::SearchDirection,
    ) -> Option<Anchor> {
        self.search_boundary_with_fallback(direction, true)
    }

    /// An exact visible text edge, without falling back to a saved position.
    pub(crate) fn visible_search_boundary(
        &self,
        direction: crate::search::SearchDirection,
    ) -> Option<Anchor> {
        self.search_boundary_with_fallback(direction, false)
    }

    fn search_boundary_with_fallback(
        &self,
        direction: crate::search::SearchDirection,
        fallback: bool,
    ) -> Option<Anchor> {
        let previous = direction == crate::search::SearchDirection::Previous;
        let mut raw_failure = false;
        let mut edges = self
            .search_columns()
            .into_iter()
            .filter_map(|(chapter, range)| {
                let probe = self.probe_for_chapter(chapter)?;
                let mut lines = probe.lines.iter().filter(|line| {
                    (!line.bytes.is_empty() || line.raw_whitespace.is_some())
                        && line.bottom > range.start
                        && line.top < range.end
                });
                let line = if previous {
                    lines.next_back()
                } else {
                    lines.next()
                }?;
                if line.raw_whitespace.is_some() {
                    let anchor = probe.raw_line_anchor(line, previous);
                    raw_failure |= anchor.is_none();
                    return anchor;
                }
                let (key, byte) = if previous {
                    line.sources().last().map(|(key, span)| (key, span.end))?
                } else {
                    (line.block, line.bytes.start)
                };
                Some(probe.anchor(key, byte))
            });
        let result = if previous {
            edges.by_ref().last()
        } else {
            edges.next()
        };
        drop(edges);
        if raw_failure {
            None
        } else {
            result.or_else(|| fallback.then(|| self.anchor()).flatten())
        }
    }

    /// KOReader's "Current page: N lines, M words" for reflowable text
    /// (`ReaderView:getCurrentPageLineWordCounts`).
    pub(crate) fn visible_line_and_word_counts(&self) -> (usize, usize) {
        let mut lines = 0;
        for part in self.visible_parts() {
            let Some(probe) = self.probe_for_chapter(part.chapter) else {
                continue;
            };
            let range = part.range;
            lines += probe
                .lines
                .iter()
                .filter(|line| {
                    !line.bytes.is_empty() && line.bottom > range.start && line.top < range.end
                })
                .count();
        }
        (lines, page_word_count(&self.visible_text()))
    }

    pub(crate) fn visible_text(&self) -> String {
        let mut text = String::new();
        for part in self.visible_parts() {
            let Some(probe) = self.probe_for_chapter(part.chapter) else {
                continue;
            };
            let range = part.range;
            let raw_in_view = probe.lines.iter().any(|line| {
                line.raw_whitespace.is_some() && line.bottom > range.start && line.top < range.end
            });
            let mut visible = probe.lines.iter().filter(|line| {
                (!line.bytes.is_empty() || line.raw_whitespace.is_some())
                    && line.bottom > range.start
                    && line.top < range.end
            });
            let Some(first) = visible.next() else {
                continue;
            };
            let last = visible.last().unwrap_or(first);
            let start = if first.raw_whitespace.is_some() {
                let Some(anchor) = probe.raw_line_anchor(first, false) else {
                    return String::new();
                };
                anchor
            } else {
                probe.anchor(first.block, first.bytes.start)
            };
            let end = if last.raw_whitespace.is_some() {
                let Some(anchor) = probe.raw_line_anchor(last, true) else {
                    return String::new();
                };
                anchor
            } else {
                probe.anchor(last.block, last.bytes.end)
            };
            if let Some(selection) = probe.select_range(&start, &end) {
                if !text.is_empty() {
                    text.push('\n');
                }
                text.push_str(&selection.text);
            } else if raw_in_view {
                return String::new();
            }
        }
        for note in self.probe.foreign_bands(self.page) {
            if let Some(note_text) = note.layout.note_visible_text() {
                if !text.is_empty() {
                    text.push('\n');
                }
                text.push_str(&note_text);
            }
        }
        text
    }

    #[cfg(test)]
    pub(crate) fn links(&self) -> Vec<(String, Destination)> {
        let mut links = Vec::new();
        for part in self.visible_parts() {
            let Some(probe) = self.probe_for_chapter(part.chapter) else {
                continue;
            };
            for link in probe.links_in(part.range) {
                if !links.contains(&link) {
                    links.push(link);
                }
            }
        }
        links
    }

    pub(crate) fn anchor(&self) -> Option<Anchor> {
        self.focus_anchor.clone().or_else(|| {
            self.visible_parts()
                .into_iter()
                .find_map(|part| self.probe_for_chapter(part.chapter)?.anchor_in(part.range))
        })
    }

    pub(crate) fn drag_scroll(&mut self, distance: f32) -> Result<Change> {
        let Some(top) = self.scroll_top.filter(|_| distance.is_finite()) else {
            return Ok(Change::None);
        };
        self.pause_turns();
        self.scroll(top, distance)
    }

    fn scroll(&mut self, top: f32, distance: f32) -> Result<Change> {
        if self.uses_page_flows() {
            return self.scroll_in_custom_flow(top, distance);
        }
        if distance == 0.0 {
            return Ok(Change::None);
        }
        let next = (top + distance).clamp(0.0, top.max(self.probe.scroll_end()));
        if next != top {
            let page = self.probe.page_at(next);
            let frame = if let Some(index) = self
                .adjacent
                .iter()
                .position(|cached| cached.page == page && cached.scroll_top == Some(next))
            {
                self.adjacent.swap_remove(index).frame
            } else {
                capture(
                    &self.config,
                    &mut self.probe,
                    self.chapter,
                    page,
                    Some(next),
                )?
            };
            let previous_page = self.page;
            let previous_top = self.scroll_top;
            let previous = std::mem::replace(&mut self.frame, frame);
            self.page = page;
            self.scroll_top = Some(next);
            self.adjacent.clear();
            let viewport = (self.config.settings.text_height() as f32 - 90.0).max(1.0);
            let page_step = self.scroll_page_distance(viewport).0.abs();
            if (distance.abs() - page_step).abs() < 0.01 {
                self.adjacent.push(AdjacentFrame {
                    page: previous_page,
                    scroll_top: previous_top,
                    frame: previous,
                });
            }
            self.schedule_prefetch();
        } else {
            let direction = if distance > 0.0 { 1 } else { -1 };
            let Some(chapter) = self
                .chapter
                .checked_add_signed(direction)
                .filter(|&chapter| chapter < self.probe.chapter_count())
            else {
                return Ok(Change::None);
            };
            let probe = self.config.reading_chapter(chapter)?;
            self.land_at_chapter_edge(probe, chapter, direction)?;
        }
        self.focus_anchor = None;
        self.error = None;
        Ok(Change::Partial)
    }

    fn land_at_chapter_edge(
        &mut self,
        candidate: ChapterLayout,
        chapter: usize,
        direction: isize,
    ) -> Result<()> {
        let ChapterLayout { mut probe, marker } = candidate;
        let avoid_spine_page_break = self
            .config
            .user_styles
            .layout_tweaks()
            .docfragment_page_break_before_avoid
            && direction > 0
            && self.seam.is_none()
            && self.quote_marker.is_none()
            && marker.is_none()
            && !self.config.scroll
            && !self.config.facing_pages
            && self.scroll_top.is_none()
            && !self.uses_page_flows()
            && !self.probe.is_vertical()
            && !probe.is_vertical()
            && self.probe.in_page_notes.is_none()
            && probe.in_page_notes.is_none();
        if avoid_spine_page_break
            && let Some(boundary) =
                spine_flow::plan(&self.probe, self.chapter, self.page, &probe, chapter)
        {
            let frame = spine_flow::compose(&mut self.probe, &mut probe, &boundary)?;
            if marker.is_none() {
                self.config
                    .screen_pages
                    .observe(&self.config, &probe, chapter);
            }
            self.frame = frame.clone();
            self.seam = Some(SpineSeam {
                state: SpineSeamState::AtBoundary,
                previous_chapter: self.chapter,
                previous_page: self.page,
                previous_marker: self.quote_marker.clone(),
                next_chapter: chapter,
                next_marker: marker,
                boundary,
                frame,
                previous_probe: None,
                next_probe: Some(probe),
            });
            self.adjacent.clear();
            self.focus_anchor = None;
            return Ok(());
        }
        let page = if direction < 0 {
            first_frame_page(&self.config, &probe, probe.page_count() - 1)
        } else {
            0
        };
        let top = (self.config.scroll && !probe.is_vertical()).then(|| {
            if direction < 0 {
                probe.scroll_end()
            } else {
                0.0
            }
        });
        let page = top.map_or(page, |top| probe.page_at(top));
        self.frame = capture(&self.config, &mut probe, chapter, page, top)?;
        if marker.is_none() {
            self.config
                .screen_pages
                .observe(&self.config, &probe, chapter);
        }
        let previous = std::mem::replace(&mut self.probe, probe);
        if self.quote_marker.is_none() {
            self.config.eager_layouts.put(self.chapter, previous);
        }
        self.chapter = chapter;
        self.quote_marker = marker;
        self.page = page;
        self.scroll_top = top;
        self.adjacent.clear();
        self.refresh_flow_weights();
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn test_land_at_next_chapter(&mut self) -> Result<()> {
        self.page = self.probe.page_count().saturating_sub(1);
        self.scroll_top = None;
        self.frame = capture(&self.config, &mut self.probe, self.chapter, self.page, None)?;
        let chapter = self.chapter + 1;
        let candidate = self.config.reading_chapter(chapter)?;
        self.land_at_chapter_edge(candidate, chapter, 1)
    }

    #[cfg(test)]
    pub(crate) fn test_turn(&mut self, direction: isize) -> Result<Change> {
        self.turn(direction)
    }

    pub(crate) fn jump(&mut self, chapter: usize, fragment: Option<&str>) -> Result<()> {
        let candidate = self.config.reading_chapter(chapter)?;
        let anchor = match fragment {
            Some(name) => match candidate
                .fragment(name)
                .filter(|anchor| candidate.page_for(anchor).is_some())
            {
                Some(anchor) => Some(anchor),
                // An unreadable (damaged) chapter shows its recovery page; open it
                // rather than staying put, since no fragment can be found in it.
                None if self.recovered_placeholder(chapter) => None,
                None => return Err("That location is unavailable".into()),
            },
            None => None,
        };
        self.use_chapter(candidate, chapter, anchor.as_ref(), 0)
    }

    /// The chapter could not be read from the book file and shows a recovery page.
    pub(crate) fn recovered_placeholder(&self, chapter: usize) -> bool {
        with_storage(|| {
            let book = self.config.open_book().map_err(io::Error::other)?;
            Ok(book
                .chapters
                .get(chapter)
                .is_some_and(|entry| book.recovered_placeholder(entry)))
        })
        .unwrap_or(false)
    }

    /// Follow publisher Contents, falling back only after proving the target
    /// ID is absent from the exact source used for the candidate layout.
    pub(crate) fn jump_contents(&mut self, chapter: usize, fragment: Option<&str>) -> Result<bool> {
        let candidate = self.config.reading_chapter(chapter)?;
        let Some(name) = fragment else {
            self.use_chapter(candidate, chapter, None, 0)?;
            return Ok(false);
        };
        if let Some(anchor) = candidate.fragment(name) {
            if candidate.page_for(&anchor).is_none() {
                return Err("That location is unavailable".into());
            }
            self.use_chapter(candidate, chapter, Some(&anchor), 0)?;
            return Ok(false);
        }
        with_storage(|| {
            let mut book = self.config.open_book().map_err(io::Error::other)?;
            let entry = book
                .chapters
                .get(chapter)
                .ok_or_else(|| io::Error::other("That chapter is unavailable"))?;
            if book.revision() != candidate.book || entry.href != candidate.chapter || entry.is_svg
            {
                return Err(io::Error::other("That location is unavailable"));
            }
            // A damaged chapter has no readable source to search; its recovery page
            // is the chapter start.
            if book.recovered_placeholder(entry) {
                return Ok(());
            }
            let xhtml = book.chapter(chapter).map_err(io::Error::other)?;
            if !candidate.source.matches_input(&xhtml) {
                return Err(io::Error::other("The chapter changed; try again"));
            }
            let checked = crate::epub_xml::without_plain_doctype(&xhtml);
            let doc = roxmltree::Document::parse_with_options(
                &checked,
                roxmltree::ParsingOptions {
                    nodes_limit: 80_000,
                    ..Default::default()
                },
            )
            .map_err(io::Error::other)?;
            if doc
                .descendants()
                .filter(roxmltree::Node::is_element)
                .any(|node| {
                    node.attributes().any(|attr| {
                        (attr.name() == "id" || node.has_tag_name("a") && attr.name() == "name")
                            && attr.value() == name
                    })
                })
            {
                return Err(io::Error::other("That location is unavailable"));
            }
            Ok(())
        })?;
        self.use_chapter(candidate, chapter, None, 0)?;
        Ok(true)
    }

    pub(crate) fn jump_to_anchor(&mut self, chapter: usize, anchor: &Anchor) -> Result<()> {
        let candidate = self.config.reading_chapter(chapter)?;
        if candidate.page_for(anchor).is_none() {
            return Err("That location is unavailable".into());
        }
        self.use_chapter(candidate, chapter, Some(anchor), 0)
    }

    pub(crate) fn jump_progress(&mut self, fraction: f64) -> Result<()> {
        if self.uses_page_flows() {
            return self.jump_custom_progress(fraction);
        }
        let hide = self.hides_nonlinear();
        let candidate = with_storage(|| {
            let sources = screen_pages::ScreenPageSources::read(&self.config);
            let mut book = self.config.open_book().map_err(io::Error::other)?;
            let (chapter, in_chapter) = if hide {
                book.linear_progress_target(fraction)
                    .map_err(io::Error::other)?
            } else {
                book.progress_target(fraction).map_err(io::Error::other)?
            };
            let probe = self
                .config
                .layout_chapter(book, chapter, sources)
                .map_err(io::Error::other)?;
            let marker = self.config.quote_prefixes.marker(probe.book, chapter);
            Ok((chapter, in_chapter, ChapterLayout { probe, marker }))
        });
        if candidate.is_err() {
            self.config.screen_pages.reset();
            self.config.quote_prefixes.clear();
        }
        let (chapter, in_chapter, probe) = candidate?;
        let anchor = (0.0 < in_chapter && in_chapter < 1.0)
            .then(|| probe.proportional_anchor(in_chapter))
            .flatten();
        let fallback = ((probe.page_count() - 1) as f64 * in_chapter).round() as usize;
        self.use_chapter(probe, chapter, anchor.as_ref(), fallback)
    }

    fn use_chapter(
        &mut self,
        candidate: ChapterLayout,
        chapter: usize,
        anchor: Option<&Anchor>,
        fallback_page: usize,
    ) -> Result<()> {
        self.use_chapter_location(Some(candidate), chapter, anchor, fallback_page, false)
    }

    pub(crate) fn go_to_laid_out_page(
        &mut self,
        chapter: usize,
        page: usize,
        probe: Option<ChapterLayout>,
    ) -> Result<()> {
        self.use_chapter_location(probe, chapter, None, page, true)?;
        self.end_attempt = false;
        Ok(())
    }

    fn use_chapter_location(
        &mut self,
        mut candidate: Option<ChapterLayout>,
        chapter: usize,
        anchor: Option<&Anchor>,
        fallback_page: usize,
        exact_page: bool,
    ) -> Result<()> {
        if self.uses_page_flows()
            && let Some(candidate) = &mut candidate
        {
            let pages = candidate.page_count();
            candidate.probe.flow_pages = Some(self.custom_flows.map(chapter, pages));
        }
        let probe = candidate
            .as_mut()
            .map(|candidate| &mut candidate.probe)
            .unwrap_or(&mut self.probe);
        let focused_page = anchor.and_then(|anchor| probe.page_for(anchor));
        if anchor.is_some_and(|anchor| anchor.raw_caret.is_some()) && focused_page.is_none() {
            return Err("The raw whitespace position cannot be opened in this layout".into());
        }
        let page = focused_page.unwrap_or(fallback_page);
        let top = (self.config.scroll && !probe.is_vertical()).then(|| {
            let top = anchor
                .and_then(|anchor| probe.anchor_top(anchor))
                .unwrap_or_else(|| probe.page_range(page).start);
            // Chapter navigation must reach the selected screen page even if
            // the spine item's last page is shorter than the scroll viewport.
            if exact_page || self.config.hidden_flows.enabled {
                top.max(0.0)
            } else {
                top.clamp(0.0, probe.scroll_end())
            }
        });
        let frame = capture(&self.config, probe, chapter, page, top)?;
        if let Some(candidate) = candidate {
            let ChapterLayout {
                probe: candidate,
                marker,
            } = candidate;
            if marker.is_none() {
                self.config
                    .screen_pages
                    .observe(&self.config, &candidate, chapter);
            }
            let previous = std::mem::replace(&mut self.probe, candidate);
            let previous_was_exact = self.quote_marker.is_none();
            self.quote_marker = marker;
            if self.chapter != chapter && previous_was_exact {
                self.config.eager_layouts.put(self.chapter, previous);
            }
        }
        self.frame = frame;
        self.chapter = chapter;
        self.page = top.map_or(page, |top| self.probe.page_at(top));
        self.scroll_top = top;
        self.focus_anchor = anchor.filter(|_| focused_page.is_some()).cloned();
        self.error = None;
        self.adjacent.clear();
        self.turns = PageTurns::new(Instant::now());
        self.refresh_flow_weights();
        self.schedule_prefetch();
        Ok(())
    }

    fn prefetch_target(&self) -> Option<(usize, Option<f32>)> {
        if self.uses_page_flows() {
            return None;
        }
        if let Some(top) = self.scroll_top {
            if !self.config.scroll || self.config.hidden_flows.enabled {
                return None;
            }
            let viewport = (self.config.settings.text_height() as f32 - 90.0).max(1.0);
            let step = self.scroll_page_distance(viewport).0;
            return [step, -step].into_iter().find_map(|distance| {
                let target = (top + distance).clamp(0.0, top.max(self.probe.scroll_end()));
                if target == top {
                    return None;
                }
                let page = self.probe.page_at(target);
                (!self
                    .adjacent
                    .iter()
                    .any(|cached| cached.page == page && cached.scroll_top == Some(target)))
                .then_some((page, Some(target)))
            });
        }
        let span = frame_span(&self.config, &self.probe);
        let page = first_frame_page(&self.config, &self.probe, self.page);
        [Some(page + span), page.checked_sub(span)]
            .into_iter()
            .flatten()
            .find(|page| {
                *page < self.probe.page_count()
                    && !self
                        .adjacent
                        .iter()
                        .any(|cached| cached.page == *page && cached.scroll_top.is_none())
            })
            .map(|page| (page, None))
    }

    fn schedule_prefetch(&mut self) {
        self.prefetch = self
            .prefetch_target()
            .map(|_| Instant::now() + PREFETCH_DELAY);
    }

    pub(crate) fn pause_turns(&mut self) {
        self.turns.pending.clear();
        self.prefetch = None;
        self.end_attempt = false;
    }

    pub(crate) fn is_turning(&self) -> bool {
        !self.turns.pending.is_empty()
    }

    #[cfg(test)]
    pub(crate) fn queue_page_turns(&mut self, directions: [isize; 2]) {
        self.prefetch = None;
        self.turns
            .pending
            .extend(directions.map(ReadingMotion::Page));
    }

    pub(crate) fn take_end_attempt(&mut self) -> bool {
        std::mem::take(&mut self.end_attempt)
    }

    pub(crate) fn page_status(&self) -> String {
        let first = first_frame_page(&self.config, &self.probe, self.page) + 1;
        let count = self.probe.page_count();
        let last = self.last_visible_page() + 1;
        let pages = if first == last {
            format!("Page {first} of {count}")
        } else {
            format!("Pages {first}–{last} of {count}")
        };
        format!(
            "Chapter {} of {} - {pages}",
            self.chapter + 1,
            self.probe.chapter_count()
        )
    }

    pub(crate) fn footer_caption(&self, notice: Option<&str>) -> String {
        self.error
            .as_deref()
            .or(notice)
            .map(str::to_owned)
            .unwrap_or_else(|| self.page_status())
    }

    pub(crate) fn draw_page(
        &self,
        canvas: &mut Canvas,
        action: Option<&str>,
        hidden_status: bool,
        notice: Option<&str>,
        status_rect: Rect,
        status_style: TextStyle,
        highlights: &[(HighlightRect, crate::highlight_style::Paint)],
        selection: &[HighlightRect],
        paint: PagePaint,
        show_footer_separator: bool,
    ) {
        self.draw_page_with_footer_cover(
            canvas,
            action,
            hidden_status,
            notice,
            status_rect,
            status_style,
            highlights,
            selection,
            paint,
            show_footer_separator,
            None,
            self.config.viewport.page_height() as i32,
        );
    }

    pub(crate) fn draw_page_with_footer_cover(
        &self,
        canvas: &mut Canvas,
        action: Option<&str>,
        hidden_status: bool,
        notice: Option<&str>,
        status_rect: Rect,
        status_style: TextStyle,
        highlights: &[(HighlightRect, crate::highlight_style::Paint)],
        selection: &[HighlightRect],
        paint: PagePaint,
        show_footer_separator: bool,
        footer_font_file: Option<&str>,
        footer_cover_top: i32,
    ) {
        let page = self.marked_frame(highlights, selection, &paint);
        let Some(full) = draw_document_and_footer(
            canvas,
            self.config.viewport,
            page,
            paint,
            hidden_status && action.is_some(),
            show_footer_separator,
            footer_cover_top,
        ) else {
            return;
        };
        let Some(action) = action else { return };
        let caption = self.footer_caption(notice);
        if let Some(font_file) = footer_font_file {
            canvas.text_with_font_file(status_rect, &caption, status_style, font_file);
        } else {
            canvas.text(status_rect, &caption, status_style);
        }
        if full {
            canvas.button(self.config.viewport.done(), action, false, false);
        }
    }

    pub(crate) fn note_marker_margin(
        &self,
        rect: HighlightRect,
        marker: crate::highlight_style::NoteMarker,
    ) -> i32 {
        let leaf_x = self
            .config
            .facing_geometry(&self.probe)
            .map(FacingGeometry::right_origin)
            .filter(|&right| rect.x >= right as i32)
            .unwrap_or(0);
        crate::note_marker::margin(
            self.probe.settings.width,
            self.probe.settings.right_margin(),
            leaf_x,
            marker,
            false,
        )
    }

    fn marked_frame(
        &self,
        highlights: &[(HighlightRect, crate::highlight_style::Paint)],
        selection: &[HighlightRect],
        paint: &PagePaint,
    ) -> GrayImage {
        let mut page = self.frame.clone();
        if paint.inverted && !self.config.settings.invert_night_images {
            for part in self.visible_parts() {
                let Some(probe) = self.probe_for_chapter(part.chapter) else {
                    continue;
                };
                let end = (part.y
                    + probe.settings.top_margin()
                    + (part.range.end - part.range.start).ceil() as u32)
                    .min(page.height);
                preinvert_images_at(
                    probe,
                    part.range,
                    part.x,
                    part.y,
                    end,
                    page.width,
                    &mut page.pixels,
                );
            }
        }
        // Named rolling selections are part of CREngine's document frame;
        // ReaderView paints saved annotations over that native selection.
        if let Some(color) = paint.selection_color {
            for &rect in selection {
                draw_highlight_rect(
                    &mut page,
                    rect,
                    crate::highlight_style::Paint::SelectionColor {
                        color,
                        night: paint.inverted,
                        reflow: true,
                    },
                    paint.highlight_appearance,
                );
            }
        }
        for &(rect, ink) in highlights {
            draw_highlight_rect(&mut page, rect, ink, paint.highlight_appearance);
            let margin = self.note_marker_margin(rect, paint.note_marker);
            crate::note_marker::paint(
                &mut page,
                rect,
                ink,
                paint.note_marker,
                margin,
                paint.highlight_appearance,
            );
        }
        for &rect in selection.iter().filter(|_| paint.selection_color.is_none()) {
            draw_highlight_rect(
                &mut page,
                rect,
                crate::highlight_style::Paint::ReflowSelection,
                paint.highlight_appearance,
            );
        }
        if paint.visible != (0..self.frame.height) && !self.probe.is_vertical() {
            self.clear_lines_cut_by_tools(&mut page, &paint.visible);
        }
        page
    }

    fn clear_lines_cut_by_tools(&self, page: &mut GrayImage, visible: &Range<u32>) {
        for part in self.visible_parts() {
            let Some(probe) = self.probe_for_chapter(part.chapter) else {
                continue;
            };
            let offset = probe.settings.top_margin() as f32 + part.y as f32 - part.range.start;
            let x = part.x;
            let (mut start, mut end) = (visible.start, visible.end);
            // The two pages can have different line breaks beneath the bars.
            for line in probe
                .lines
                .iter()
                .filter(|line| !line.bytes.is_empty())
                .filter(|line| line.bottom > part.range.start && line.top < part.range.end)
            {
                let top = line.top + offset;
                let bottom = line.bottom + offset;
                if top < visible.start as f32 && bottom > visible.start as f32 {
                    start = start.max((bottom.ceil() as u32).min(visible.end));
                }
                if top < visible.end as f32 && bottom > visible.end as f32 {
                    end = end.min((top.floor() as u32).max(visible.start));
                }
            }
            for rows in [visible.start..start, end..visible.end] {
                for row in rows {
                    let start = (row * page.width + x) as usize;
                    let end = start + probe.settings.width as usize;
                    page.pixels[start..end].fill(255);
                }
            }
        }
    }
}

fn paint_page_overlap(
    frame: &mut GrayImage,
    forward: bool,
    requested_height: u32,
    style: crate::PageOverlapStyle,
) {
    if let Some(marker) = page_overlap::Marker::scroll(frame, forward, requested_height) {
        marker.paint(frame, style);
    }
}

fn draw_highlight_rect(
    page: &mut GrayImage,
    rect: HighlightRect,
    ink: crate::highlight_style::Paint,
    appearance: crate::highlight_style::Appearance,
) {
    let (top, height) = ink
        .line_band(rect.y, rect.height, page.width, false)
        .or_else(|| {
            ink.fill_band(rect.y, rect.height, appearance.line_height)
                .map(|r| (r.start, r.end - r.start))
        })
        .unwrap_or((rect.y, rect.height));
    let x0 = rect.x.clamp(0, page.width as i32) as usize;
    let x1 = (rect.x + rect.width).clamp(0, page.width as i32) as usize;
    let y0 = top.clamp(0, page.height as i32) as usize;
    let y1 = (top + height).clamp(0, page.height as i32) as usize;
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    for row in page
        .pixels
        .chunks_exact_mut(page.width as usize)
        .skip(y0)
        .take(y1 - y0)
    {
        ink.draw_row(&mut row[x0..x1], appearance);
    }
}

/// Paint the visible document and its footer background. Return whether the
/// caller should draw the full set of regular status controls.
pub(crate) fn draw_document_and_footer(
    canvas: &mut Canvas,
    viewport: ReadingViewport,
    page: GrayImage,
    mut paint: PagePaint,
    hidden_status: bool,
    show_footer_separator: bool,
    footer_cover_top: i32,
) -> Option<bool> {
    let height = page.height;
    let width = page.width;
    let page_height = viewport.page_height() as i32;
    let full = paint.visible == (0..height);
    if paint.visible.end != height {
        draw_page_picture(canvas, page, paint);
        return None;
    }
    if height == viewport.height && hidden_status {
        if full {
            draw_page_around_footer_buttons(canvas, viewport, page, paint);
            for (rect, title) in [
                (viewport.show_status(), "Status"),
                (viewport.done(), "Exit"),
            ] {
                canvas.fill(rect, 255);
                canvas.button(rect, title, false, false);
            }
        } else {
            draw_page_picture(canvas, page, paint);
        }
        return None;
    }
    let footer_cover_top = footer_cover_top.clamp(0, page_height);
    if height == viewport.height {
        paint.visible.start = paint.visible.start.min(footer_cover_top as u32);
        paint.visible.end = footer_cover_top as u32;
        canvas.fill(
            Rect::new(
                0,
                footer_cover_top,
                width as i32,
                viewport.height as i32 - footer_cover_top,
            ),
            255,
        );
    } else if footer_cover_top < page_height {
        paint.visible.end = footer_cover_top as u32;
        canvas.fill(
            Rect::new(
                0,
                footer_cover_top,
                width as i32,
                page_height - footer_cover_top,
            ),
            255,
        );
    }
    draw_page_picture(canvas, page, paint);
    if show_footer_separator {
        canvas.fill(Rect::new(0, page_height, width as i32, 1), HAIRLINE);
    }
    Some(full)
}

// Canvas paints document bitmaps after its text and buttons. Keep the two controls'
// rectangles out of the document image while retaining all surrounding page pixels.
fn draw_page_around_footer_buttons(
    canvas: &mut Canvas,
    viewport: ReadingViewport,
    page: GrayImage,
    paint: PagePaint,
) {
    let cover = paint.passive_cover;
    let (rect, mut page) = paint.apply(page);
    let status = viewport.show_status();
    let done = viewport.done();
    let bottom = status.y + status.h;
    let width = page.width as i32;
    let strips = [
        Rect::new(0, status.y, status.x, status.h),
        Rect::new(
            status.x + status.w,
            status.y,
            done.x - (status.x + status.w),
            status.h,
        ),
        Rect::new(done.x + done.w, done.y, width - (done.x + done.w), done.h),
        Rect::new(0, bottom, width, rect.bottom() - bottom),
    ];
    for strip in strips {
        draw_picture_region(canvas, rect, &page, strip);
    }
    page.height = (status.y - rect.y) as u32;
    page.pixels.truncate((page.width * page.height) as usize);
    draw_picture_around_cover(
        canvas,
        Rect::new(0, rect.y, width, page.height as i32),
        page,
        cover,
    );
}

/// KOReader's `util.isCJKChar` ranges: Hangul Jamo, CJK and Kana, Hangul
/// syllables, compatibility ideographs, full-width forms and the
/// supplementary ideograph planes.
fn is_cjk_char(c: char) -> bool {
    matches!(c as u32,
        0x1100..=0x11FF | 0x2E80..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF
            | 0xFF00..=0xFFEF | 0x20000..=0x2FFFF)
}

/// KOReader's page word count: words split at spaces and punctuation, and
/// each character of a word written in a CJK script counted on its own.
pub(crate) fn page_word_count(text: &str) -> usize {
    text.split(|c: char| c.is_whitespace() || c.is_ascii_punctuation())
        .filter(|word| !word.is_empty())
        .map(|word| {
            if word.chars().any(is_cjk_char) {
                word.chars().filter(|c| !c.is_ascii()).count()
                    + word
                        .split(|c: char| !c.is_ascii())
                        .filter(|run| !run.is_empty())
                        .count()
            } else {
                1
            }
        })
        .sum()
}

pub(crate) fn draw_page_picture(canvas: &mut Canvas, page: GrayImage, paint: PagePaint) {
    let cover = paint.passive_cover;
    let bookmarked = paint.bookmarked;
    let dogear_margin = paint.dogear_margin;
    let corner_icon = paint.corner_icon;
    let (rect, mut page) = paint.apply(page);
    if bookmarked {
        crate::app::dogear::paint_wedge(&mut page, dogear_margin);
    }
    if let Some(icon) = corner_icon {
        crate::app::corner_icon::paint(&mut page, rect, icon);
    }
    draw_picture_around_cover(canvas, rect, page, cover);
}

fn draw_picture_around_cover(
    canvas: &mut Canvas,
    rect: Rect,
    mut page: GrayImage,
    cover: Option<Rect>,
) {
    let Some(cover) = cover.filter(|cover| {
        cover.x < rect.right()
            && cover.right() > rect.x
            && cover.y < rect.bottom()
            && cover.bottom() > rect.y
    }) else {
        canvas.picture(rect, page);
        return;
    };
    let left = cover.x.max(rect.x);
    let right = cover.right().min(rect.right());
    let top = cover.y.max(rect.y);
    let bottom = cover.bottom().min(rect.bottom());
    for strip in [
        Rect::new(rect.x, rect.y, rect.w, top - rect.y),
        Rect::new(rect.x, top, left - rect.x, bottom - top),
        Rect::new(right, top, rect.right() - right, bottom - top),
    ] {
        draw_picture_region(canvas, rect, &page, strip);
    }
    // The lower rectangle keeps the same stride and can reuse the main image.
    let len = ((rect.bottom() - bottom) * rect.w) as usize;
    if len != 0 {
        let first = ((bottom - rect.y) * rect.w) as usize;
        page.pixels.copy_within(first..first + len, 0);
        page.pixels.truncate(len);
        page.height = (rect.bottom() - bottom) as u32;
        canvas.picture(Rect::new(rect.x, bottom, rect.w, page.height as i32), page);
    }
}

fn draw_picture_region(canvas: &mut Canvas, full: Rect, page: &GrayImage, strip: Rect) {
    if strip.w <= 0 || strip.h <= 0 {
        return;
    }
    let mut pixels = Vec::with_capacity((strip.w * strip.h) as usize);
    for y in strip.y..strip.bottom() {
        let start = ((y - full.y) * full.w + strip.x - full.x) as usize;
        pixels.extend_from_slice(&page.pixels[start..start + strip.w as usize]);
    }
    canvas.picture(
        strip,
        GrayImage {
            width: strip.w as u32,
            height: strip.h as u32,
            pixels,
        },
    );
}

impl App for Reading {
    fn draw(&self, canvas: &mut Canvas) {
        self.draw_page(
            canvas,
            Some("Exit"),
            false,
            None,
            self.config
                .viewport
                .caption(self.config.viewport.done().x.saturating_sub(60), 28),
            CAPTION,
            &[],
            &[],
            PagePaint {
                passive_cover: None,
                reading_guides: None,
                selection_color: None,
                highlight_appearance: Default::default(),
                note_marker: Default::default(),
                visible: 0..self.frame.height,
                header_height: 0,
                find_offset: 0,
                inverted: false,
                bookmarked: false,
                dogear_margin: None,
                corner_icon: None,
            },
            false,
        );
    }

    fn input(&mut self, input: Input) -> Change {
        let advance = if self.probe.pages_right_to_left() {
            -1
        } else {
            1
        };
        let viewport = self.config.viewport;
        let direction = match input {
            Input::Sleep => {
                self.turns.pending.clear();
                self.prefetch = None;
                return Change::None;
            }
            Input::Wake => {
                self.turns = PageTurns::new(Instant::now());
                self.schedule_prefetch();
                return Change::None;
            }
            Input::Tap(x, y) if viewport.done().contains(x, y) => return Change::Exit,
            Input::PageForward => 1,
            Input::PageBack => -1,
            Input::Swipe { dx, dy, .. }
                if (self.config.scroll || self.uses_page_flows())
                    && self.scroll_top.is_some()
                    && dy.abs() >= dx.abs() =>
            {
                self.turns.pending.push(ReadingMotion::Pixels(-dy));
                return self.present_page_turns(Instant::now());
            }
            Input::Swipe { dx, dy, .. } if dx.abs() > dy.abs() => {
                if dx < 0.0 {
                    advance
                } else {
                    -advance
                }
            }
            Input::Tap(x, y) if y < self.frame.height as f32 && x < viewport.width as f32 / 3.0 => {
                -advance
            }
            Input::Tap(x, y)
                if y < self.frame.height as f32 && x > viewport.width as f32 * 2.0 / 3.0 =>
            {
                advance
            }
            _ => return Change::None,
        };
        self.prefetch = None;
        self.turns.pending.push(ReadingMotion::Page(direction));
        self.present_page_turns(Instant::now())
    }

    fn deadline(&self) -> Option<Instant> {
        self.turns.deadline().or(self.prefetch)
    }

    fn tick(&mut self, now: Instant) -> Change {
        if self.turns.deadline().is_some() {
            return self.present_page_turns(now);
        }
        if self.prefetch.is_some_and(|deadline| now >= deadline) {
            self.prefetch = None;
            if let Some((page, scroll_top)) = self.prefetch_target()
                && let Ok(frame) = capture(
                    &self.config,
                    &mut self.probe,
                    self.chapter,
                    page,
                    scroll_top,
                )
            {
                self.adjacent.push(AdjacentFrame {
                    page,
                    scroll_top,
                    frame,
                });
                self.schedule_prefetch();
            }
        }
        Change::None
    }

    fn storage_returned(&mut self) -> io::Result<()> {
        self.config.eager_layouts = Default::default();
        self.config.quote_prefixes.clear();
        if self
            .quote_marker
            .as_ref()
            .is_some_and(|marker| !self.config.quote_prefixes.rearm(&self.config.book, marker))
        {
            self.quote_marker = None;
        }
        self.config.screen_pages.reset();
        self.config.screen_pages.clear_typography();
        self.turns = PageTurns::new(Instant::now());
        self.schedule_prefetch();
        Ok(())
    }
}

/// Counteract the final page inversion just inside each visible illustration.
pub(crate) fn preinvert_images(
    probe: &Probe,
    range: Range<f32>,
    column: u32,
    stride: u32,
    pixels: &mut [u8],
) -> bool {
    preinvert_images_at(
        probe,
        range,
        column,
        0,
        (pixels.len() / stride as usize) as u32,
        stride,
        pixels,
    )
}

fn preinvert_images_at(
    probe: &Probe,
    range: Range<f32>,
    column: u32,
    offset_y: u32,
    clip_end: u32,
    stride: u32,
    pixels: &mut [u8],
) -> bool {
    let crate::Renderer::Parley(layout) = &probe.renderer else {
        return false;
    };
    let mut changed = false;
    for (_, cols, rows) in layout.visible_illustrations(range, probe.settings) {
        for row in rows {
            let row = row + offset_y as usize;
            if row >= clip_end as usize {
                continue;
            }
            let start = row * stride as usize + column as usize + cols.start;
            for pixel in &mut pixels[start..start + cols.len()] {
                *pixel = 255 - *pixel;
            }
        }
        changed = true;
    }
    changed
}

#[derive(Clone)]
pub(crate) struct PageThumbnail {
    light: GrayImage,
    dark: Option<GrayImage>,
}

impl PageThumbnail {
    pub(crate) fn plain(light: GrayImage) -> Self {
        Self { light, dark: None }
    }

    pub(crate) fn for_theme(&self, dark: bool) -> GrayImage {
        if !dark {
            return self.light.clone();
        }
        if let Some(image) = &self.dark {
            return image.clone();
        }
        let mut image = self.light.clone();
        for pixel in &mut image.pixels {
            *pixel = 255 - *pixel;
        }
        image
    }

    pub(crate) fn byte_len(&self) -> usize {
        self.light
            .pixels
            .len()
            .saturating_add(self.dark.as_ref().map_or(0, |image| image.pixels.len()))
    }
}

pub(crate) fn page_thumbnail(probe: &mut Probe, page: usize) -> Result<PageThumbnail> {
    let full = probe.capture(page)?;
    let settings = probe.settings;
    let mut image = image::GrayImage::from_raw(settings.width, settings.height, full)
        .ok_or("The page has incorrect dimensions")?;
    let height = 280;
    let width = settings.width * height / settings.height;
    let shrink = |image: &image::GrayImage| GrayImage {
        width,
        height,
        pixels: image::imageops::thumbnail(image, width, height).into_raw(),
    };
    let mut thumbnail = PageThumbnail::plain(shrink(&image));
    // Only image-bearing previews need two rasters when the system theme changes.
    if !settings.invert_night_images
        && preinvert_images(
            probe,
            probe.page_range(page),
            0,
            settings.width,
            image.as_mut(),
        )
    {
        image::imageops::invert(&mut image);
        thumbnail.dark = Some(shrink(&image));
    }
    Ok(thumbnail)
}

fn frame_span(config: &BookConfig, probe: &Probe) -> usize {
    if config.facing_geometry(probe).is_some() {
        2
    } else {
        1
    }
}

fn first_frame_page(config: &BookConfig, probe: &Probe, page: usize) -> usize {
    if probe.flow_pages.is_some() {
        return page;
    }
    let span = frame_span(config, probe);
    page / span * span
}

fn frame_columns(
    config: &BookConfig,
    probe: &Probe,
    page: usize,
) -> impl Iterator<Item = (usize, u32)> + use<> {
    let first = first_frame_page(config, probe, page);
    let geometry = config.facing_geometry(probe);
    let second = geometry.and_then(|_| {
        probe.flow_pages.as_ref().map_or_else(
            || (first + 1 < probe.page_count()).then_some(first + 1),
            |flows| flows.next(first, 1),
        )
    });
    let right = geometry.map_or(0, FacingGeometry::right_origin);
    let (lead, tail) = if probe.pages_right_to_left() {
        (right, 0)
    } else {
        (0, right)
    };
    // Keep logical leaf order for text ranges and links. Only the physical origin changes.
    std::iter::once((first, lead)).chain(second.map(|page| (page, tail)))
}

fn capture(
    config: &BookConfig,
    probe: &mut Probe,
    chapter: usize,
    page: usize,
    top: Option<f32>,
) -> Result<GrayImage> {
    let start = Instant::now();
    let facing = config.facing_geometry(probe);
    let pixels = match (top, facing) {
        (Some(top), _) if probe.flow_pages.is_some() => hidden_flows::capture_scroll(probe, top)?,
        (Some(top), _) => probe.capture_range(probe.scroll_range(top))?,
        (None, Some(geometry)) => capture_facing_pages(config, probe, page, geometry)?,
        (None, None) => probe.capture(page)?,
    };
    eprintln!(
        "reader chapter={} page={} paint_us={}",
        chapter + 1,
        page + 1,
        start.elapsed().as_micros(),
    );
    let height = probe.settings.height;
    let width = facing.map_or(probe.settings.width, |geometry| geometry.width);
    if pixels.len() != (width * height) as usize {
        return Err("The page has incorrect dimensions".into());
    }
    Ok(GrayImage {
        width,
        height,
        pixels,
    })
}

fn capture_facing_pages(
    config: &BookConfig,
    probe: &mut Probe,
    page: usize,
    geometry: FacingGeometry,
) -> Result<Vec<u8>> {
    if page >= probe.page_count() {
        return Err("That page is unavailable".into());
    }
    let width = geometry.leaf_width() as usize;
    let stride = geometry.width as usize;
    let height = probe.settings.height as usize;
    let mut frame = vec![255; stride * height];
    for (column, x) in frame_columns(config, probe, page) {
        let pixels = probe.capture(column)?;
        if pixels.len() != width * height {
            return Err("A facing page has incorrect dimensions".into());
        }
        for (row, source) in frame
            .chunks_exact_mut(stride)
            .zip(pixels.chunks_exact(width))
        {
            row[x as usize..x as usize + width].copy_from_slice(source);
        }
    }
    Ok(frame)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FACING_PAGE_WIDTH: u32 = FacingGeometry { width: WIDTH }.leaf_width();

    fn example(book: &str, font_size: f32, facing_pages: bool) -> Reading {
        Reading::open(BookConfig {
            viewport: ReadingViewport::PORTRAIT,
            user_hyphenation: Default::default(),
            user_styles: Default::default(),
            chapter_offsets: Default::default(),
            quote_prefixes: Default::default(),
            screen_pages: Default::default(),
            eager_layouts: Default::default(),
            folder_snapshot: None,
            engine: Engine::Parley,
            book: crate::test_fixture(book),
            fonts: vec![crate::test_fixture("fonts/Silkscreen-Regular.ttf")],
            font_roles: Default::default(),
            settings: Settings {
                width: WIDTH,
                height: PAGE_HEIGHT,
                font_size,
                ..Settings::default()
            },
            scroll: false,
            facing_pages,
            hide_nonlinear: false,
            hidden_flows: Default::default(),
        })
        .unwrap()
    }

    #[test]
    fn avoid_spine_break_composes_and_routes_a_two_chapter_page() {
        use crate::user_styles::{Data, PRESETS};

        let capture_review = |reading: &Reading, name: &str| {
            let Some(directory) = std::env::var_os("READER_SELECTION_VIEWPORT_CAPTURES") else {
                return;
            };
            let directory = PathBuf::from(directory);
            std::fs::create_dir_all(&directory).unwrap();
            image::GrayImage::from_raw(
                reading.frame.width,
                reading.frame.height,
                reading.frame.pixels.clone(),
            )
            .expect("the simulated reading frame has the expected dimensions")
            .save(directory.join(name))
            .unwrap();
        };

        let preset = PRESETS
            .iter()
            .find(|preset| preset.id == "docfragment_page-break-before_avoid")
            .unwrap();
        let mut config = example("spine-flow-avoid.epub", 28.0, false).config;
        config.fonts = vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")];
        let mut styles = Data::default();
        styles.choose(1, preset.id, Some(true)).unwrap();
        config.user_styles = styles.snapshot(1).unwrap();
        let mut reading = Reading::open(config).unwrap();
        assert!(reading.probe.chapter_count() >= 2);

        reading.page = reading.probe.page_count() - 1;
        reading.frame = capture(
            &reading.config,
            &mut reading.probe,
            reading.chapter,
            reading.page,
            None,
        )
        .unwrap();
        let next = reading.config.reading_chapter(1).unwrap();
        assert!(
            spine_flow::plan(
                &reading.probe,
                reading.chapter,
                reading.page,
                &next.probe,
                1
            )
            .is_some(),
            "the fixture should leave enough room to verify spine continuation"
        );

        reading.land_at_chapter_edge(next, 1, 1).unwrap();
        assert_eq!(
            reading.chapter, 0,
            "the boundary remains owned by its first item"
        );
        assert_eq!(reading.visible_parts().len(), 2);
        // The following item is cut at the bottom of the shared page: some of its 36
        // paragraphs (numbered 0 to 35) start here, and the rest continue overleaf.
        let paragraph_starts = |text: &str| {
            (0..36)
                .filter(|n| text.contains(&format!("Continuation paragraph {n} ")))
                .collect::<Vec<u32>>()
        };
        let shared = paragraph_starts(&reading.visible_text());
        let last_shared = *shared.last().expect("the following item starts on the shared page");
        assert!(last_shared < 35, "the shared page shows only part of the following item");
        let following = reading
            .visible_parts()
            .into_iter()
            .find(|part| part.chapter == 1)
            .unwrap();
        let next_probe = reading.probe_for_chapter(1).unwrap();
        let next_chapter_href = next_probe.chapter.clone();
        let targets = next_probe.matches("At dusk the door");
        let target = targets.first().unwrap();
        let source_y = next_probe.anchor_top(target).unwrap();
        let y = (next_probe.settings.top_margin() as f32 + following.y as f32 + source_y
            - following.range.start
            + next_probe.settings.font_size / 2.0) as u32;
        let word = (0..next_probe.settings.width)
            .step_by(4)
            .find_map(|x| reading.word_at(x as f32, y as f32))
            .expect("text in the following item should be selectable on the shared page");
        assert_eq!(word.start.chapter, next_probe.chapter);
        assert!(!reading.highlight_rects(&word).is_empty());
        let expected_links = next_probe.links_in(following.range.clone());
        assert!(!expected_links.is_empty());
        assert!(
            expected_links
                .iter()
                .all(|link| reading.links().contains(link))
        );
        let linked_text = "Return to the second tide observation";
        let link_start = next_probe.matches(linked_text).pop().unwrap();
        let mut link_end = link_start.clone();
        link_end.offset += linked_text.len();
        let link_selection = next_probe.select_range(&link_start, &link_end).unwrap();
        assert_eq!(
            reading.link_href_in_selection(&link_selection).as_deref(),
            Some("target.xhtml#destination")
        );
        let link_source_y = next_probe.anchor_top(&link_start).unwrap();
        let link_y = (next_probe.settings.top_margin() as f32 + following.y as f32 + link_source_y
            - following.range.start
            + next_probe.settings.font_size / 2.0) as u32;
        let link_hit = (link_y.saturating_sub(40)..link_y + 100)
            .step_by(2)
            .find_map(|y| {
                (0..next_probe.settings.width).step_by(4).find_map(|x| {
                    (reading.link_context_at(x as f32, y as f32)
                        == Some((next_probe.chapter.as_str(), "target.xhtml#destination")))
                    .then_some((x, y))
                })
            });
        assert!(
            link_hit.is_some(),
            "the link on the following segment should resolve from its chapter"
        );
        assert_eq!(
            reading
                .visible_search_boundary(crate::search::SearchDirection::Previous)
                .unwrap()
                .chapter,
            next_chapter_href
        );
        assert!(reading.visible_text().contains("At dusk"));
        capture_review(&reading, "reader-spine-flow-boundary.png");

        assert!(matches!(reading.turn(1).unwrap(), Change::Partial));
        assert_eq!(reading.chapter, 1);
        let overleaf = paragraph_starts(&reading.visible_text());
        assert_eq!(
            overleaf.first(),
            Some(&(last_shared + 1)),
            "the next page continues with the next paragraph, without repeating or skipping"
        );
        capture_review(&reading, "reader-spine-flow-next-page.png");
        assert!(!reading.is_continuous());
        assert!(reading.paged_frame_ready());
        assert_eq!(reading.scroll_history_top(), None);
        let anchor = reading.anchor().unwrap();
        assert_eq!(anchor.chapter, next_chapter_href);
        let restored = Reading::restore(
            reading.config.clone(),
            reading.chapter,
            reading.page,
            Some(&anchor),
        )
        .unwrap();
        assert_eq!(restored.anchor(), Some(anchor));
        assert!(restored.visible_text().contains("At dusk"));
        assert!(matches!(reading.turn(-1).unwrap(), Change::Partial));
        assert_eq!(reading.visible_parts().len(), 2);
        assert!(matches!(reading.turn(-1).unwrap(), Change::None));
        assert!(reading.seam.is_none());
        assert!(
            reading
                .visible_parts()
                .iter()
                .all(|part| part.chapter == reading.chapter)
        );
        assert!(!reading.visible_text().contains("At dusk"));
        let mut disabled_config = example("spine-flow-avoid.epub", 28.0, false).config;
        disabled_config.fonts = vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")];
        let mut disabled = Reading::open(disabled_config).unwrap();
        disabled.page = disabled.probe.page_count() - 1;
        disabled.frame = capture(
            &disabled.config,
            &mut disabled.probe,
            disabled.chapter,
            disabled.page,
            None,
        )
        .unwrap();
        assert!(matches!(disabled.turn(1).unwrap(), Change::Partial));
        assert_eq!(disabled.chapter, 1);
        assert!(disabled.seam.is_none());

        for (scroll, facing_pages) in [(true, false), (false, true)] {
            let mut config = example("spine-flow-avoid.epub", 28.0, false).config;
            config.fonts = vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")];
            config.scroll = scroll;
            config.facing_pages = facing_pages;
            let mut styles = Data::default();
            styles.choose(1, preset.id, Some(true)).unwrap();
            config.user_styles = styles.snapshot(1).unwrap();
            let mut reading = Reading::open(config).unwrap();
            reading.page = reading.probe.page_count() - 1;
            reading.frame = capture(
                &reading.config,
                &mut reading.probe,
                reading.chapter,
                reading.page,
                reading.scroll_top,
            )
            .unwrap();
            let following = reading.config.reading_chapter(1).unwrap();
            reading.land_at_chapter_edge(following, 1, 1).unwrap();
            assert!(reading.seam.is_none());
            assert_eq!(reading.chapter, 1);
        }
    }

    #[test]
    fn docfragment_avoid_break_composes_and_turns_matching_rtl_spine_items() {
        use crate::user_styles::{Data, PRESETS};

        let preset = PRESETS
            .iter()
            .find(|preset| preset.id == "docfragment_page-break-before_avoid")
            .unwrap();
        let mut config = example("rtl-notebook.epub", 28.0, false).config;
        config.fonts = vec![
            crate::test_fixture("fonts/NotoSans-Regular.ttf"),
            crate::test_fixture("fonts/NotoSansArabic-Regular.ttf"),
        ];
        let mut styles = Data::default();
        styles.choose(1, preset.id, Some(true)).unwrap();
        config.user_styles = styles.snapshot(1).unwrap();
        let mut reading = Reading::open(config).unwrap();
        assert!(reading.probe.spine_rtl);
        assert_eq!(reading.probe.chapter_count(), 2);
        let capture_review = |reading: &Reading, name: &str| {
            let Some(directory) = std::env::var_os("READER_SELECTION_VIEWPORT_CAPTURES") else {
                return;
            };
            let directory = PathBuf::from(directory);
            std::fs::create_dir_all(&directory).unwrap();
            image::GrayImage::from_raw(
                reading.frame.width,
                reading.frame.height,
                reading.frame.pixels.clone(),
            )
            .expect("the simulated reading frame has the expected dimensions")
            .save(directory.join(name))
            .unwrap();
        };

        reading.page = reading.probe.page_count() - 1;
        reading.frame = capture(
            &reading.config,
            &mut reading.probe,
            reading.chapter,
            reading.page,
            None,
        )
        .unwrap();
        assert!(matches!(reading.turn(1).unwrap(), Change::Partial));
        assert_eq!(reading.chapter, 0, "the RTL seam stays source-owned");
        assert_eq!(reading.visible_parts().len(), 2);
        assert!(reading.visible_text().contains("Translation key"));
        capture_review(&reading, "reader-spine-flow-rtl-boundary.png");

        assert!(matches!(reading.turn(1).unwrap(), Change::Partial));
        assert_eq!(reading.chapter, 1);
        assert!(reading.visible_text().contains("Notes from the quay"));
        capture_review(&reading, "reader-spine-flow-rtl-next-page.png");
        assert!(matches!(reading.turn(-1).unwrap(), Change::Partial));
        assert_eq!(reading.visible_parts().len(), 2);
        assert!(matches!(reading.turn(-1).unwrap(), Change::Partial));
        assert_eq!(reading.chapter, 0);
        assert!(reading.seam.is_none());
    }

    #[test]
    fn docfragment_avoid_break_keeps_unsupported_layout_fallbacks() {
        use crate::user_styles::Data;

        let style = || {
            let mut data = Data::default();
            data.choose(1, "docfragment_page-break-before_avoid", Some(true))
                .unwrap();
            data.snapshot(1).unwrap()
        };

        let mut vertical_config = example("vertical-chapters.epub", 28.0, false).config;
        vertical_config.user_styles = style();
        let mut vertical = Reading::open(vertical_config).unwrap();
        assert!(!vertical.probe.is_vertical());
        vertical.test_land_at_next_chapter().unwrap();
        assert!(vertical.probe.is_vertical());
        assert!(vertical.seam.is_none());
        assert_eq!(vertical.chapter, 1);

        let mut flow_config = example("field-notes-epub3.epub", 28.0, false).config;
        flow_config.user_styles = style();
        let mut flows = crate::library::hidden_flows::HiddenFlows::default();
        flows.enabled = true;
        flow_config.hidden_flows = std::rc::Rc::new(flows);
        let mut flow_reading = Reading::open(flow_config).unwrap();
        assert!(flow_reading.uses_page_flows());
        flow_reading.test_land_at_next_chapter().unwrap();
        assert!(flow_reading.seam.is_none());
        assert_eq!(flow_reading.chapter, 1);

        let mut note_config = example("in-page-footnotes.epub", 25.0, false).config;
        note_config.settings.in_page_footnotes = true;
        let notes = Reading::open(note_config).unwrap();
        assert!(notes.probe.in_page_notes.is_some());
        assert!(spine_flow::plan(&notes.probe, 0, notes.page, &notes.probe, 1).is_none());
    }

    #[test]
    fn cross_part_reading_routes_foreign_selection_links_and_preserves_host_progress() {
        use crate::user_styles::{Data, FB2_FOOTNOTES};

        let mut config = example("cross-note-quiet.fb3", 28.0, false).config;
        config.fonts = vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")];
        let mut data = Data::default();
        data.choose(1, FB2_FOOTNOTES, Some(true)).unwrap();
        config.user_styles = data.snapshot(1).unwrap();
        let reading = Reading::open(config).unwrap();
        let visible = reading.visible_text();
        assert!(visible.contains("The quiet dispatch arrived"));
        assert!(visible.contains("Rainfall reached six millimeters overnight"));
        assert_eq!(
            visible
                .matches("Rainfall reached six millimeters overnight")
                .count(),
            1
        );
        let progress = reading.anchor().unwrap();
        assert_eq!(progress.chapter, "document.xhtml");
        let band = reading
            .probe
            .foreign_band(reading.page)
            .expect("the quiet page fits the note");
        let (start, end) = {
            let block = band
                .layout
                .note
                .source
                .blocks
                .iter()
                .find(|block| {
                    band.layout.note.blocks.contains(&block.key) && block.text.contains("six")
                })
                .unwrap();
            let offset = block.text.find("six").unwrap();
            let anchor = |offset| Anchor {
                raw_caret: None,
                book: band.layout.note.book,
                chapter: band.layout.note.chapter.clone(),
                revision: band.layout.note.source.revision,
                block: block.key,
                offset,
                illustration: None,
                side_bias: None,
            };
            (anchor(offset), anchor(offset + "six".len()))
        };
        let selected = band.layout.note_select_range(&start, &end).unwrap();
        let rect = reading.highlight_rects(&selected)[0];
        let hit = (rect.y.max(0)..rect.y + rect.height)
            .find_map(|y| {
                (rect.x.max(0)..rect.x + rect.width).find_map(|x| {
                    reading
                        .word_at(x as f32 + 0.5, y as f32 + 0.5)
                        .filter(|word| word.text == "six")
                        .map(|word| (x as f32 + 0.5, y as f32 + 0.5, word))
                })
            })
            .expect("the note's painted word must be selectable");
        assert_eq!(hit.2, selected);
        assert_eq!(
            reading.probe.word_at(reading.page, hit.0, hit.1),
            Some(selected.clone())
        );
        assert_eq!(reading.rendered_quote(&start, &end).unwrap(), selected);
        assert_eq!(
            reading.probe.selection_rects(reading.page, &selected),
            reading.highlight_rects(&selected)
        );
        let (label, href, rects) = band
            .layout
            .note_links()
            .into_iter()
            .find(|(label, _, _)| label == "Return to dispatch")
            .unwrap();
        assert_eq!(label, "Return to dispatch");
        let note_link = band
            .layout
            .note_link_selections()
            .into_iter()
            .find(|(selection, _)| selection.text == label)
            .expect("the foreign note link should join page-link navigation");
        assert_eq!(
            reading.link_context_in_selection(&note_link.0),
            Some((band.layout.note.chapter.clone(), note_link.1.clone()))
        );
        assert!(reading.page_link_selections().contains(&note_link.0));
        let link_rect = rects[0];
        let link_hit = (link_rect.y + band.y_offset(reading.page) as i32
            ..link_rect.y + band.y_offset(reading.page) as i32 + link_rect.height)
            .find_map(|y| {
                (link_rect.x..link_rect.x + link_rect.width).find_map(|x| {
                    let (x, y) = (x as f32 + 0.5, y as f32 + 0.5);
                    (reading.link_context_at(x, y)
                        == Some((band.layout.note.chapter.as_str(), href)))
                    .then_some((x, y))
                })
            })
            .expect("the note backlink must be hittable");
        let target = reading.link_at(link_hit.0, link_hit.1).unwrap();
        assert_eq!(target.path, "document.xhtml");
        assert_eq!(target.fragment.as_deref(), Some("dispatch"));
        let (_, reference) = reading.note_reference_at(link_hit.0, link_hit.1).unwrap();
        assert_eq!(reference.text, "Return to dispatch");
        assert_eq!(reference.start.chapter, band.layout.note.chapter);
        let host_start = reading.probe.matches("quiet").pop().unwrap();
        let mut host_end = host_start.clone();
        host_end.offset += "quiet".len();
        let host = reading.probe.select_range(&host_start, &host_end).unwrap();
        assert!(reading.extend_saved_quote(&host, &selected).is_err());
        assert!(reading.extend_saved_quote(&selected, &host).is_err());
        assert_eq!(reading.anchor(), Some(progress));
        let margin_y =
            (reading.probe.settings.top_margin() + band.y_offset(reading.page)) as f32 + 1.0;
        assert!(reading.word_at(1.0, margin_y).is_none());
        assert!(reading.link_at(1.0, margin_y).is_none());
    }

    #[test]
    fn publisher_signed_margins_route_reading_taps_and_paint_restored_highlights() {
        let mut config = example("render-signed-margins.epub", 40.0, false).config;
        config.fonts = vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")];
        config.settings.line_height = 1.20;
        let regular = Reading::open(config.clone()).unwrap();
        config.settings.publisher_signed_horizontal_margins = true;
        for (phrase, outer_x, href) in [("Ashore", 43, "#west"), ("wind", 1222, "#east")] {
            let saved = regular.probe.matches(phrase).pop().unwrap();
            let end = crate::Anchor {
                raw_caret: None,
                offset: saved.offset + phrase.len(),
                ..saved.clone()
            };
            for scroll in [false, true] {
                config.scroll = scroll;
                let reading = Reading::restore(config.clone(), 0, 0, Some(&saved)).unwrap();
                assert_eq!(reading.anchor(), Some(saved.clone()));
                let quote = reading.anchored_quote(&saved, &end).unwrap();
                let rectangles = reading.highlight_rects(&quote);
                let rect = rectangles[0];
                let y = (rect.y + rect.height / 2) as f32;
                assert!((rect.x..rect.x + rect.width).contains(&outer_x));
                assert_eq!(reading.word_at(outer_x as f32, y), Some(quote));
                assert_eq!(reading.link_href_at(outer_x as f32, y), Some(href));
                let paint = PagePaint::full(false);
                let marked = reading.marked_frame(&[], &rectangles, &paint);
                assert_eq!((marked.width, marked.height), (WIDTH, PAGE_HEIGHT));
                assert!((rect.y..rect.y + rect.height).any(|row| {
                    let index = (row as u32 * WIDTH + outer_x as u32) as usize;
                    reading.frame.pixels[index] != marked.pixels[index]
                }));
            }
        }
    }

    #[test]
    fn cover_and_blank_spine_pages_turn_both_ways_and_restore_their_location() {
        use std::io::{Cursor, Read, Write};

        let original = std::fs::File::open(crate::test_fixture("field-notes-epub3.epub")).unwrap();
        let mut archive = zip::ZipArchive::new(original).unwrap();
        let path =
            std::env::temp_dir().join(format!("reader-spine-cover-{}.epub", std::process::id()));
        let mut output = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        let cover = r#"<html><body id="cover"><div><svg xmlns="http://www.w3.org/2000/svg"
            xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 500 2300">
            <image width="500" height="2300" xlink:href="../images/shore.png"/></svg></div></body></html>"#;
        let blank = "<html><body><p> </p></body></html>";
        let chapter = r#"<html><body><div id="first">Opening sentence.</div>
            <img src="../images/shore.png"/><p id="end">Last words.</p></body></html>"#;
        let mut photo = Cursor::new(Vec::new());
        let art = image::GrayImage::from_fn(500, 2300, |x, _| {
            image::Luma([if x < 250 { 40 } else { 180 }])
        });
        image::DynamicImage::ImageLuma8(art)
            .write_to(&mut photo, image::ImageFormat::Png)
            .unwrap();
        for index in 0..archive.len() {
            let mut file = archive.by_index(index).unwrap();
            output.start_file(file.name(), opts).unwrap();
            match file.name() {
                "EPUB/package.opf" => {
                    let mut xml = String::new();
                    file.read_to_string(&mut xml).unwrap();
                    let xml = xml.replace("</manifest>", r#"<item id="blank" href="blank.xhtml" media-type="application/xhtml+xml"/></manifest>"#)
                        .replace(r#"<itemref idref="resource-2"/>"#, r#"<itemref idref="blank"/><itemref idref="resource-2"/>"#);
                    output.write_all(xml.as_bytes()).unwrap();
                }
                "EPUB/chapters/shore.xhtml" => output.write_all(cover.as_bytes()).unwrap(),
                "EPUB/chapters/dusk.xhtml" => output.write_all(chapter.as_bytes()).unwrap(),
                "EPUB/images/shore.png" => output.write_all(photo.get_ref()).unwrap(),
                _ => {
                    std::io::copy(&mut file, &mut output).unwrap();
                }
            }
        }
        output.start_file("EPUB/blank.xhtml", opts).unwrap();
        output.write_all(blank.as_bytes()).unwrap();
        output.finish().unwrap();

        let mut config = example("field-notes-epub3.epub", 28.0, false).config;
        config.book = path.clone();
        config.chapter_offsets = Default::default();
        let mut reading = Reading::open(config.clone()).unwrap();
        assert_eq!(reading.probe.page_count(), 1);
        assert!(reading.frame.pixels.iter().filter(|&&p| p == 40).count() > 1000);
        let cover_anchor = reading.anchor().unwrap();
        assert_eq!(reading.probe.fragment("cover"), Some(cover_anchor.clone()));
        assert_eq!(reading.probe.page_for(&cover_anchor), Some(0));
        assert_eq!(
            reading
                .open_illustration("EPUB/images/shore.png")
                .unwrap()
                .page_size(),
            (500.0, 2300.0)
        );
        reading.turn(1).unwrap();
        assert_eq!((reading.chapter, reading.page), (1, 0));
        assert!(reading.frame.pixels.iter().all(|&p| p == 255));
        let mut restored_blank =
            Reading::restore(config.clone(), 1, 0, reading.anchor().as_ref()).unwrap();
        restored_blank.turn(1).unwrap();
        assert_eq!(restored_blank.chapter, 2);
        let end = restored_blank.probe.fragment("end").unwrap();
        restored_blank.jump_to_anchor(2, &end).unwrap();
        assert_eq!(restored_blank.anchor(), Some(end.clone()));
        let mut restored = Reading::restore(config, 2, 0, Some(&end)).unwrap();
        assert_eq!(restored.anchor(), Some(end));
        restored.go_to_page(2, 0).unwrap();
        restored.turn(-1).unwrap();
        assert_eq!(restored.chapter, 1);
        restored.turn(-1).unwrap();
        assert_eq!(restored.anchor(), Some(cover_anchor));
        std::fs::remove_file(path).unwrap();
    }

    fn first_hit<T>(mut hit: impl FnMut(f32, f32) -> Option<T>) -> Option<(f32, f32, T)> {
        for y in (0..PAGE_HEIGHT).step_by(9) {
            for x in (0..FACING_PAGE_WIDTH).step_by(9) {
                if let Some(result) = hit(x as f32, y as f32) {
                    return Some((x as f32, y as f32, result));
                }
            }
        }
        None
    }

    #[test]
    fn facing_pages_apply_independent_margins_to_each_leaf_and_keep_the_gutter_clean() {
        let mut reading = example("long-chapter.epub", 42.0, true);
        let settings = reading.config.settings;
        assert!(reading.uses_facing_pages() && reading.last_visible_page() == 1);
        let before = reading.frame.pixels.clone();
        reading
            .reflow(Settings {
                margin_left: Some(66),
                margin_right: Some(42),
                ..settings
            })
            .unwrap();
        let after = &reading.frame.pixels;
        let gutter = FACING_GUTTER as usize;
        let width = FACING_PAGE_WIDTH as usize;
        for (a, c) in before
            .chunks_exact(WIDTH as usize)
            .zip(after.chunks_exact(WIDTH as usize))
        {
            assert!(c[width..width + gutter].iter().all(|&v| v == 255));
            for base in [0, width + gutter] {
                assert!(a[base..base + width - 12] == c[base + 12..base + width]);
            }
        }
    }

    #[test]
    fn facing_pages_rasterize_and_select_both_current_leaves() {
        let mut reading = example("long-chapter.epub", 42.0, true);
        assert_eq!(reading.config.settings.width, WIDTH);
        assert_eq!(reading.probe.settings.width, FACING_PAGE_WIDTH);
        assert_eq!(reading.last_visible_page(), 1);
        assert_eq!(reading.frame.pixels.len(), (WIDTH * PAGE_HEIGHT) as usize);

        let width = FACING_PAGE_WIDTH as usize;
        let right = width + FACING_GUTTER as usize;
        let left_pixels = reading.probe.capture(0).unwrap();
        let right_pixels = reading.probe.capture(1).unwrap();
        assert_ne!(left_pixels, right_pixels);
        assert!(right_pixels.iter().any(|&pixel| pixel < 255));
        for (y, row) in reading
            .frame
            .pixels
            .chunks_exact(WIDTH as usize)
            .enumerate()
        {
            let offset = y * width;
            assert_eq!(&row[..width], &left_pixels[offset..offset + width]);
            assert!(row[width..right].iter().all(|&pixel| pixel == 255));
            assert_eq!(&row[right..], &right_pixels[offset..offset + width]);
        }

        let (left_x, left_y, left_word) = first_hit(|x, y| reading.probe.word_at(0, x, y)).unwrap();
        let (right_x, right_y, right_word) =
            first_hit(|x, y| reading.probe.word_at(1, x, y)).unwrap();
        assert_eq!(reading.word_at(left_x, left_y), Some(left_word.clone()));
        assert_eq!(
            reading.word_at(right_x + right as f32, right_y),
            Some(right_word.clone())
        );
        assert_eq!(reading.word_at(WIDTH as f32 / 2.0, right_y), None);
        let selection = reading
            .probe
            .select_range(&left_word.start, &right_word.end)
            .unwrap();
        let rects = reading.highlight_rects(&selection);
        assert!(rects.iter().any(|rect| rect.x + rect.width <= width as i32));
        assert!(rects.iter().any(|rect| rect.x >= right as i32));
        assert!(rects.iter().all(|rect| rect.x + rect.width <= WIDTH as i32));
        let thumbnail = page_thumbnail(&mut reading.probe, 1).unwrap();
        assert_eq!(thumbnail.light.width, FACING_PAGE_WIDTH * 280 / PAGE_HEIGHT);
    }

    #[test]
    fn in_page_notes_compose_on_each_facing_leaf_at_its_own_origin() {
        let config = BookConfig {
            viewport: ReadingViewport::PORTRAIT,
            user_hyphenation: Default::default(),
            user_styles: Default::default(),
            chapter_offsets: Default::default(),
            quote_prefixes: Default::default(),
            screen_pages: Default::default(),
            eager_layouts: Default::default(),
            folder_snapshot: None,
            engine: Engine::Parley,
            book: crate::test_fixture("in-page-footnotes.epub"),
            fonts: vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")],
            font_roles: Default::default(),
            settings: Settings {
                width: WIDTH,
                height: PAGE_HEIGHT,
                font_size: 25.0,
                in_page_footnotes: true,
                ..Settings::default()
            },
            scroll: false,
            facing_pages: true,
            hide_nonlinear: false,
            hidden_flows: Default::default(),
        };
        let reading = Reading::restore(config, 1, 0, None).unwrap();
        assert!(reading.uses_facing_pages());
        assert!(reading.probe.in_page_notes.is_some());
        let right = FacingGeometry { width: WIDTH }.right_origin();
        let parts = reading.visible_parts();
        // Each leaf keeps its own horizontal origin for its body text.
        assert!(parts.iter().any(|part| part.x == 0 && part.y == 0));
        assert!(parts.iter().any(|part| part.x == right && part.y == 0));

        // The right leaf's body text accepts hits at its own origin.
        let right_hit = (0..PAGE_HEIGHT)
            .step_by(9)
            .flat_map(|y| (right..WIDTH).step_by(9).map(move |x| (x, y)))
            .find(|&(x, y)| reading.word_at(x as f32, y as f32).is_some());
        assert!(
            right_hit.is_some(),
            "the right leaf should accept a word hit"
        );

        // A note band on any leaf accepts hits and highlights inside its own leaf.
        let band = parts
            .iter()
            .find(|part| part.y > 0)
            .expect("the spread should carry a note band");
        let top = band.y + reading.probe.settings.top_margin();
        let (x, y, word) = (band.x..band.x + FACING_PAGE_WIDTH)
            .step_by(3)
            .flat_map(|x| (top..PAGE_HEIGHT).step_by(3).map(move |y| (x, y)))
            .find_map(|(x, y)| reading.word_at(x as f32, y as f32).map(|word| (x, y, word)))
            .expect("the note band should accept a word hit");
        assert_eq!(reading.word_at(x as f32, y as f32), Some(word.clone()));
        let selection = reading.probe.select_range(&word.start, &word.end).unwrap();
        let rects = reading.highlight_rects(&selection);
        assert!(!rects.is_empty());
        assert!(rects.iter().all(|rect| rect.x + rect.width <= WIDTH as i32));
        assert!(rects.iter().any(|rect| rect.x >= band.x as i32
            && rect.x < (band.x + FACING_PAGE_WIDTH) as i32));
    }

    #[test]
    fn publisher_render_mode_stays_on_for_facing_leaves_and_scroll() {
        let settings = crate::PublisherRenderMode::Web.apply(Settings {
            width: WIDTH,
            height: PAGE_HEIGHT,
            font_size: 25.0,
            ..Settings::default()
        });
        let config = |scroll, facing_pages| BookConfig {
            viewport: ReadingViewport::PORTRAIT,
            user_hyphenation: Default::default(),
            user_styles: Default::default(),
            chapter_offsets: Default::default(),
            quote_prefixes: Default::default(),
            screen_pages: Default::default(),
            eager_layouts: Default::default(),
            folder_snapshot: None,
            engine: Engine::Parley,
            book: crate::test_fixture("render-mode-composition.epub"),
            fonts: vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")],
            font_roles: Default::default(),
            settings,
            scroll,
            facing_pages,
            hide_nonlinear: false,
            hidden_flows: Default::default(),
        };

        let facing = Reading::restore(config(false, true), 0, 0, None).unwrap();
        assert!(facing.uses_facing_pages());
        assert_eq!(
            facing.probe.settings.publisher_render_mode,
            Some(crate::PublisherRenderMode::Web)
        );

        let continuous = Reading::restore(config(true, false), 0, 0, None).unwrap();
        assert_eq!(
            continuous.probe.settings.publisher_render_mode,
            Some(crate::PublisherRenderMode::Web)
        );
    }

    #[test]
    fn publisher_render_mode_stays_on_for_a_right_to_left_book() {
        let settings = crate::PublisherRenderMode::Web.apply(Settings {
            width: WIDTH,
            height: PAGE_HEIGHT,
            font_size: 25.0,
            ..Settings::default()
        });
        let reading = Reading::restore(
            BookConfig {
                viewport: ReadingViewport::PORTRAIT,
                user_hyphenation: Default::default(),
                user_styles: Default::default(),
                chapter_offsets: Default::default(),
                quote_prefixes: Default::default(),
                screen_pages: Default::default(),
                eager_layouts: Default::default(),
                folder_snapshot: None,
                engine: Engine::Parley,
                book: crate::test_fixture("rtl-notebook.epub"),
                fonts: vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")],
                font_roles: Default::default(),
                settings,
                scroll: false,
                facing_pages: false,
                hide_nonlinear: false,
                hidden_flows: Default::default(),
            },
            0,
            0,
            None,
        )
        .unwrap();
        assert_eq!(
            reading.probe.settings.publisher_render_mode,
            Some(crate::PublisherRenderMode::Web)
        );
    }

    #[test]
    fn publisher_render_modes_change_the_scroll_layout() {
        let bottom = |mode: crate::PublisherRenderMode| {
            let settings = mode.apply(Settings {
                width: WIDTH,
                height: PAGE_HEIGHT,
                font_size: 25.0,
                ..Settings::default()
            });
            let reading = Reading::restore(
                BookConfig {
                    viewport: ReadingViewport::PORTRAIT,
                    user_hyphenation: Default::default(),
                    user_styles: Default::default(),
                    chapter_offsets: Default::default(),
                    quote_prefixes: Default::default(),
                    screen_pages: Default::default(),
                    eager_layouts: Default::default(),
                    folder_snapshot: None,
                    engine: Engine::Parley,
                    book: crate::test_fixture("render-mode-composition.epub"),
                    fonts: vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")],
                    font_roles: Default::default(),
                    settings,
                    scroll: true,
                    facing_pages: false,
                    hide_nonlinear: false,
                    hidden_flows: Default::default(),
                },
                0,
                0,
                None,
            )
            .unwrap();
            reading
                .probe
                .lines
                .iter()
                .map(|line| line.bottom)
                .fold(0.0f32, f32::max)
        };
        // KOReader's scroll full height is 1655 px for Legacy and 1580 px for Flat on this fixture.
        assert_ne!(
            bottom(crate::PublisherRenderMode::Legacy),
            bottom(crate::PublisherRenderMode::Flat)
        );
    }

    #[test]
    fn publisher_render_mode_stays_on_with_publisher_css_off_and_scroll() {
        let settings = crate::PublisherRenderMode::Web.apply(Settings {
            width: WIDTH,
            height: PAGE_HEIGHT,
            font_size: 25.0,
            publisher_styles: false,
            ..Settings::default()
        });
        let config = |scroll| BookConfig {
            viewport: ReadingViewport::PORTRAIT,
            user_hyphenation: Default::default(),
            user_styles: Default::default(),
            chapter_offsets: Default::default(),
            quote_prefixes: Default::default(),
            screen_pages: Default::default(),
            eager_layouts: Default::default(),
            folder_snapshot: None,
            engine: Engine::Parley,
            book: crate::test_fixture("render-mode-composition.epub"),
            fonts: vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")],
            font_roles: Default::default(),
            settings,
            scroll,
            facing_pages: false,
            hide_nonlinear: false,
            hidden_flows: Default::default(),
        };
        let paged = Reading::restore(config(false), 0, 0, None).unwrap();
        assert_eq!(
            paged.probe.settings.publisher_render_mode,
            Some(crate::PublisherRenderMode::Web)
        );
        assert!(paged.probe.page_count() >= 1);
        let continuous = Reading::restore(config(true), 0, 0, None).unwrap();
        assert_eq!(
            continuous.probe.settings.publisher_render_mode,
            Some(crate::PublisherRenderMode::Web)
        );
    }

    #[test]
    fn contrast_repaints_both_facing_leaves_and_scroll_without_replacing_their_geometry() {
        let mut reading = example("long-chapter.epub", 42.0, true);
        let (x, y, word) = first_hit(|x, y| reading.probe.word_at(1, x, y)).unwrap();
        let right = (FACING_PAGE_WIDTH + FACING_GUTTER) as f32;
        let anchor = reading.anchor();
        let lines = reading.probe.lines.as_ptr();
        let before = reading.frame.pixels.clone();
        let pages = reading.probe.page_count();
        reading
            .reflow(Settings {
                font_gamma_index: 25,
                ..reading.config.settings
            })
            .unwrap();
        assert_eq!(reading.probe.settings.width, FACING_PAGE_WIDTH);
        assert_eq!(reading.config.settings.width, WIDTH);
        assert_eq!(reading.last_visible_page(), 1);
        assert_eq!(reading.probe.page_count(), pages);
        assert_eq!(reading.probe.lines.as_ptr(), lines);
        assert_eq!(reading.anchor(), anchor);
        assert_eq!(reading.word_at(x + right, y), Some(word));
        assert_ne!(reading.frame.pixels, before);
        reading
            .reflow(Settings {
                font_gamma_index: 15,
                ..reading.config.settings
            })
            .unwrap();
        assert_eq!(reading.frame.pixels, before);

        reading.set_scroll(true).unwrap();
        reading.scroll(reading.scroll_top.unwrap(), 185.0).unwrap();
        let top = reading.scroll_top;
        let anchor = reading.anchor();
        let lines = reading.probe.lines.as_ptr();
        let before = reading.frame.pixels.clone();
        reading
            .reflow(Settings {
                font_gamma_index: 25,
                ..reading.config.settings
            })
            .unwrap();
        assert_eq!(reading.scroll_top, top);
        assert_eq!(reading.anchor(), anchor);
        assert_eq!(reading.probe.lines.as_ptr(), lines);
        assert_ne!(reading.frame.pixels, before);
        reading
            .reflow(Settings {
                font_gamma_index: 15,
                ..reading.config.settings
            })
            .unwrap();
        assert_eq!(reading.frame.pixels, before);
    }

    #[test]
    fn automatic_turn_uses_signed_fractional_scroll_and_whole_page_motion() {
        let mut scrolling = example("long-chapter.epub", 42.0, false);
        scrolling.set_scroll(true).unwrap();
        let start = scrolling.scroll_top.unwrap();
        let viewport = (scrolling.config.settings.text_height() as f32 - 90.0).max(1.0);
        scrolling.turns.next_refresh = Instant::now();
        assert_eq!(scrolling.automatic_turn(5), Change::Partial);
        let middle = scrolling.scroll_top.unwrap();
        assert!((middle - (start + viewport * 0.5)).abs() < 1.0);

        scrolling.turns.next_refresh = Instant::now();
        assert_eq!(scrolling.automatic_turn(-5), Change::Partial);
        assert!((scrolling.scroll_top.unwrap() - start).abs() < 1.0);

        let mut paged = example("long-chapter.epub", 42.0, false);
        paged.turns.next_refresh = Instant::now();
        assert_eq!(paged.automatic_turn(20), Change::Partial);
        assert_eq!(paged.page, 2);
        paged.turns.next_refresh = Instant::now();
        assert_eq!(paged.automatic_turn(-20), Change::Partial);
        assert_eq!(paged.page, 0);

        let mut fractional_paged = example("long-chapter.epub", 42.0, false);
        fractional_paged.turns.next_refresh = Instant::now();
        assert_eq!(fractional_paged.automatic_turn(11), Change::Partial);
        assert_eq!(fractional_paged.page, 2);
        fractional_paged.turns.next_refresh = Instant::now();
        assert_eq!(fractional_paged.automatic_turn(-11), Change::Partial);
        assert_eq!(fractional_paged.page, 0);
    }

    #[test]
    fn continuous_scroll_prefetches_the_next_screen_at_its_exact_offset() {
        let mut reading = example("long-chapter.epub", 42.0, false);
        reading.set_scroll(true).unwrap();
        let start = reading.scroll_top.unwrap();
        let (page, target) = reading.prefetch_target().unwrap();
        let target = target.expect("continuous scroll cache entries include their offset");
        assert_eq!(page, reading.probe.page_at(target));

        let due = reading.prefetch.expect("scroll prefetch is scheduled") + PREFETCH_DELAY;
        assert_eq!(reading.tick(due), Change::None);
        assert_eq!(reading.adjacent.len(), 1);
        assert_eq!(reading.adjacent[0].page, page);
        assert_eq!(reading.adjacent[0].scroll_top, Some(target));

        // Mark the cached frame so the test proves scroll() consumes it instead
        // of synchronously capturing an equivalent replacement.
        reading.adjacent[0].frame.pixels.fill(17);
        assert_eq!(
            reading.scroll(start, target - start).unwrap(),
            Change::Partial
        );
        assert_eq!(reading.scroll_top, Some(target));
        assert!(reading.frame.pixels.iter().all(|pixel| *pixel == 17));
    }

    #[test]
    fn scroll_page_overlap_repeats_configured_lines_and_marks_the_repeated_area() {
        let mut reading = example("long-chapter.epub", 42.0, false);
        reading.set_scroll(true).unwrap();
        let settings = Settings {
            page_overlap_enabled: true,
            page_overlap_lines: 2,
            page_overlap_style: crate::PageOverlapStyle::Dim,
            ..reading.config.settings
        };
        let overlap = settings.page_overlap_height();
        reading.reflow(settings).unwrap();

        let start = reading.scroll_top.unwrap();
        let viewport = (settings.text_height() as f32 - 90.0).max(1.0);
        reading.turns.next_refresh = Instant::now();
        assert_eq!(reading.input(Input::PageForward), Change::Partial);
        assert!((reading.scroll_top.unwrap() - (start + viewport - overlap)).abs() < 1.0);

        let plain = capture(
            &reading.config,
            &mut reading.probe,
            reading.chapter,
            reading.page,
            reading.scroll_top,
        )
        .unwrap();
        assert_ne!(reading.frame.pixels, plain.pixels);
        if let Some(path) = std::env::var_os("READER_PAGE_OVERLAP_SCREENSHOT") {
            image::GrayImage::from_raw(WIDTH, reading.frame.height, reading.frame.pixels.clone())
                .expect("The captured reading frame has valid dimensions")
                .save(path)
                .unwrap();
        }

        // A direct pan remains a pan; overlap applies to page turns only.
        let before_pan = reading.scroll_top.unwrap();
        reading.turns.next_refresh = Instant::now();
        assert_eq!(
            reading.input(Input::Swipe {
                dx: 0.0,
                dy: -160.0,
                start_y: PAGE_HEIGHT as f32 / 2.0,
            }),
            Change::Partial
        );
        assert!((reading.scroll_top.unwrap() - (before_pan + 160.0)).abs() < 1.0);
    }

    #[test]
    fn automatic_scroll_overlap_applies_in_both_directions_and_can_be_hidden() {
        let mut reading = example("long-chapter.epub", 42.0, false);
        reading.set_scroll(true).unwrap();
        let settings = Settings {
            page_overlap_enabled: true,
            page_overlap_lines: 3,
            page_overlap_style: crate::PageOverlapStyle::Dim,
            ..reading.config.settings
        };
        let overlap = settings.page_overlap_height();
        reading.reflow(settings).unwrap();
        let start = reading.scroll_top.unwrap();
        let viewport = (settings.text_height() as f32 - 90.0).max(1.0);

        reading.turns.next_refresh = Instant::now();
        assert_eq!(reading.automatic_turn(5), Change::Partial);
        let middle = reading.scroll_top.unwrap();
        assert!((middle - (start + viewport * 0.5 - overlap)).abs() < 1.0);
        let plain = capture(
            &reading.config,
            &mut reading.probe,
            reading.chapter,
            reading.page,
            reading.scroll_top,
        )
        .unwrap();
        assert_eq!(reading.frame.pixels, plain.pixels);

        reading.turns.next_refresh = Instant::now();
        assert_eq!(reading.automatic_turn(-5), Change::Partial);
        assert!((reading.scroll_top.unwrap() - start).abs() < 1.0);

        reading.turns.next_refresh = Instant::now();
        assert_eq!(reading.automatic_turn(10), Change::Partial);
        assert!((reading.scroll_top.unwrap() - (start + viewport - overlap)).abs() < 1.0);
        let plain = capture(
            &reading.config,
            &mut reading.probe,
            reading.chapter,
            reading.page,
            reading.scroll_top,
        )
        .unwrap();
        assert_ne!(reading.frame.pixels, plain.pixels);
    }

    #[test]
    fn scroll_overlap_indicator_is_suppressed_near_the_end_of_a_chapter() {
        let mut reading = example("long-chapter.epub", 42.0, false);
        reading.set_scroll(true).unwrap();
        let settings = Settings {
            page_overlap_enabled: true,
            page_overlap_lines: 2,
            page_overlap_style: crate::PageOverlapStyle::Dim,
            ..reading.config.settings
        };
        reading.reflow(settings).unwrap();
        let end = reading.probe.scroll_end();
        let current = reading.scroll_top.unwrap();
        reading.scroll(current, end - 100.0 - current).unwrap();
        assert!((reading.scroll_top.unwrap() - (end - 100.0)).abs() < 1.0);

        reading.turns.next_refresh = Instant::now();
        assert_eq!(reading.input(Input::PageForward), Change::Partial);
        assert_eq!(reading.scroll_top, Some(end));
        let plain = capture(
            &reading.config,
            &mut reading.probe,
            reading.chapter,
            reading.page,
            reading.scroll_top,
        )
        .unwrap();
        assert_eq!(reading.frame.pixels, plain.pixels);
    }

    #[test]
    fn page_overlap_styles_render_their_stock_marker_shapes() {
        let mut none = GrayImage {
            width: 100,
            height: 100,
            pixels: vec![220; 10_000],
        };
        let source = none.pixels.clone();
        paint_page_overlap(&mut none, true, 20, crate::PageOverlapStyle::None);
        assert_eq!(none.pixels, source);

        let mut dim = GrayImage {
            width: 100,
            height: 100,
            pixels: source.clone(),
        };
        paint_page_overlap(&mut dim, true, 20, crate::PageOverlapStyle::Dim);
        assert_eq!(dim.pixels[0], 237);
        assert_eq!(dim.pixels[20 * 100], 220);

        let mut arrow = GrayImage {
            width: 100,
            height: 100,
            pixels: source.clone(),
        };
        paint_page_overlap(&mut arrow, true, 20, crate::PageOverlapStyle::Arrow);
        assert_eq!(arrow.pixels[20 * 100 + 3], 64);
        assert_eq!(arrow.pixels[20 * 100 + 13], 64);
        assert_eq!(arrow.pixels[20 * 100 + 14], 220);
        assert_eq!(arrow.pixels[12 * 100 + 3], 64);
        assert_eq!(arrow.pixels[12 * 100 + 4], 220);

        let mut line = GrayImage {
            width: 100,
            height: 100,
            pixels: source.clone(),
        };
        paint_page_overlap(&mut line, true, 20, crate::PageOverlapStyle::Line);
        assert!(
            line.pixels[20 * 100..23 * 100]
                .iter()
                .all(|&pixel| pixel == 136)
        );

        let mut dashed = GrayImage {
            width: 100,
            height: 100,
            pixels: source,
        };
        paint_page_overlap(&mut dashed, true, 20, crate::PageOverlapStyle::DashedLine);
        assert_eq!(dashed.pixels[20 * 100], 136);
        assert_eq!(dashed.pixels[20 * 100 + 15], 220);
    }

    #[test]
    fn links_in_the_right_leaf_keep_their_original_destination() {
        let mut reading = example("field-notes-epub3.epub", 84.0, true);
        let (page, (x, y, destination)) = (1..reading.probe.page_count())
            .step_by(2)
            .find_map(|page| {
                first_hit(|x, y| reading.probe.link_at(page, x, y)).map(|hit| (page, hit))
            })
            .expect("The linked EPUB fixture has a link on an even-numbered leaf");
        reading.go_to_page(0, page - 1).unwrap();
        assert_eq!(
            reading.link_at(x + (FACING_PAGE_WIDTH + FACING_GUTTER) as f32, y),
            Some(destination.clone())
        );
        assert!(reading.links().iter().any(|(_, link)| *link == destination));
        assert_eq!(reading.link_at(WIDTH as f32 / 2.0, y), None);
    }

    #[test]
    fn facing_page_presses_step_by_a_spread_and_focus_survives_layout_changes() {
        let mut reading = example("long-chapter.epub", 42.0, true);
        let now = Instant::now();
        reading.turns.next_refresh = now + PAGE_REFRESH_GAP;
        for input in [
            Input::PageForward,
            Input::PageForward,
            Input::PageBack,
            Input::PageForward,
        ] {
            assert_eq!(reading.input(input), Change::None);
        }
        assert_eq!(reading.tick(now + PAGE_REFRESH_GAP), Change::Partial);
        assert_eq!(reading.page, 4);
        let anchor = reading
            .probe
            .anchor_in(reading.probe.page_range(5))
            .unwrap();
        reading.jump_to_anchor(0, &anchor).unwrap();
        assert_eq!(reading.page, 5);
        assert_eq!(reading.anchor(), Some(anchor.clone()));
        reading.set_facing_pages(false).unwrap();
        assert_eq!(reading.probe.settings.width, WIDTH);
        assert_eq!(reading.anchor(), Some(anchor.clone()));
        reading.set_facing_pages(true).unwrap();
        assert_eq!(reading.anchor(), Some(anchor.clone()));
        reading.set_scroll(true).unwrap();
        assert!(reading.config.facing_pages);
        assert_eq!(reading.probe.settings.width, WIDTH);
        assert_eq!(reading.anchor(), Some(anchor.clone()));
        reading.set_scroll(false).unwrap();
        assert_eq!(reading.probe.settings.width, FACING_PAGE_WIDTH);
        assert_eq!(reading.anchor(), Some(anchor));
    }

    #[test]
    fn night_pages_preserve_illustrations_on_both_sized_views_and_in_skim() {
        fn find_image(reading: &Reading) -> (usize, Range<usize>, Range<usize>) {
            let probe = &reading.probe;
            let crate::Renderer::Parley(layout) = &probe.renderer else {
                unreachable!()
            };
            (0..probe.page_count())
                .find_map(|page| {
                    layout
                        .visible_illustrations(probe.page_range(page), probe.settings)
                        .next()
                        .map(|(_, x, y)| (page, x, y))
                })
                .unwrap()
        }

        let render_night = |reading: &Reading| {
            let paint = PagePaint::full(true);
            let frame = reading.marked_frame(&[], &[], &paint);
            paint.apply(frame).1.pixels
        };
        let mut reading = example("field-notes-epub3.epub", 60.0, false);
        // The default inverts night images; this part checks the preserved mode.
        reading
            .reflow(Settings {
                invert_night_images: false,
                ..reading.config.settings
            })
            .unwrap();
        for facing in [true, false] {
            reading.set_facing_pages(facing).unwrap();
            let (page, cols, rows) = find_image(&reading);
            reading.go_to_page(0, page).unwrap();
            let (_, origin) = frame_columns(&reading.config, &reading.probe, page)
                .find(|(index, _)| *index == page)
                .unwrap();
            let frame = render_night(&reading);
            assert_eq!(frame[0], 0);
            let pos = rows.start * WIDTH as usize + origin as usize + cols.start;
            assert_eq!(
                &frame[pos..pos + cols.len()],
                &reading.frame.pixels[pos..pos + cols.len()]
            );
            let cutoff = (rows.start + rows.len() / 2) as u32;
            let mut clipped = reading.frame.clone();
            reading.clear_lines_cut_by_tools(&mut clipped, &(cutoff..PAGE_HEIGHT));
            let start = cutoff as usize * WIDTH as usize + origin as usize + cols.start;
            assert_eq!(
                &clipped.pixels[start..start + cols.len()],
                &reading.frame.pixels[start..start + cols.len()]
            );
            let thumb = page_thumbnail(&mut reading.probe, page).unwrap();
            let dark = thumb.for_theme(true);
            assert!(
                dark.pixels
                    .iter()
                    .zip(&thumb.light.pixels)
                    .any(|(&a, &b)| a != 255 - b)
            );
            assert_eq!(dark.pixels[0], 0);

            let anchor = reading.anchor();
            reading
                .reflow(Settings {
                    invert_night_images: true,
                    ..reading.config.settings
                })
                .unwrap();
            assert_eq!(reading.anchor(), anchor);
            let inverted = render_night(&reading);
            assert_eq!(inverted[pos], 255 - frame[pos]);
            let thumb = page_thumbnail(&mut reading.probe, page).unwrap();
            assert!(thumb.dark.is_none());
            reading
                .reflow(Settings {
                    invert_night_images: false,
                    ..reading.config.settings
                })
                .unwrap();
        }

        // A large type size leaves a full viewport after the image, so scrolling can bisect it.
        reading
            .reflow(Settings {
                font_size: 110.0,
                ..reading.config.settings
            })
            .unwrap();
        reading.set_scroll(true).unwrap();
        let (page, _, rows) = find_image(&reading);
        let top = reading.probe.page_range(page).start + (rows.start + rows.len() / 2) as f32
            - reading.probe.settings.top_margin() as f32;
        reading
            .scroll(
                reading.scroll_top.unwrap(),
                top - reading.scroll_top.unwrap(),
            )
            .unwrap();
        let (range, _) = reading.visible_columns().next().unwrap();
        let crate::Renderer::Parley(layout) = &reading.probe.renderer else {
            unreachable!()
        };
        let (_, cols, rows) = layout
            .visible_illustrations(range, reading.probe.settings)
            .next()
            .unwrap();
        assert_eq!(rows.start, reading.probe.settings.top_margin() as usize);
        let night = render_night(&reading);
        let idx = rows.start * WIDTH as usize + cols.start;
        assert_eq!(night[idx], reading.frame.pixels[idx]);
        assert_eq!(
            night[idx - WIDTH as usize],
            255 - reading.frame.pixels[idx - WIDTH as usize]
        );
    }

    #[test]
    fn rtl_spreads_keep_the_source_order_for_selection_links_and_resume() {
        let mut reading = example("rtl-notebook.epub", 42.0, true);
        assert!(reading.probe.pages_right_to_left());
        let width = FACING_PAGE_WIDTH as usize;
        let right = width + FACING_GUTTER as usize;
        let mut words = Vec::new();
        for (page, x) in [(0, right), (1, 0)] {
            let expected = reading.probe.capture(page).unwrap();
            assert!(expected.iter().any(|&pixel| pixel < 255));
            for (actual, expected_row) in reading
                .frame
                .pixels
                .chunks_exact(WIDTH as usize)
                .zip(expected.chunks_exact(width))
            {
                assert_eq!(&actual[x..x + width], expected_row);
            }
            let (wx, wy, word) = first_hit(|px, py| reading.probe.word_at(page, px, py)).unwrap();
            assert_eq!(reading.word_at(wx + x as f32, wy), Some(word.clone()));
            let rects = reading.highlight_rects(&word);
            assert!(!rects.is_empty());
            assert!(
                rects
                    .iter()
                    .all(|rect| rect.x >= x as i32 && rect.x + rect.width <= (x + width) as i32)
            );
            words.push(word);
            let (lx, ly, target) = first_hit(|px, py| reading.probe.link_at(page, px, py)).unwrap();
            assert_eq!(reading.link_at(lx + x as f32, ly), Some(target.clone()));
            assert!(reading.links().iter().any(|(_, link)| *link == target));
        }
        assert!(reading.word_at(WIDTH as f32 / 2.0, 150.0).is_none());
        let span = reading
            .probe
            .select_range(&words[0].start, &words[1].end)
            .unwrap();
        let rects = reading.highlight_rects(&span);
        assert!(rects.iter().any(|rect| rect.x >= right as i32));
        assert!(rects.iter().any(|rect| rect.x + rect.width <= width as i32));

        let anchor = words[1].start.clone();
        reading.jump_to_anchor(0, &anchor).unwrap();
        assert_eq!(reading.page, 1);
        reading.set_facing_pages(false).unwrap();
        assert_eq!(reading.anchor(), Some(anchor.clone()));
        reading.set_facing_pages(true).unwrap();
        let resumed =
            Reading::restore(reading.config.clone(), 0, 0, reading.anchor().as_ref()).unwrap();
        assert_eq!(resumed.anchor(), Some(anchor));
        assert_eq!(resumed.page, 1);
        assert_eq!(resumed.frame.pixels, reading.frame.pixels);
    }

    #[test]
    fn rtl_touch_follows_publisher_direction_and_page_buttons_follow_the_spine() {
        let mut reading = example("rtl-notebook.epub", 42.0, true);
        let right = FACING_PAGE_WIDTH + FACING_GUTTER;
        let mid = PAGE_HEIGHT as f32 / 2.0;
        for (input, expected_page) in [
            (Input::Tap(16.0, mid), 2),
            (Input::Tap(WIDTH as f32 - 16.0, mid), 0),
            (
                Input::Swipe {
                    dx: 250.0,
                    dy: 0.0,
                    start_y: mid,
                },
                2,
            ),
            (Input::PageBack, 0),
            (Input::PageForward, 2),
            (
                Input::Swipe {
                    dx: -250.0,
                    dy: 0.0,
                    start_y: mid,
                },
                0,
            ),
        ] {
            reading.turns.next_refresh = Instant::now();
            assert_eq!(reading.input(input), Change::Partial);
            assert_eq!(reading.page, expected_page);
        }
        reading.go_to_page(1, 0).unwrap();
        assert_eq!(reading.probe.page_count(), 1);
        assert_eq!(reading.probe.chapter_label, "Translation key");
        assert!(
            reading
                .frame
                .pixels
                .chunks_exact(WIDTH as usize)
                .all(|row| row[..right as usize].iter().all(|&pixel| pixel == 255))
        );
        assert!(reading.word_at(100.0, 150.0).is_none());
        assert_eq!(reading.turn(1).unwrap(), Change::None);
        assert_eq!(reading.turn(-1).unwrap(), Change::Partial);
        assert_eq!(reading.chapter, 0);
        assert_eq!(reading.last_visible_page(), reading.probe.page_count() - 1);
    }

    #[test]
    fn odd_chapter_tail_stays_blank_and_vertical_text_uses_the_full_view() {
        let mut reading = example("vertical-chapters.epub", 42.0, true);
        assert_eq!(reading.probe.page_count(), 1);
        let right = (FACING_PAGE_WIDTH + FACING_GUTTER) as usize;
        assert!(
            reading
                .frame
                .pixels
                .chunks_exact(WIDTH as usize)
                .all(|row| row[right..].iter().all(|&pixel| pixel == 255))
        );
        assert_eq!(reading.word_at(right as f32 + 80.0, 120.0), None);
        assert_eq!(reading.turn(1).unwrap(), Change::Partial);
        assert_eq!(reading.chapter, 1);
        assert!(reading.probe.is_vertical());
        assert_eq!(reading.probe.settings.width, WIDTH);
        assert!(reading.config.facing_pages);
        assert_eq!(reading.turn(-1).unwrap(), Change::Partial);
        assert_eq!(reading.chapter, 0);
        assert_eq!(reading.probe.settings.width, FACING_PAGE_WIDTH);
    }

    #[test]
    fn rapid_mixed_presses_are_drained_in_order_at_one_refresh_deadline() {
        let now = Instant::now();
        let mut turns = PageTurns::new(now);
        assert_eq!(turns.deadline(), None);
        turns.pending.extend([1, 1, -1, 1]);
        assert!(turns.take_due(now + Duration::from_millis(15)).is_empty());
        assert_eq!(turns.deadline(), Some(now + PAGE_REFRESH_GAP));
        assert_eq!(turns.take_due(now + PAGE_REFRESH_GAP), [1, 1, -1, 1]);
        assert_eq!(turns.deadline(), None);
    }

    #[test]
    fn enters_and_leaves_vertical_chapters_with_scroll_preference_preserved() {
        let mut reading = Reading::open(BookConfig {
            viewport: ReadingViewport::PORTRAIT,
            user_hyphenation: Default::default(),
            user_styles: Default::default(),
            chapter_offsets: Default::default(),
            quote_prefixes: Default::default(),
            screen_pages: Default::default(),
            eager_layouts: Default::default(),
            folder_snapshot: None,
            engine: Engine::Parley,
            book: crate::test_fixture("vertical-chapters.epub"),
            fonts: vec![crate::test_fixture("fonts/Silkscreen-Regular.ttf")],
            font_roles: Default::default(),
            settings: Settings {
                width: WIDTH,
                height: PAGE_HEIGHT,
                ..Settings::default()
            },
            scroll: true,
            facing_pages: false,
            hide_nonlinear: false,
            hidden_flows: Default::default(),
        })
        .unwrap();
        assert!(reading.scroll_top.is_some());
        reading.input(Input::PageForward);
        reading.tick(reading.deadline().unwrap());
        assert_eq!(reading.chapter, 1);
        assert!(reading.probe.is_vertical());
        assert!(reading.scroll_top.is_none());
        assert!(reading.set_scroll(true).is_err());

        reading.input(Input::Tap(12.0, 350.0));
        reading.tick(reading.deadline().unwrap());
        assert_eq!(reading.page, 1);
        reading.input(Input::PageBack);
        reading.tick(reading.deadline().unwrap());
        assert_eq!(reading.page, 0);

        let last_page = reading.probe.page_count() - 1;
        reading.go_to_page(1, last_page).unwrap();
        reading.input(Input::PageForward);
        reading.tick(reading.deadline().unwrap());
        assert_eq!(reading.chapter, 2);
        assert_eq!(reading.scroll_top, Some(0.0));
        assert!(reading.config.scroll);
    }
}
