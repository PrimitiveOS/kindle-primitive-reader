use std::collections::{BTreeMap, VecDeque};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use primitive_ui::{BLACK, HAIRLINE, Icon, PAPER, SECONDARY, TextStyle};

use super::{
    Action, BookList, CAPTION, Canvas, Change, GrayImage, Input, Item, LIST_X,
    MAX_NESTED_ZIP_DEPTH, ROW_HEIGHT, Reader, Rect, Result, Screen, bar_icons, fs,
    library_book_item,
    navigation_layout::{NavigationLayout, pager_destination},
    with_storage,
};
use crate::library::{
    BrowseEntry, BrowseKind, BrowseList, FolderDirection, FolderOrder, FolderProgress, FolderSort,
    LibraryLayout, ReadingStatus,
};

#[path = "library_search.rs"]
mod library_search;
use library_search::RESULTS_Y;
#[cfg(test)]
use library_search::SearchBar;

pub(super) const LIBRARY_LIST_Y: i32 = 392;
const MAX_FILE_ROWS: usize = 10;
const COVER_THUMB_WIDTH: u32 = 140;
const COVER_THUMB_HEIGHT: u32 = 198;
const LIST_COVER_WIDTH: u32 = 58;
const LIST_COVER_HEIGHT: u32 = 82;
const COVER_THUMB_CACHE_LIMIT: usize = 20;
const COVER_THUMB_MAGIC: &[u8; 4] = b"PCV2";
const MOSAIC_COLUMNS: usize = 3;
const MOSAIC_TILE_HEIGHT: i32 = 338;
const MOSAIC_GAP: i32 = 18;
const EMBEDDED_COVER_CACHE_LIMIT: usize = 24;
const EMBEDDED_COVER_FAILURE_LIMIT: usize = 64;
const EMBEDDED_COVER_QUEUE_LIMIT: usize = 18;
const EMBEDDED_COVER_POLL: Duration = Duration::from_millis(100);
const UP: Rect = Rect::new(LIST_X, 40, 100, 100);

/// A book list may be opened directly in Documents or from a page of Library.
/// Keep that origin through filters, collection tools and book details.
#[derive(Default)]
pub(super) struct LibraryNavigation {
    list_parent: Option<(Screen, usize)>,
    data_parent: Option<usize>,
    order_from_view: bool,
    draft_first: usize,
}

impl LibraryNavigation {
    pub(super) fn enter(&mut self, from: Screen, page: usize, to: Screen) {
        if to == Screen::LibraryFind {
            self.draft_first = 0;
        }
        match (from, to) {
            (Screen::Library | Screen::OrganizeLibrary, Screen::BookList)
            | (Screen::OrganizeLibrary, Screen::CollectionName) => {
                self.list_parent = Some((from, page));
            }
            (Screen::OrganizeLibrary, Screen::ReadingData) => self.data_parent = Some(page),
            (_, Screen::FolderOrder) => self.order_from_view = from == Screen::LibraryLayout,
            (_, Screen::Book | Screen::Fixed) => *self = Self::default(),
            _ => {}
        }
    }
}

impl Reader {
    pub(super) fn leave_library_list(&mut self) {
        let (parent, page) = match self.screen {
            Screen::BookList => self
                .library_navigation
                .list_parent
                .take()
                .unwrap_or((Screen::OrganizeLibrary, 0)),
            Screen::ReadingData => self
                .library_navigation
                .data_parent
                .take()
                .map_or((Screen::Library, 0), |page| (Screen::OrganizeLibrary, page)),
            Screen::FolderOrder if self.library_navigation.order_from_view => {
                (Screen::LibraryLayout, 0)
            }
            _ => (Screen::Library, 0),
        };
        // The file browser maintains its own folder, query and first visible row.
        self.show(parent);
        if parent == Screen::OrganizeLibrary && page > 0 {
            let last = self.items().len().saturating_sub(1) / self.list_geometry().rows;
            self.navigate_list_page(page.min(last));
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LibraryTool {
    Recent,
    Favorites,
    Show(Screen),
}

impl LibraryTool {
    fn action(self) -> Action {
        match self {
            Self::Recent => Action::ListBooks(BookList::Recent),
            Self::Favorites => Action::ListBooks(BookList::Favorites),
            Self::Show(screen) => Action::Show(screen),
        }
    }
}

const TOOLBAR: [(&str, LibraryTool, i32, Icon); 5] = [
    ("Recently read", LibraryTool::Recent, 23, bar_icons::CLOCK),
    ("Favorites", LibraryTool::Favorites, 20, bar_icons::FAVORITE),
    (
        "View",
        LibraryTool::Show(Screen::LibraryLayout),
        17,
        bar_icons::GRID,
    ),
    (
        "Library",
        LibraryTool::Show(Screen::OrganizeLibrary),
        20,
        SHELF,
    ),
    (
        "Settings",
        LibraryTool::Show(Screen::ReadingControls),
        20,
        bar_icons::SLIDERS,
    ),
];
const SHELF: Icon = Icon {
    stroke: &["M4 4 V20 M9 4 V20 M14 6 L20 20"],
    fill: &[],
};
const SORT: Icon = Icon {
    stroke: &["M3 6 H14 M3 12 H11 M3 18 H8 M18 4 V19 M14 15 L18 19 L22 15"],
    fill: &[],
};
const FOLDER: Icon = Icon {
    stroke: &["M2 8 V5 H9 L12 8 H22 V19 H2 Z M2 8 H12"],
    fill: &["M3 5 H9 L12 8 H3 Z"],
};
const FILE: Icon = Icon {
    stroke: &["M5 2 H14 L19 7 V22 H5 Z M14 2 V7 H19 M8 12 H16 M8 16 H16"],
    fill: &[],
};

pub(super) fn document_icon_for_path(path: &Path) -> Icon {
    crate::library::DocumentFormat::for_path(path).map_or(FILE, document_icon)
}

fn document_icon(format: crate::library::DocumentFormat) -> Icon {
    use crate::library::DocumentFormat as Format;
    match format {
        Format::Epub
        | Format::Text
        | Format::Html
        | Format::Htmlz
        | Format::Doc
        | Format::Docx
        | Format::Pptx
        | Format::Xlsx
        | Format::Odt
        | Format::Chm
        | Format::Markdown
        | Format::Fb2
        | Format::Fb3
        | Format::Mobi
        | Format::Rtf
        | Format::Tcr => bar_icons::BOOK,
        Format::Pdf | Format::Djvu | Format::Xps => bar_icons::PAGE,
        Format::Archive | Format::RarArchive | Format::Cbz | Format::Cbt | Format::Cbr => {
            bar_icons::ARCHIVE
        }
        image if image.is_image() => bar_icons::IMAGE,
        _ => FILE,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct EmbeddedCoverKey {
    path: PathBuf,
    size: u64,
}

struct EmbeddedCoverJob {
    key: EmbeddedCoverKey,
    path: PathBuf,
    receiver: Receiver<CoverThumbnailResult>,
    poll_at: Instant,
}

enum CoverThumbnailResult {
    Ready(Option<GrayImage>),
    Retry,
}

/// Serial, on-demand embedded cover extraction keeps library drawing free of
/// archive parsing and image decoding. The small LRU is memory-only so these
/// opportunistic thumbnails do not accumulate on the device.
#[derive(Default)]
pub(super) struct CoverThumbnailWorker {
    cache: Vec<(EmbeddedCoverKey, GrayImage)>,
    failed: VecDeque<EmbeddedCoverKey>,
    queued: VecDeque<(EmbeddedCoverKey, PathBuf)>,
    active: Option<EmbeddedCoverJob>,
    retry_after: Option<Instant>,
}

impl CoverThumbnailWorker {
    fn knows(&self, key: &EmbeddedCoverKey) -> bool {
        self.cache.iter().any(|(cached, _)| cached == key)
            || self.failed.iter().any(|failed| failed == key)
            || self.active.as_ref().is_some_and(|job| job.key == *key)
            || self.queued.iter().any(|(queued, _)| queued == key)
    }

    fn thumbnail(&mut self, key: &EmbeddedCoverKey) -> Option<GrayImage> {
        let index = self.cache.iter().position(|(cached, _)| cached == key)?;
        let (key, image) = self.cache.remove(index);
        let image = image.clone();
        self.cache.push((key, image.clone()));
        Some(image)
    }

    fn fail(&mut self, key: EmbeddedCoverKey) {
        if self.failed.len() >= EMBEDDED_COVER_FAILURE_LIMIT {
            self.failed.pop_front();
        }
        self.failed.push_back(key);
    }

    fn request(&mut self, key: EmbeddedCoverKey, path: PathBuf) {
        if self.knows(&key) || self.queued.len() >= EMBEDDED_COVER_QUEUE_LIMIT {
            return;
        }
        self.queued.push_back((key, path));
        self.start_next();
    }

    fn start_next(&mut self) {
        if self.active.is_some() {
            return;
        }
        if self
            .retry_after
            .is_some_and(|deadline| deadline > Instant::now())
        {
            return;
        }
        self.retry_after = None;
        let Some((key, path)) = self.queued.pop_front() else {
            return;
        };
        let (sender, receiver) = mpsc::sync_channel(1);
        let expected_size = key.size;
        let worker_path = path.clone();
        let spawned = thread::Builder::new()
            .name("reader-cover-thumbnail".into())
            .spawn(move || {
                let result = embedded_cover_thumbnail(&worker_path, expected_size);
                let _ = sender.send(result);
            });
        if spawned.is_ok() {
            self.active = Some(EmbeddedCoverJob {
                key,
                path,
                receiver,
                poll_at: Instant::now() + EMBEDDED_COVER_POLL,
            });
        }
    }

    fn poll(&mut self, now: Instant) -> bool {
        let Some(job) = self.active.as_ref() else {
            self.start_next();
            return false;
        };
        if now < job.poll_at {
            return false;
        }
        let result = job.receiver.try_recv();
        match result {
            Ok(CoverThumbnailResult::Ready(thumbnail)) => {
                let job = self.active.take().expect("active cover job");
                if let Some(thumbnail) = thumbnail {
                    if self.cache.len() >= EMBEDDED_COVER_CACHE_LIMIT {
                        self.cache.remove(0);
                    }
                    self.cache.push((job.key, thumbnail));
                    self.start_next();
                    true
                } else {
                    self.fail(job.key);
                    self.start_next();
                    false
                }
            }
            Ok(CoverThumbnailResult::Retry) => {
                let job = self.active.take().expect("active cover job");
                self.queued.push_front((job.key, job.path));
                self.retry_after = Some(now + Duration::from_secs(2));
                false
            }
            Err(mpsc::TryRecvError::Empty) => {
                if let Some(job) = self.active.as_mut() {
                    job.poll_at = now + EMBEDDED_COVER_POLL;
                }
                false
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.active = None;
                self.start_next();
                false
            }
        }
    }
}

fn embedded_cover_thumbnail(path: &Path, expected_size: u64) -> CoverThumbnailResult {
    match with_storage(|| Ok(read_embedded_cover_thumbnail(path, expected_size))) {
        Ok(thumbnail) => CoverThumbnailResult::Ready(thumbnail),
        Err(error) if error.kind() == io::ErrorKind::WouldBlock => CoverThumbnailResult::Retry,
        Err(_) => CoverThumbnailResult::Ready(None),
    }
}

fn read_embedded_cover_thumbnail(path: &Path, expected_size: u64) -> Option<GrayImage> {
    let metadata = std::fs::symlink_metadata(path).ok()?;
    if !metadata.is_file() || metadata.len() != expected_size {
        return None;
    }
    let mut book = crate::epub::Book::open(path).ok()?;
    let cover = book.cover()?.clone();
    let (kind, bytes) = book.read_cover().ok()??;
    let image = if kind == crate::epub::CoverKind::Svg {
        crate::svg_image::original_package_image(&mut book, &cover.path, &bytes).ok()?
    } else {
        crate::parley_layout::original_illustration_named(&bytes, &cover.path).ok()?
    };
    let metadata_after = std::fs::symlink_metadata(path).ok()?;
    if !metadata_after.is_file() || metadata_after.len() != expected_size {
        return None;
    }
    Some(GrayImage {
        width: COVER_THUMB_WIDTH,
        height: COVER_THUMB_HEIGHT,
        pixels: image.fit(COVER_THUMB_WIDTH, COVER_THUMB_HEIGHT, 0).ok()?,
    })
}

pub(super) struct FileBrowser {
    directory: PathBuf,
    listing: BrowseList,
    first_item: usize,
}

impl FileBrowser {
    pub(super) fn directory(&self) -> &Path {
        &self.directory
    }

    pub(super) fn new(listing: BrowseList) -> Self {
        Self {
            directory: PathBuf::new(),
            listing,
            first_item: 0,
        }
    }

    /// A browser opened in `directory` (the home folder at start).
    pub(super) fn at(directory: PathBuf, listing: BrowseList) -> Self {
        Self {
            directory,
            listing,
            first_item: 0,
        }
    }

    fn page(&self, layout: NavigationLayout) -> usize {
        self.first_item / file_rows(layout)
    }

    pub(super) fn first_page(&mut self) {
        self.first_item = 0;
    }
}

impl Reader {
    pub(super) fn read_browser(&self, directory: PathBuf) -> io::Result<FileBrowser> {
        let mut listing = with_storage(|| {
            self.library
                .browse_with_order(&directory, self.controls.folder_order)
        })?;
        self.flatten_listing(&mut listing, &directory);
        self.populate_page_read_counts(&mut listing);
        self.filter_listing_by_status(&mut listing);
        Ok(FileBrowser {
            directory,
            listing,
            first_item: 0,
        })
    }

    /// KOReader's "Show all files from subfolders": the folder's books and
    /// those of every folder below it, without the folders.
    fn flatten_listing(&self, listing: &mut BrowseList, directory: &Path) {
        if !self.controls.flat_view || self.archive_contents.is_some() {
            return;
        }
        listing.entries = self
            .library
            .entries()
            .iter()
            .filter(|book| book.path.starts_with(directory))
            .map(|book| BrowseEntry {
                path: book.path.clone(),
                name: book.path.file_name().map_or_else(
                    || book.title.clone(),
                    |name| name.to_string_lossy().into_owned(),
                ),
                kind: BrowseKind::Readable(book.clone()),
                reading: Default::default(),
            })
            .collect();
        listing.sort(self.controls.folder_order, self.library.recents());
    }

    /// KOReader's Documents "Book status" filter hides books by status.
    fn filter_listing_by_status(&self, listing: &mut BrowseList) {
        let hidden = self.controls.hidden_statuses;
        if hidden == 0 {
            return;
        }
        listing.entries.retain(|entry| {
            let BrowseKind::Readable(book) = &entry.kind else {
                return true;
            };
            let status = self
                .library
                .state_for_path(&book.path, book.size)
                .map_or(ReadingStatus::Unread, |state| state.status());
            let bit = ReadingStatus::ALL
                .iter()
                .position(|candidate| *candidate == status)
                .map_or(0, |index| 1u8 << index);
            hidden & bit == 0
        });
    }

    fn populate_page_read_counts(&self, listing: &mut BrowseList) {
        let page_totals = self
            .library
            .recents()
            .iter()
            .filter_map(|state| state.fixed_page_count.map(|count| (state.id, count)))
            .collect::<Vec<_>>();
        let counts = self.reading_history.fixed_page_read_counts(&page_totals);
        for entry in &mut listing.entries {
            let BrowseKind::Readable(book) = &entry.kind else {
                continue;
            };
            let Some(state) = self.library.state_for_path(&entry.path, book.size) else {
                continue;
            };
            entry.reading.reflow_pages = state.reflow_page_count.filter(|total| *total > 0);
            let Some(total) = state.fixed_page_count.filter(|total| *total > 0) else {
                continue;
            };
            entry.reading.pages_read = Some(counts.get(&state.id).copied().unwrap_or(0));
            entry.reading.page_total = Some(total);
        }
    }

    pub(super) fn browse_to(&mut self, directory: PathBuf) -> io::Result<()> {
        if self.archive_contents.is_some() {
            if directory.as_os_str().is_empty() {
                self.close_archive_contents();
                return Ok(());
            }
            return self.browse_archive_directory(directory);
        }
        let returning_to_source = self
            .archive_return
            .as_ref()
            .is_some_and(|(_, source)| source == &directory);
        let browser = self.read_browser(directory)?;
        self.browser = browser;
        if returning_to_source {
            self.archive_return = None;
        }
        self.show(Screen::Library);
        Ok(())
    }

    pub(super) fn browse_archive_directory(&mut self, directory: PathBuf) -> io::Result<()> {
        let contents = self
            .archive_contents
            .as_ref()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "No archive is open"))?;
        let prefix = archive_member_prefix(contents, &directory)?;
        let mut listing = archive_directory_listing(contents, &directory, &prefix);
        listing.sort(self.controls.folder_order, self.library.recents());
        self.browser = FileBrowser {
            directory,
            listing,
            first_item: 0,
        };
        self.library_query.clear();
        self.show(Screen::Library);
        Ok(())
    }

    pub(super) fn start_book_cover_selection(&mut self) -> Result<()> {
        let id = self
            .book_details
            .as_ref()
            .ok_or("Choose a book before selecting a cover")?
            .id;
        self.browser = self.read_browser(PathBuf::new())?;
        self.library_query.clear();
        self.cover_selection = Some(id);
        self.show(Screen::Library);
        Ok(())
    }

    pub(super) fn set_book_cover(&mut self, path: PathBuf) -> Result<()> {
        let id = self
            .cover_selection
            .ok_or("Choose a book before selecting a cover")?;
        let entry = self
            .book_details
            .as_ref()
            .filter(|details| details.id == id)
            .ok_or("Book details are no longer available")?
            .entry
            .clone();
        let absolute = with_storage(|| self.library.absolute_path(&path))?;
        let image =
            with_storage(|| crate::comic::ImagePage::open(&absolute).map_err(io::Error::other))?;
        let thumbnail = GrayImage {
            width: COVER_THUMB_WIDTH,
            height: COVER_THUMB_HEIGHT,
            pixels: image.fit(COVER_THUMB_WIDTH, COVER_THUMB_HEIGHT, 0)?,
        };
        let cache_path = self.cover_thumbnail_path(id);
        with_storage(|| fs::create_dir_all(&self.cover_thumbnail_dir))?;
        primitive_app::save(&cache_path, &encode_cover_thumbnail(&thumbnail))?;
        self.cache_cover_thumbnail(id, thumbnail);
        self.library.track(&entry, id);
        self.library.set_custom_cover(id, Some(path))?;
        self.mark_dirty();
        self.cover_selection = None;
        self.show(Screen::BookDetails);
        Ok(())
    }

    pub(super) fn clear_book_cover(&mut self) -> Result<()> {
        let details = self.book_details.as_ref().ok_or("Choose a book first")?;
        let id = details.id;
        self.library.track(&details.entry, id);
        self.library.set_custom_cover(id, None)?;
        let cache_path = self.cover_thumbnail_path(id);
        let _ = with_storage(|| match fs::remove_file(cache_path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            result => result,
        });
        self.cover_thumbnails
            .borrow_mut()
            .retain(|(cached_id, _)| *cached_id != id);
        self.mark_dirty();
        Ok(())
    }

    fn cover_thumbnail_path(&self, id: u64) -> PathBuf {
        self.cover_thumbnail_dir.join(format!("{id:016x}.gray"))
    }

    fn cache_cover_thumbnail(&self, id: u64, thumbnail: GrayImage) {
        let mut cache = self.cover_thumbnails.borrow_mut();
        cache.retain(|(cached_id, _)| *cached_id != id);
        if cache.len() >= COVER_THUMB_CACHE_LIMIT {
            cache.remove(0);
        }
        cache.push((id, thumbnail));
    }

    fn cover_thumbnail(&self, id: u64) -> Option<GrayImage> {
        if let Some((_, image)) = self
            .cover_thumbnails
            .borrow()
            .iter()
            .find(|(cached_id, _)| *cached_id == id)
        {
            return Some(image.clone());
        }
        let cache_path = self.cover_thumbnail_path(id);
        if let Some(image) = with_storage(|| fs::read(&cache_path))
            .ok()
            .and_then(|bytes| decode_cover_thumbnail(&bytes))
        {
            self.cache_cover_thumbnail(id, image.clone());
            return Some(image);
        }
        let source = self.library.custom_cover_path(id)?;
        let absolute = with_storage(|| self.library.absolute_path(source)).ok()?;
        let source_image =
            with_storage(|| crate::comic::ImagePage::open(&absolute).map_err(io::Error::other))
                .ok()?;
        let image = GrayImage {
            width: COVER_THUMB_WIDTH,
            height: COVER_THUMB_HEIGHT,
            pixels: source_image
                .fit(COVER_THUMB_WIDTH, COVER_THUMB_HEIGHT, 0)
                .ok()?,
        };
        let _ = with_storage(|| {
            fs::create_dir_all(&self.cover_thumbnail_dir)?;
            fs::write(&cache_path, encode_cover_thumbnail(&image))
        });
        self.cache_cover_thumbnail(id, image.clone());
        Some(image)
    }

    fn item_cover_ignored(&self, item: &Item) -> bool {
        let state = match &item.action {
            Action::OpenTracked(id) => self.library.state(*id),
            Action::Open(book) => self.library.state_for_path(&book.path, book.size),
            _ => None,
        };
        state.is_some_and(|state| state.ignore_cover)
    }

    /// KOReader's cover browser "Refresh cached book information": drop the
    /// cached thumbnail so the next Library view reads the cover again.
    pub(super) fn refresh_book_cover(&mut self) -> Result<()> {
        let id = self.book_details.as_ref().ok_or("Choose a book first")?.id;
        let cache_path = self.cover_thumbnail_path(id);
        let _ = with_storage(|| match fs::remove_file(cache_path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            result => result,
        });
        self.cover_thumbnails
            .borrow_mut()
            .retain(|(cached_id, _)| *cached_id != id);
        self.notice = Some(
            self.controls
                .interface_language
                .library_view_text("The cover will be read again")
                .into(),
        );
        Ok(())
    }

    fn item_cover_thumbnail(&self, item: &Item) -> Option<GrayImage> {
        // Reuse the same asynchronous worker as the book row. Never inspect the
        // file on the UI thread just to build the Continue reading card.
        if matches!(item.action, Action::Continue) {
            let state = self.library.recently_read().next()?;
            if state.ignore_cover {
                return None;
            }
            if self.library.custom_cover_path(state.id).is_some() {
                return self.cover_thumbnail(state.id);
            }
            let book = self
                .library
                .entries()
                .iter()
                .find(|entry| entry.path == state.path)?;
            return self.embedded_book_cover(book);
        }
        if self.item_cover_ignored(item) {
            return None;
        }
        if let Some(id) = self.item_cover_id(item)
            && let Some(image) = self.cover_thumbnail(id)
        {
            return Some(image);
        }
        let Action::Open(book) = &item.action else {
            return None;
        };
        self.embedded_book_cover(book)
    }

    fn embedded_book_cover(&self, book: &crate::library::LibraryBook) -> Option<GrayImage> {
        if crate::epub_members::is_folder_book(&book.path)
            || !matches!(
                book.format,
                crate::library::DocumentFormat::Epub
                    | crate::library::DocumentFormat::Fb2
                    | crate::library::DocumentFormat::Fb3
                    | crate::library::DocumentFormat::Mobi
            )
        {
            return None;
        }
        let key = EmbeddedCoverKey {
            path: book.path.clone(),
            size: book.size,
        };
        let mut worker = self.embedded_cover_thumbnails.borrow_mut();
        if let Some(image) = worker.thumbnail(&key) {
            return Some(image);
        }
        if worker.knows(&key) {
            return None;
        }
        let path = match with_storage(|| self.library.absolute_path(&book.path)) {
            Ok(path) => path,
            Err(_) => {
                worker.fail(key);
                return None;
            }
        };
        worker.request(key, path);
        None
    }

    pub(super) fn poll_embedded_cover_thumbnail(&mut self, now: Instant) -> Option<Change> {
        let completed = self.embedded_cover_thumbnails.borrow_mut().poll(now);
        (completed && self.screen == Screen::Library).then(|| self.cover_refresh())
    }

    fn item_cover_id(&self, item: &Item) -> Option<u64> {
        match &item.action {
            Action::Open(book) => self.library.custom_cover_id_for(book),
            Action::OpenTracked(id) => self.library.custom_cover_path(*id).is_some().then_some(*id),
            _ => None,
        }
    }

    fn read_book_folder(&self, path: &Path) -> io::Result<FileBrowser> {
        let directory = path.parent().unwrap_or_else(|| Path::new("")).to_owned();
        self.read_browser(directory)
    }

    pub(super) fn current_book_folder(&mut self) -> Result<()> {
        let path = self
            .current_document()
            .ok_or("No open book")?
            .0
            .library_path()
            .to_owned();
        let browser = self.read_book_folder(&path)?;
        self.request_close(super::profile_panel::on_close::AfterClose::CurrentFolder {
            browser,
            reveal: Some(path),
        })?;
        Ok(())
    }

    pub(super) fn open_shortcut_folder(&mut self, directory: PathBuf) -> Result<()> {
        let browser = self.read_browser(directory)?;
        self.request_close(super::profile_panel::on_close::AfterClose::CurrentFolder {
            browser,
            reveal: None,
        })?;
        Ok(())
    }

    pub(super) fn open_folder_file(&mut self, direction: FolderDirection) -> Result<()> {
        let (book, _) = self.current_document().ok_or("No open book")?;
        let adjacent = with_storage(|| {
            self.library
                .adjacent_book_in_folder(book, direction, self.controls.folder_order)
        })?
        .ok_or(match direction {
            FolderDirection::Previous => "There is no previous unfinished file in this folder",
            FolderDirection::Next => "There is no next unfinished file in this folder",
        })?;
        let origin = self.surface_screen();
        primitive_app::App::save(self)?;
        self.request_close(super::profile_panel::on_close::AfterClose::Open {
            entry: adjacent,
            password_return: Some(origin),
        })?;
        Ok(())
    }

    pub(super) fn browse_from_book(&mut self, path: &Path) -> io::Result<()> {
        self.browser = self.read_book_folder(path)?;
        self.show(Screen::Library);
        self.reveal_book_row(path);
        Ok(())
    }

    pub(super) fn reveal_book_row(&mut self, path: &Path) {
        self.library_query.clear();
        if let Some(index) = self
            .browser
            .listing
            .entries
            .iter()
            .position(|entry| entry.path == path)
        {
            let continue_row =
                self.show_continue() && self.library.recently_read().next().is_some();
            let archive_return = self.archive_return_item().is_some();
            self.browser.first_item =
                index + usize::from(continue_row) + usize::from(archive_return);
        }
    }

    pub(super) fn refresh_browser(&mut self) -> io::Result<()> {
        let mut directory = self.browser.directory.clone();
        let mut listing = with_storage(|| {
            loop {
                match self
                    .library
                    .browse_with_order(&directory, self.controls.folder_order)
                {
                    Ok(listing) => break Ok(listing),
                    Err(_) if directory.pop() => continue,
                    Err(error) => break Err(error),
                }
            }
        })?;
        self.flatten_listing(&mut listing, &directory);
        self.populate_page_read_counts(&mut listing);
        self.filter_listing_by_status(&mut listing);
        if directory != self.browser.directory {
            self.browser.first_page();
        }
        self.browser.directory = directory;
        self.browser.listing = listing;
        self.browser.first_item = self
            .browser
            .first_item
            .min(self.library_item_count().saturating_sub(1));
        Ok(())
    }

    pub(super) fn folder_order_items(&self) -> Vec<Item> {
        let order = self.controls.folder_order;
        let language = self.controls.interface_language;
        let choice = |(sort, description)| {
            let item = Item::new(
                language.library_view_text(sort_label(sort)),
                Action::SetFolderOrder(FolderOrder { sort, ..order }),
            );
            if sort == order.sort {
                item.detail(format!(
                    "{} · {}",
                    language.library_view_text("Selected"),
                    language.library_view_text(description)
                ))
            } else {
                item.detail(language.library_view_text(description))
            }
        };
        let mut items = [
            (FolderSort::NaturalName, "Compare numbers by value"),
            (FolderSort::FileName, "Compare names alphabetically"),
            (FolderSort::FileType, "Group files by extension"),
            (
                FolderSort::LastRead,
                if order.reverse {
                    "Unopened, then oldest reads · Browse only"
                } else {
                    "Newest first · Browse only"
                },
            ),
            (
                FolderSort::ReadingProgress,
                if order.reverse {
                    "Finished first · Lowest active progress first"
                } else {
                    "Highest progress first · Finished last"
                },
            ),
        ]
        .into_iter()
        .map(choice)
        .collect::<Vec<_>>();
        items.push(
            Item::new(
                language.library_view_text("Reverse order"),
                Action::SetFolderOrder(FolderOrder {
                    reverse: !order.reverse,
                    ..order
                }),
            )
            .detail(language.library_view_text(if order.reverse {
                "On"
            } else {
                "Off"
            })),
        );
        items.push(
            Item::new(
                language.library_view_text("Folders mixed with files"),
                Action::SetFolderOrder(FolderOrder {
                    mixed: !order.mixed,
                    ..order
                }),
            )
            .detail(language.library_view_text(if order.mixed { "On" } else { "Off" })),
        );
        items.push(
            Item::new(
                language.library_view_text("Show all files from subfolders"),
                Action::SetReadingControls(crate::reading_controls::ReadingControls {
                    flat_view: !self.controls.flat_view,
                    ..self.controls
                }),
            )
            .detail(language.library_view_text(if self.controls.flat_view {
                "On"
            } else {
                "Off"
            })),
        );
        // KOReader's further orders, after Reverse so earlier rows keep their place.
        items.extend(
            [
                (FolderSort::Size, "Smallest first · Browse only"),
                (FolderSort::Title, "By each book's title"),
                (FolderSort::DateModified, "Newest first"),
                (FolderSort::Authors, "By author, then title"),
                (FolderSort::Series, "By series and number"),
                (FolderSort::Keywords, "By keywords, then title"),
                (FolderSort::Rating, "Highest rated first"),
                (
                    FolderSort::PercentUnopenedFirst,
                    "Unopened books, then the least read",
                ),
                (
                    FolderSort::PercentUnopenedLast,
                    "The least read first, unopened books last",
                ),
            ]
            .into_iter()
            .map(choice),
        );
        // KOReader's "Book status" filter for browsing.
        let controls = self.controls;
        items.extend(
            ReadingStatus::ALL
                .into_iter()
                .enumerate()
                .map(|(index, status)| {
                    Item::new(
                        format!(
                            "{} · {}",
                            language.library_view_text("Show books"),
                            language.text(status.label())
                        ),
                        Action::SetReadingControls(crate::reading_controls::ReadingControls {
                            hidden_statuses: controls.hidden_statuses ^ (1 << index),
                            ..controls
                        }),
                    )
                }),
        );
        items
    }

    /// KOReader's "Start with": open the chosen screen, or the last book, when
    /// Reader starts without a book to open.
    pub(super) fn apply_start_with(&mut self) {
        use crate::reading_controls::StartWith;
        let action = match self.controls.start_with {
            StartWith::Documents => return,
            StartWith::RecentlyRead => Action::ListBooks(super::BookList::Recent),
            StartWith::Favorites => Action::ListBooks(super::BookList::Favorites),
            StartWith::BookShortcuts => Action::BookShortcut(super::book_shortcuts::Command::Open),
            StartWith::LastBook if self.library.recently_read().next().is_some() => {
                Action::Continue
            }
            StartWith::LastBook => return,
        };
        if let Err(error) = self.activate(action) {
            self.report(error);
        }
    }

    /// KOReader's "Open random document" (unread only from its hold).
    pub(super) fn open_random_document(&mut self, unread_only: bool) -> Result<()> {
        let candidates: Vec<_> = self
            .library
            .entries()
            .iter()
            .filter(|book| {
                !unread_only
                    || self
                        .library
                        .state_for_path(&book.path, book.size)
                        .is_none_or(|state| state.status() == ReadingStatus::Unread)
            })
            .cloned()
            .collect();
        if candidates.is_empty() {
            return Err("No book to choose from".into());
        }
        let pick = candidates[super::go_to_page::random_index(candidates.len())?].clone();
        self.open_book(pick)
    }

    /// "2 folders · 5 books" from the library index, for a folder row.
    fn folder_counts(&self, folder: &Path) -> Option<String> {
        let language = self.controls.interface_language;
        let mut books = 0usize;
        let mut folders = std::collections::BTreeSet::new();
        for book in self.library.entries() {
            let Ok(rest) = book.path.strip_prefix(folder) else {
                continue;
            };
            let mut parts = rest.components();
            let Some(first) = parts.next() else {
                continue;
            };
            if parts.next().is_some() {
                folders.insert(first.as_os_str().to_owned());
            } else {
                books += 1;
            }
        }
        if books == 0 && folders.is_empty() {
            return None;
        }
        let mut parts = Vec::new();
        if !folders.is_empty() {
            parts.push(format!(
                "{} {}",
                folders.len(),
                language.library_view_text(if folders.len() == 1 {
                    "folder"
                } else {
                    "folders"
                })
            ));
        }
        parts.push(format!(
            "{books} {}",
            language.library_view_text(if books == 1 { "book" } else { "books" })
        ));
        Some(parts.join(" · "))
    }

    /// KOReader's detailed list row: the book's title, then author, series,
    /// pages left and file type.
    fn metadata_row(&self, item: &mut Item, book: &crate::library::LibraryBook) {
        let language = self.controls.interface_language;
        let state = self.library.state_for_path(&book.path, book.size);
        if state.is_some_and(|state| state.ignore_metadata) {
            return;
        }
        let properties = state.map(|state| &state.imported_document_properties);
        let known = |value: Option<&str>| {
            value
                .filter(|text| !text.trim().is_empty())
                .map(str::to_owned)
        };
        item.title = known(properties.and_then(|p| p.title.as_deref()))
            .or_else(|| known(state.map(|state| state.title.as_str())))
            .unwrap_or_else(|| book.title.clone());
        let mut parts = Vec::new();
        parts.extend(
            known(properties.and_then(|p| p.authors.as_deref()))
                .or_else(|| known(state.and_then(|state| state.author.as_deref())))
                .or_else(|| book.author.clone()),
        );
        // KOReader's series and progress options for the detailed list.
        let (series_place, progress_style) = (
            self.controls.library_series_place,
            self.controls.library_progress_style,
        );
        if let Some(series) = properties.and_then(|p| p.series.as_deref()) {
            let series = match properties.and_then(|p| p.series_index.as_deref()) {
                Some(index) => format!("{series} #{index}"),
                None => series.to_owned(),
            };
            match series_place {
                1 => item.title = format!("{} · {series}", item.title),
                2 => {}
                _ => parts.push(series),
            }
        }
        if let Some(state) = state.filter(|_| progress_style != 3) {
            let total = state.fixed_page_count.or(state.reflow_page_count);
            match (state.status(), total, state.reading_percent) {
                (crate::library::ReadingStatus::Finished, _, _) => {
                    parts.push(language.library_view_text("Finished").into());
                }
                (_, Some(total), Some(percent)) if total > 0 && progress_style != 2 => {
                    let read = (u64::from(total) * u64::from(percent.min(100)) / 100) as u32;
                    parts.push(if progress_style == 1 {
                        format!("{read} / {total}")
                    } else {
                        format!(
                            "{} {}",
                            total.saturating_sub(read),
                            language.library_view_text("pages left")
                        )
                    });
                }
                (_, _, Some(percent)) => parts.push(format!("{percent}%")),
                _ => {}
            }
        }
        parts.push(file_type(&book.path));
        item.detail = Some(parts.join(" · "));
    }

    /// KOReader's cover browser grid: columns per orientation (2 to 4).
    fn mosaic_columns(&self, layout: NavigationLayout) -> usize {
        let chosen = if layout.width > layout.height {
            self.controls.mosaic_columns_landscape
        } else {
            self.controls.mosaic_columns
        };
        usize::from(chosen.unwrap_or(MOSAIC_COLUMNS as u8)).clamp(2, 4)
    }

    pub(super) fn library_layout_items(&self) -> Vec<Item> {
        let language = self.controls.interface_language;
        let controls = self.controls;
        let order = controls.folder_order;
        let mut sort = language
            .library_view_text(sort_label(order.sort))
            .to_owned();
        if order.reverse {
            sort.push_str(" · ");
            sort.push_str(language.library_view_text("Reverse order"));
        }
        let sort = Item::new(
            language.library_view_text("Sort"),
            Action::Show(Screen::FolderOrder),
        )
        .leading_icon(SORT)
        .detail(sort);
        let view_options = [
            (
                LibraryLayout::Details,
                "Details",
                "Rows with file type, size and reading status",
            ),
            (
                LibraryLayout::CoverMosaic,
                "Cover mosaic",
                "Three-column covers with file and folder tiles",
            ),
        ]
        .into_iter()
        .map(|(layout, label, description)| {
            let item = Item::new(
                language.library_view_text(label),
                Action::SetReadingControls(crate::reading_controls::ReadingControls {
                    library_layout: layout,
                    ..controls
                }),
            );
            if controls.library_layout == layout {
                item.detail(format!(
                    "{} · {}",
                    language.library_view_text("Selected"),
                    language.library_view_text(description)
                ))
            } else {
                item.detail(language.library_view_text(description))
            }
        })
        .chain([Item::new(
            language.library_view_text("Show book titles and authors"),
            Action::SetReadingControls(crate::reading_controls::ReadingControls {
                library_metadata: !controls.library_metadata,
                ..controls
            }),
        )
        .detail(language.library_view_text(
            "Rows show the title, author, series and pages left instead of the file name",
        ))])
        .chain([
            Item::new(
                language.library_view_text("Series in rows"),
                Action::SetReadingControls(crate::reading_controls::ReadingControls {
                    library_series_place: (controls.library_series_place + 1) % 3,
                    ..controls
                }),
            )
            .detail(language.library_view_text(
                ["After the author", "After the title", "Hidden"]
                    [usize::from(controls.library_series_place.min(2))],
            )),
            Item::new(
                language.library_view_text("Progress in rows"),
                Action::SetReadingControls(crate::reading_controls::ReadingControls {
                    library_progress_style: (controls.library_progress_style + 1) % 4,
                    ..controls
                }),
            )
            .detail(language.library_view_text(
                ["Pages left", "Pages read", "Percent", "Hidden"]
                    [usize::from(controls.library_progress_style.min(3))],
            )),
        ])
        .chain([Item::new(
            language.library_view_text("Ask before opening a file"),
            Action::SetReadingControls(crate::reading_controls::ReadingControls {
                ask_to_open: !controls.ask_to_open,
                ..controls
            }),
        )])
        .chain([Item::new(
            language.library_view_text("Start with"),
            Action::SetReadingControls(crate::reading_controls::ReadingControls {
                start_with: controls.start_with.next(),
                ..controls
            }),
        )
        .detail(language.library_view_text(controls.start_with.label()))])
        .chain([false, true].map(|landscape| {
            let current = if landscape {
                controls.mosaic_columns_landscape
            } else {
                controls.mosaic_columns
            };
            let current = current.unwrap_or(MOSAIC_COLUMNS as u8).clamp(2, 4);
            let next = if current >= 4 { 2 } else { current + 1 };
            let mut chosen = controls;
            if landscape {
                chosen.mosaic_columns_landscape = Some(next);
            } else {
                chosen.mosaic_columns = Some(next);
            }
            Item::new(
                language.library_view_text(if landscape {
                    "Mosaic columns in landscape"
                } else {
                    "Mosaic columns in portrait"
                }),
                Action::SetReadingControls(chosen),
            )
            .detail(current.to_string())
        }))
        .chain(
            [
                (
                    "Show collection mark",
                    crate::reading_controls::ReadingControls {
                        hide_collection_mark: !controls.hide_collection_mark,
                        ..controls
                    },
                ),
                (
                    "Show hint for books with description",
                    crate::reading_controls::ReadingControls {
                        hide_description_hint: !controls.hide_description_hint,
                        ..controls
                    },
                ),
                (
                    "Show progress in mosaic mode",
                    crate::reading_controls::ReadingControls {
                        mosaic_progress: !controls.mosaic_progress,
                        ..controls
                    },
                ),
                (
                    "Flash when displaying covers",
                    crate::reading_controls::ReadingControls {
                        flash_covers: !controls.flash_covers,
                        ..controls
                    },
                ),
            ]
            .map(|(label, next)| {
                Item::new(
                    language.library_view_text(label),
                    Action::SetReadingControls(next),
                )
            }),
        )
        .chain(self.home_folder_items());
        std::iter::once(sort).chain(view_options).collect()
    }

    pub(super) fn set_folder_order(&mut self, order: FolderOrder) -> io::Result<()> {
        if order != self.controls.folder_order {
            let mut controls = self.controls;
            controls.folder_order = order;
            controls.save(&self.controls_path)?;
            self.controls = controls;
            self.browser.listing.sort(order, self.library.recents());
            if self.library_query.is_empty() {
                self.browser.first_page();
            }
        }
        Ok(())
    }

    pub(super) fn refresh_reading_order(&mut self) {
        let order = self.controls.folder_order;
        if order.uses_reading_data() {
            self.browser.listing.sort(order, self.library.recents());
        }
    }

    pub(super) fn folder_reading_percent(&self) -> Option<u8> {
        let fraction = if let Some(fixed) = &self.fixed {
            (fixed.reading.page() + 1) as f64 / fixed.reading.count() as f64
        } else {
            let reading = &self.active.as_ref()?.reading;
            let chapter = reading.chapter;
            let (page, count) = reading.visible_progress_pages(reading.page);
            let within = (page + 1) as f64 / count as f64;
            let weights = reading.progress_weights();
            match (weights.get(chapter..=chapter + 1), weights.last()) {
                (Some([start, end]), Some(&total)) if total > 0 => {
                    (*start as f64 + within * end.saturating_sub(*start) as f64) / total as f64
                }
                _ => (chapter as f64 + within) / reading.probe.chapter_count() as f64,
            }
        };
        fraction
            .is_finite()
            .then(|| (fraction.clamp(0., 1.) * 100.).round() as u8)
    }

    /// KOReader's Open last document sits in the start folder: the home folder, or Documents.
    fn show_continue(&self) -> bool {
        self.archive_contents.is_none()
            && self.browser.directory == self.home_folder.path
            && self.library_query.is_empty()
    }

    fn archive_return_item(&self) -> Option<Item> {
        if self.archive_contents.is_some()
            || !self.library_query.is_empty()
            || self.cover_selection.is_some()
        {
            return None;
        }
        let (archive, source) = self.archive_return.as_ref()?;
        (archive == &self.browser.directory).then(|| {
            let language = self.controls.interface_language;
            let mut item = Item::new(
                language.library_view_text("Back to source folder"),
                Action::Browse(source.clone()),
            )
            .detail(language.library_view_text("Return to the book's original folder"));
            item.folder = true;
            item
        })
    }

    pub(super) fn library_items(&self) -> impl Iterator<Item = Item> + '_ {
        self.library_items_for(&self.library_query)
    }

    fn library_items_for<'a>(&'a self, query: &'a str) -> impl Iterator<Item = Item> + 'a {
        let searching = self.archive_contents.is_none() && !query.is_empty();
        let continue_reading = (!searching && self.show_continue())
            .then(|| {
                self.library.recently_read().next().map(|book| {
                    Item::new(self.last_document_title(book), Action::Continue).detail(format!(
                        "{} · {}",
                        book.title,
                        file_type(&book.path)
                    ))
                })
            })
            .flatten();
        let archive_return = self.archive_return_item().filter(|_| !searching);
        let folder = (!searching)
            .then_some(&self.browser.listing.entries)
            .into_iter()
            .flatten()
            .map(|entry| {
                let mut item = file_item(
                    entry,
                    self.controls.folder_order.sort,
                    self.controls.interface_language,
                );
                if matches!(entry.kind, BrowseKind::Folder) {
                    // KOReader's folder rows give their subfolder and file counts.
                    if let Some(counts) = self.folder_counts(&entry.path) {
                        item.detail = Some(counts);
                    }
                    if self.book_shortcuts.marks_folder(&entry.path) {
                        item.detail = Some(format!("☆ {}", item.detail.unwrap_or_default()));
                    }
                }
                // KOReader's collection mark on a book row, unless Show collection mark is off.
                if !self.controls.hide_collection_mark
                    && let BrowseKind::Readable(book) = &entry.kind
                    && self
                        .library
                        .state_for_path(&book.path, book.size)
                        .is_some_and(|state| {
                            self.library
                                .collections()
                                .iter()
                                .any(|collection| collection.contains(state.id))
                        })
                {
                    item.detail = Some(format!("☆ {}", item.detail.unwrap_or_default()));
                }
                if self.controls.library_metadata
                    && let BrowseKind::Readable(book) = &entry.kind
                    && !crate::epub_members::is_folder_book(&entry.path)
                {
                    self.metadata_row(&mut item, book);
                }
                item
            });
        let search = searching
            .then(|| self.sorted_search_entries(query))
            .into_iter()
            .flatten()
            .filter_map(|entry| {
                let BrowseKind::Readable(book) = entry.kind else {
                    return None;
                };
                let mut item = library_book_item(book.clone());
                if self.controls.library_metadata {
                    self.metadata_row(&mut item, &book);
                }
                Some(item)
            });
        self.home_folder_item()
            .filter(|_| !searching)
            .into_iter()
            .chain(continue_reading)
            .chain(archive_return)
            .chain(folder)
            .chain(search)
    }

    fn sorted_search_entries(&self, query: &str) -> Vec<BrowseEntry> {
        // Reuse the browser's ordering and reading status, including metadata,
        // reverse order, reading progress, and cached modification dates.
        let current = &self.browser.listing.entries;
        let modified = current
            .iter()
            .filter_map(|entry| {
                entry
                    .reading
                    .modified
                    .map(|date| (entry.path.as_path(), date))
            })
            .collect::<BTreeMap<_, _>>();
        let entries = self
            .file_search_results(query)
            .map(|book| BrowseEntry {
                path: book.path.clone(),
                name: book.path.file_name().map_or_else(
                    || book.title.clone(),
                    |name| name.to_string_lossy().into_owned(),
                ),
                kind: BrowseKind::Readable(book.clone()),
                reading: crate::library::FolderReading {
                    modified: modified.get(book.path.as_path()).copied(),
                    ..Default::default()
                },
            })
            .collect();
        let mut listing = BrowseList {
            entries,
            truncated: false,
        };
        self.filter_listing_by_status(&mut listing);
        listing.sort(self.controls.folder_order, self.library.recents());
        listing.entries
    }

    pub(super) fn book_cover_items(&self) -> impl Iterator<Item = Item> + '_ {
        let language = self.controls.interface_language;
        self.browser
            .listing
            .entries
            .iter()
            .filter_map(move |entry| match &entry.kind {
                BrowseKind::Folder => {
                    Some(file_item(entry, self.controls.folder_order.sort, language))
                }
                BrowseKind::Readable(book) if book.format.is_image() => Some(
                    Item::new(&entry.name, Action::SetCustomCover(entry.path.clone()))
                        .detail(file_detail(
                            &entry.path,
                            book.size,
                            Some(language.library_view_text("Image · Use as this book's cover")),
                        ))
                        .leading_icon(bar_icons::IMAGE),
                ),
                _ => None,
            })
    }

    fn library_matches_count(&self, query: &str) -> usize {
        if self.controls.hidden_statuses == 0 {
            self.file_search_results(query).count()
        } else {
            self.sorted_search_entries(query).len()
        }
    }

    fn library_item_count(&self) -> usize {
        self.displayed_count(&self.library_query)
    }

    fn displayed_count(&self, query: &str) -> usize {
        if self.cover_selection.is_some() {
            return self.book_cover_items().count();
        }
        if self.archive_contents.is_some() || query.is_empty() {
            self.browser.listing.entries.len()
                + usize::from(self.show_continue() && self.library.recently_read().next().is_some())
                + usize::from(self.archive_return_item().is_some())
                + usize::from(self.home_folder_item().is_some())
        } else {
            self.library_matches_count(query)
        }
    }

    pub(super) fn up_action(&self) -> Option<(Action, &'static str)> {
        if let Some(contents) = &self.archive_contents {
            if self.browser.directory == contents.navigation_root {
                return Some((Action::Browse(PathBuf::new()), "Back"));
            }
            return self
                .browser
                .directory
                .parent()
                .map(|parent| (Action::Browse(parent.to_owned()), "Up"));
        }
        if !self.library_query.is_empty() {
            Some((Action::ClearLibraryFilter, "Clear"))
        } else if self.home_folder.stops_up(&self.browser.directory) {
            None
        } else {
            self.browser
                .directory
                .parent()
                .map(|parent| (Action::Browse(parent.to_owned()), "Up"))
        }
    }

    pub(super) fn back_to_parent_folder(&mut self) -> Change {
        match self.up_action() {
            Some((action, _)) => match self.activate(action) {
                Ok(()) => self.applied_change(),
                Err(error) => self.report(error),
            },
            None => Change::None,
        }
    }

    fn library_toolbar_visible(&self) -> bool {
        self.cover_selection.is_none() && self.archive_contents.is_none()
    }

    fn library_heading(&self) -> (String, String) {
        let language = self.controls.interface_language;
        if self.cover_selection.is_some() {
            return (
                language.library_view_text("Choose book cover").into(),
                self.library_path_title(&self.browser.directory),
            );
        }
        if let Some(contents) = &self.archive_contents {
            let mut path = crate::library::display_filename(&contents.source.title);
            if let Ok(relative) = self
                .browser
                .directory
                .strip_prefix(&contents.navigation_root)
            {
                for part in relative {
                    path.push_str(" / ");
                    path.push_str(&crate::library::display_filename(&part.to_string_lossy()));
                }
            }
            return if let Some((parent, folder)) = path.rsplit_once(" / ") {
                (folder.into(), parent.into())
            } else {
                (
                    path,
                    contents.parent.as_ref().map_or_else(
                        || self.library_path_title(&contents.previous_browser.directory),
                        |parent| crate::library::display_filename(&parent.source.title),
                    ),
                )
            };
        }
        let path = self.library_path_title(&self.browser.directory);
        if let Some((parent, folder)) = path.rsplit_once(" / ") {
            (folder.into(), parent.into())
        } else {
            (path, String::new())
        }
    }

    fn draw_library_header(&self, canvas: &mut Canvas, layout: NavigationLayout) {
        let language = self.controls.interface_language;
        let (title, context) = self.library_heading();
        let editing = self.inline_library_search();
        let up = self
            .up_action()
            .filter(|(action, _)| !editing && !matches!(action, Action::ClearLibraryFilter));
        let action = language.library_view_text(if editing || self.cover_selection.is_some() {
            "Cancel"
        } else if self.archive_contents.is_some() {
            "Back"
        } else {
            "Exit"
        });
        let rtl = layout.chrome_is_rtl();
        if context.is_empty() && up.is_none() {
            layout.header_action(canvas, &title, action);
        } else {
            let start = if up.is_some() { UP.right() + 8 } else { LIST_X };
            let width = layout.width - 300 - start;
            let eyebrow = layout.chrome_horizontal(Rect::new(start, 26, width, 42));
            let heading = layout.chrome_horizontal(Rect::new(start, 60, width, 88));
            canvas.text(eyebrow, &context, aligned(CAPTION, rtl));
            canvas.text(heading, &title, aligned(primitive_ui::TITLE, rtl));
            canvas.button(layout.back(), action, true, false);
        }
        if up.is_some() {
            let target = layout.chrome_horizontal(UP);
            let ink = control_ink(canvas, target);
            canvas.icon(target.inset(21), arrow(rtl), ink);
        }
        if self.library_toolbar_visible() {
            self.draw_library_search_bar(canvas, layout);
            if editing || !self.library_query.is_empty() {
                return;
            }
            for (label, tool, rect, icon) in toolbar_controls(layout) {
                let label = match tool {
                    LibraryTool::Recent | LibraryTool::Favorites => language.screen_title(label),
                    LibraryTool::Show(Screen::LibraryLayout) => language.library_view_text(label),
                    _ => language.text(label),
                };
                let pressed = canvas.control_pressed(rect, false);
                super::reading_bars::page_controls::draw_selector(
                    canvas, rect, icon, label, 28, false, pressed,
                );
            }
        } else {
            let (hint, label) = if let Some(contents) = &self.archive_contents {
                (
                    bar_icons::ARCHIVE,
                    format!(
                        "{} · {}",
                        language.library_view_text("Archive contents"),
                        file_detail(&contents.source.path, contents.source.size, None)
                    ),
                )
            } else {
                (
                    bar_icons::IMAGE,
                    language
                        .library_view_text("Tap an image to use it as this book's cover")
                        .to_owned(),
                )
            };
            canvas.icon(
                layout.chrome_horizontal(Rect::new(LIST_X, 210, 42, 42)),
                hint,
                SECONDARY,
            );
            let text =
                layout.chrome_horizontal(Rect::new(LIST_X + 64, 212, layout.width - 144, 70));
            canvas.text(text, &label, aligned(CAPTION.lines(2), rtl));
        }
    }

    fn library_page_jump(&self) -> bool {
        self.library_toolbar_visible()
            && self.notice.is_none()
            && (!self.library_query.is_empty() || !self.browser.listing.truncated)
    }

    fn displayed_query(&self) -> std::borrow::Cow<'_, str> {
        if self.inline_library_search() {
            self.editor.string().trim().to_owned().into()
        } else {
            self.library_query.as_str().into()
        }
    }

    fn displayed_page(&self, page_size: usize, count: usize) -> usize {
        let first = if self.inline_library_search() {
            self.library_navigation.draft_first
        } else {
            self.browser.first_item
        };
        first.min(count.saturating_sub(1)) / page_size
    }

    fn document_list(&self, layout: NavigationLayout, count: usize) -> DocumentList {
        let editing = self.inline_library_search();
        let filtered = editing || !self.library_query.is_empty() && self.library_toolbar_visible();
        let top = if filtered { RESULTS_Y } else { LIBRARY_LIST_Y };
        let mut pager = library_pager(layout);
        if editing {
            let shift = layout.height - layout.keyboard().keyboard_area().y;
            pager.0.y -= shift;
            pager.1.y -= shift;
            pager.2.y -= shift;
        }
        let mut bottom = pager.0.y;
        let columns = self.mosaic_columns(layout);
        let mosaic = self.controls.library_layout == LibraryLayout::CoverMosaic
            && self.cover_selection.is_none()
            && bottom - top >= MOSAIC_TILE_HEIGHT;
        let height = file_row_height(layout);
        if editing
            && !mosaic
            && count <= ((layout.keyboard().keyboard_area().y - top) / height) as usize
            && self.notice.is_none()
        {
            bottom = layout.keyboard().keyboard_area().y;
        }
        let page_size = if !filtered {
            library_page_size(
                layout,
                self.controls.library_layout,
                self.cover_selection.is_some(),
                columns,
            )
        } else if mosaic {
            ((bottom - top + MOSAIC_GAP) / (MOSAIC_TILE_HEIGHT + MOSAIC_GAP)).max(1) as usize
                * columns
        } else {
            ((bottom - top) / height).max(1) as usize
        };
        DocumentList {
            top,
            bottom,
            page_size,
            mosaic,
            columns,
            pager,
        }
    }

    pub(super) fn draw_library(&self, canvas: &mut Canvas) {
        let layout = self.navigation_layout();
        let language = self.controls.interface_language;
        let selecting_cover = self.cover_selection.is_some();
        self.draw_library_header(canvas, layout);
        let editing = self.inline_library_search();
        let query = self.displayed_query();
        let count = self.displayed_count(&query);
        let list = self.document_list(layout, count);
        let page_size = list.page_size;
        let page = self.displayed_page(page_size, count);
        let first = page * page_size;
        let rows: Vec<_> = if selecting_cover {
            self.book_cover_items()
                .skip(first)
                .take(page_size)
                .collect()
        } else {
            self.library_items_for(&query)
                .skip(first)
                .take(page_size)
                .collect()
        };
        if list.top == LIBRARY_LIST_Y
            && !rows
                .first()
                .is_some_and(|item| matches!(item.action, Action::Continue))
        {
            canvas.fill(layout.body(LIBRARY_LIST_Y - 12, 2), HAIRLINE);
        }
        if rows.is_empty() {
            let (icon, message) = if !query.is_empty() {
                (bar_icons::SEARCH, "No documents match your search.")
            } else if selecting_cover {
                (bar_icons::IMAGE, "No images in this folder.")
            } else {
                (FOLDER, "This folder is empty.")
            };
            let center = (list.top + list.bottom) / 2;
            canvas.icon(
                Rect::new(layout.width / 2 - 52, center - 108, 104, 104),
                icon,
                SECONDARY,
            );
            canvas.text(
                layout.body(center + 18, 106),
                language.library_view_text(message),
                TextStyle::new(36).bold().center().lines(2),
            );
        } else if list.mosaic {
            for (index, item) in rows.iter().enumerate() {
                let tile = list.slot(layout, index);
                let cover = self.item_cover_thumbnail(item);
                draw_mosaic_item(canvas, tile, item, cover, self.mosaic_marks(item));
            }
        } else {
            for (index, item) in rows.iter().enumerate() {
                let row = list.slot(layout, index);
                let cover = self.item_cover_thumbnail(item);
                if matches!(item.action, Action::Continue)
                    && let Some(book) = self.library.recently_read().next()
                {
                    let percent = book.reading_percent.filter(|_| {
                        !self.controls.library_metadata || self.controls.library_progress_style != 3
                    });
                    draw_continue(canvas, layout, row, item, book, cover, percent);
                    continue;
                }
                let described = cover.is_some() && self.mosaic_marks(item).described;
                let details = self.library_details_button(layout, row, &item.action);
                draw_file(canvas, layout, row, item, cover, described, details);
                if index + 1 < rows.len() {
                    canvas.fill(
                        layout.chrome_horizontal(Rect::new(
                            row.x + 104,
                            row.bottom() - 1,
                            row.w - 104,
                            1,
                        )),
                        HAIRLINE,
                    );
                }
            }
        }

        if editing {
            canvas.keyboard(self.editor.layer, language.library_view_text("Find"), None);
        }
        let (previous, next, counter) = list.pager;
        if count > page_size {
            canvas.fill(layout.body(previous.y - 8, 1), HAIRLINE);
        }
        if page > 0 {
            draw_page_button(
                canvas,
                previous,
                language.library_view_text("Previous"),
                layout.chrome_is_rtl(),
            );
        }
        if first + rows.len() < count {
            draw_page_button(
                canvas,
                next,
                language.library_view_text("Next"),
                !layout.chrome_is_rtl(),
            );
        }
        let truncated = !selecting_cover && query.is_empty() && self.browser.listing.truncated;
        if let Some(text) = self.notice.as_deref().or_else(|| {
            truncated.then(|| language.library_view_text("Showing part of this folder"))
        }) {
            canvas.text(counter, text, CAPTION.center().lines(2));
        } else if count > page_size {
            let label = format!("{} / {}", page + 1, count.div_ceil(page_size));
            let jump = !editing && self.library_page_jump();
            let ink = if jump {
                control_ink(canvas, counter)
            } else {
                SECONDARY
            };
            let text = Rect::new(counter.x, counter.y + 28, counter.w, 48);
            canvas.text(text, &label, TextStyle::new(32).bold().center().ink(ink));
            if jump {
                let width = canvas.measure(&label, 32) + 14;
                canvas.fill(
                    Rect::new((layout.width - width) / 2, text.bottom() + 3, width, 2),
                    ink,
                );
            }
        }
    }

    fn library_details_button(
        &self,
        layout: NavigationLayout,
        row: Rect,
        action: &Action,
    ) -> Option<Rect> {
        (self.library_toolbar_visible() && matches!(action, Action::Open(_)))
            .then(|| layout.chrome_horizontal(Rect::new(row.right() - 108, row.y, 108, row.h)))
    }

    /// KOReader's page counter prompt: a number goes to that page, a single
    /// letter to the first entry starting with it, anything else searches.
    pub(super) fn library_go_to(&mut self, text: &str) {
        self.show(Screen::Library);
        let layout = self.navigation_layout();
        let count = self.library_item_count();
        let page_size = self.document_list(layout, count).page_size;
        if let Ok(page) = text.parse::<usize>() {
            let pages = count.div_ceil(page_size).max(1);
            self.browser.first_item = (page.clamp(1, pages) - 1) * page_size;
            return;
        }
        let mut letters = text.chars();
        if let (Some(letter), None) = (letters.next(), letters.next())
            && letter.is_alphanumeric()
        {
            let wanted = letter.to_lowercase().collect::<String>();
            let found = self
                .library_items()
                .position(|item| item.title.to_lowercase().starts_with(&wanted));
            if let Some(index) = found {
                self.browser.first_item = index / page_size * page_size;
            } else {
                self.notice = Some(format!("Nothing starts with {letter}"));
            }
            return;
        }
        if !text.is_empty() {
            self.library_query = text.to_owned();
            self.remember_library_query(text);
            self.browser.first_page();
        }
    }

    /// Exercise the same row, cover or Continue reading target as a user.
    /// The verifier must follow the current listing, including the active
    /// sort order, the optional Continue row, and the actual viewport.
    pub(crate) fn verify_picker_selection(&mut self, path: Option<&Path>) -> Result<()> {
        use primitive_app::App;
        if self.screen != Screen::Library || !self.library_toolbar_visible() {
            return Err("Reader is not showing the Documents list".into());
        }
        if let Some(path) = path
            && let Some(entry) = self
                .browser
                .listing
                .entries
                .iter()
                .find(|entry| entry.path == path)
        {
            match entry.kind {
                BrowseKind::KindleProtected { .. } => {
                    return Err("Protected Kindle book: open in Kindle Library".into());
                }
                BrowseKind::Unavailable { too_large, .. } => {
                    return Err(if too_large {
                        "Picker reports this file exceeds its format limit"
                    } else if path
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("kfx"))
                    {
                        "KFX: open in Kindle Library"
                    } else {
                        "Picker reports an unsupported format"
                    }
                    .into());
                }
                _ => {}
            }
        }
        let index = self
            .library_items()
            .position(|row| match (path, row.action) {
                (Some(path), Action::Browse(folder)) => path == folder,
                (Some(path), Action::Open(book)) => path == book.path,
                (None, Action::Continue) => true,
                _ => false,
            })
            .ok_or(if path.is_some() {
                "Document or directory is missing from Reader's picker"
            } else {
                "Continue reading is missing from Reader's picker"
            })?;
        let layout = self.navigation_layout();
        let count = self.library_item_count();
        let list = self.document_list(layout, count);
        let page = self.displayed_page(list.page_size, count);
        let target = index / list.page_size;
        for _ in 0..page.abs_diff(target) {
            self.input(if page < target {
                Input::PageForward
            } else {
                Input::PageBack
            });
        }
        if self.displayed_page(list.page_size, count) != target {
            return Err("Reader did not reach the requested Documents page".into());
        }
        let row = list.slot(layout, index % list.page_size);
        self.input(Input::Tap(
            (row.x + row.w / 2) as f32,
            (row.y + row.h / 2) as f32,
        ));
        Ok(())
    }

    pub(super) fn library_input(&mut self, input: Input) -> Change {
        let layout = self.navigation_layout();
        if self.library_toolbar_visible()
            && let Input::Tap(x, y) = input
            && let Some(change) = self.library_search_bar_tap(layout, x, y)
        {
            return change;
        }
        let editing = self.inline_library_search();
        let query = self.displayed_query();
        let count = self.displayed_count(&query);
        let list = self.document_list(layout, count);
        let page_size = list.page_size;
        let page = self.displayed_page(page_size, count);
        let last = count.saturating_sub(1) / page_size;
        let (previous, next, counter) = list.pager;
        if let Some(page) = pager_destination(input, previous, next, page, last) {
            return self.navigate_folder_page(page, page_size);
        }
        let apply = |reader: &mut Reader, action| match reader.activate(action) {
            Ok(()) => Change::Partial,
            Err(error) => reader.report(error),
        };
        let direction = match input {
            Input::Tap(x, y) if layout.back().contains(x, y) => {
                if self.archive_contents.is_some() {
                    self.close_archive_contents();
                    return Change::Full;
                }
                if self.cover_selection.is_some() {
                    self.cover_selection = None;
                    self.show(Screen::BookDetails);
                    return Change::Partial;
                }
                return self.exit();
            }
            Input::Tap(x, y)
                if !editing
                    && self.library_query.is_empty()
                    && layout.chrome_horizontal(UP).contains(x, y) =>
            {
                return self
                    .up_action()
                    .map_or(Change::None, |(action, _)| apply(self, action));
            }
            // KOReader's page counter: tap to go to a letter or page, or search.
            Input::Tap(x, y)
                if !editing
                    && count > page_size
                    && self.library_page_jump()
                    && counter.contains(x, y) =>
            {
                self.library_goto = true;
                self.show(Screen::LibraryFind);
                self.editor = super::Editor::new(96);
                return Change::Partial;
            }
            Input::PageBack if page == 0 && editing => {
                self.show(Screen::Library);
                return Change::Partial;
            }
            Input::PageBack if page == 0 => {
                return self
                    .up_action()
                    .map_or(Change::None, |(action, _)| apply(self, action));
            }
            Input::PageBack => -1,
            Input::PageForward => 1,
            Input::Swipe { dx, dy, .. } if dy.abs() > dx.abs() => {
                if dy < 0.0 {
                    1
                } else {
                    -1
                }
            }
            Input::Tap(x, y) | Input::LongTap(x, y) => {
                if matches!(input, Input::Tap(..))
                    && !editing
                    && self.library_toolbar_visible()
                    && self.library_query.is_empty()
                    && let Some((_, tool, _, _)) =
                        toolbar_controls(layout).find(|(_, _, rect, _)| rect.contains(x, y))
                {
                    return apply(self, tool.action());
                }
                let slot = (0..page_size).find(|&slot| list.slot(layout, slot).contains(x, y));
                let action = slot
                    .and_then(|slot| {
                        if self.cover_selection.is_some() {
                            self.book_cover_items().nth(page * page_size + slot)
                        } else {
                            self.library_items_for(&query).nth(page * page_size + slot)
                        }
                    })
                    .map(|item| item.action);
                let details = !list.mosaic
                    && slot.zip(action.as_ref()).is_some_and(|(index, action)| {
                        self.library_details_button(layout, list.slot(layout, index), action)
                            .is_some_and(|target| target.contains(x, y))
                    });
                if editing && !matches!(action, None | Some(Action::Heading)) {
                    self.commit_library_search();
                }
                if details || matches!(input, Input::LongTap(..)) {
                    if self.archive_contents.is_some() {
                        return Change::None;
                    }
                    return match action {
                        Some(Action::Open(book)) => match self.organize_book(book, Screen::Library)
                        {
                            Ok(()) => Change::Partial,
                            Err(error) => self.report(error),
                        },
                        // KOReader's Open last document asks first on hold.
                        Some(Action::Continue) => apply(
                            self,
                            Action::RecentHistory(super::recent_history::Command::AskOpenLast(
                                false,
                            )),
                        ),
                        // KOReader's folder hold offers "Add to folder shortcuts".
                        Some(Action::Browse(folder)) if self.cover_selection.is_none() => apply(
                            self,
                            Action::BookShortcut(super::book_shortcuts::Command::HoldFolder(
                                folder,
                            )),
                        ),
                        _ => Change::None,
                    };
                }
                return match action {
                    Some(Action::Heading) | None => Change::None,
                    Some(action) => apply(self, action),
                };
            }
            _ => return Change::None,
        };
        let Some(page) = page
            .checked_add_signed(direction)
            .filter(|page| page * page_size < count)
        else {
            return Change::None;
        };
        self.navigate_folder_page(page, page_size)
    }

    fn navigate_folder_page(&mut self, page: usize, page_size: usize) -> Change {
        if self.inline_library_search() {
            self.library_navigation.draft_first = page * page_size;
        } else {
            self.browser.first_item = page * page_size;
        }
        self.notice = None;
        self.cover_refresh()
    }

    /// KOReader's "Flash when displaying covers": a page with covers gets a full refresh.
    fn cover_refresh(&self) -> Change {
        if self.controls.flash_covers {
            Change::Full
        } else {
            Change::Partial
        }
    }
}

fn sort_label(sort: FolderSort) -> &'static str {
    match sort {
        FolderSort::NaturalName => "Natural name",
        FolderSort::FileName => "File name",
        FolderSort::FileType => "File type",
        FolderSort::LastRead => "Last read",
        FolderSort::ReadingProgress => "Reading progress",
        FolderSort::Size => "File size",
        FolderSort::Title => "Book title",
        FolderSort::DateModified => "Date modified",
        FolderSort::Authors => "Authors",
        FolderSort::Series => "Series",
        FolderSort::Keywords => "Keywords",
        FolderSort::Rating => "Rating",
        FolderSort::PercentUnopenedFirst => "Percent, unopened first",
        FolderSort::PercentUnopenedLast => "Percent, unopened last",
    }
}

fn toolbar_controls(
    layout: NavigationLayout,
) -> impl Iterator<Item = (&'static str, LibraryTool, Rect, Icon)> {
    let gap = 8;
    let width = layout.width - 2 * LIST_X - (TOOLBAR.len() as i32 - 1) * gap;
    let mut left = LIST_X;
    TOOLBAR
        .into_iter()
        .map(move |(label, tool, percent, icon)| {
            let button_width = width * percent / 100;
            let rect = Rect::new(left, 260, button_width, 120);
            left += button_width + gap;
            (label, tool, layout.chrome_horizontal(rect), icon)
        })
}

fn aligned(style: TextStyle, rtl: bool) -> TextStyle {
    if rtl { style.right() } else { style }
}

fn arrow(right: bool) -> Icon {
    if right {
        bar_icons::NEXT_PAGE
    } else {
        bar_icons::PREVIOUS_PAGE
    }
}

fn control_ink(canvas: &mut Canvas, target: Rect) -> u8 {
    if canvas.control_pressed(target, false) {
        canvas.panel(target.inset(2), 16, 2, BLACK);
        PAPER
    } else {
        BLACK
    }
}

fn caption_size(canvas: &mut Canvas, text: &str, width: i32) -> i32 {
    // Leave room for bold glyphs and longer translated labels.
    let measured = canvas.measure(text, 28).max(1);
    ((width * 26) / measured).clamp(22, 28)
}

struct DocumentList {
    top: i32,
    bottom: i32,
    page_size: usize,
    mosaic: bool,
    columns: usize,
    pager: (Rect, Rect, Rect),
}

impl DocumentList {
    fn slot(&self, layout: NavigationLayout, index: usize) -> Rect {
        let mut rect = if self.mosaic {
            mosaic_tile(layout, index, self.columns)
        } else {
            file_row(layout, index)
        };
        rect.y += self.top - LIBRARY_LIST_Y;
        rect
    }
}

fn library_pager(layout: NavigationLayout) -> (Rect, Rect, Rect) {
    let extend = |area: Rect| Rect::new(area.x, area.y - 16, area.w, 100);
    (
        extend(layout.previous()),
        extend(layout.next()),
        layout.footer_text(310, 120, 100),
    )
}

fn draw_page_button(canvas: &mut Canvas, target: Rect, label: &str, right: bool) {
    let ink = control_ink(canvas, target);
    let icon_x = if right {
        target.right() - 52
    } else {
        target.x + 10
    };
    let label_x = if right { target.x + 8 } else { target.x + 54 };
    let label_width = target.w - 62;
    let size = caption_size(canvas, label, label_width);
    canvas.icon(Rect::new(icon_x, target.y + 29, 42, 42), arrow(right), ink);
    canvas.text(
        Rect::new(label_x, target.y + 31, label_width, 48),
        label,
        TextStyle::new(size).bold().center().ink(ink),
    );
}

// Keep ten rows in portrait and seven when rotated. Only landscape
// needs a tighter row, still above the 100 px touch minimum.
fn file_row_height(layout: NavigationLayout) -> i32 {
    let available = layout.previous().y - LIBRARY_LIST_Y - 16;
    (available / 7).clamp(100, ROW_HEIGHT)
}

fn file_rows(layout: NavigationLayout) -> usize {
    let body_height = layout.previous().y - LIBRARY_LIST_Y - 16;
    ((body_height / file_row_height(layout)).max(1) as usize).min(MAX_FILE_ROWS)
}

fn library_page_size(
    layout: NavigationLayout,
    library_layout: LibraryLayout,
    selecting_cover: bool,
    columns: usize,
) -> usize {
    if library_layout == LibraryLayout::CoverMosaic && !selecting_cover {
        mosaic_rows(layout) * columns
    } else {
        file_rows(layout)
    }
}

fn mosaic_rows(layout: NavigationLayout) -> usize {
    let body_height = layout.previous().y - LIBRARY_LIST_Y - 16;
    ((body_height + MOSAIC_GAP) / (MOSAIC_TILE_HEIGHT + MOSAIC_GAP)).max(1) as usize
}

fn mosaic_tile(layout: NavigationLayout, slot: usize, columns: usize) -> Rect {
    let width = (layout.width - 2 * LIST_X - (columns as i32 - 1) * MOSAIC_GAP) / columns as i32;
    let row = slot / columns;
    let column = slot % columns;
    let body = layout.body(
        LIBRARY_LIST_Y + row as i32 * (MOSAIC_TILE_HEIGHT + MOSAIC_GAP),
        MOSAIC_TILE_HEIGHT,
    );
    layout.chrome_horizontal(Rect::new(
        LIST_X + column as i32 * (width + MOSAIC_GAP),
        body.y,
        width,
        body.h,
    ))
}

fn file_row(layout: NavigationLayout, slot: usize) -> Rect {
    let height = file_row_height(layout);
    layout.body(LIBRARY_LIST_Y + slot as i32 * height, height)
}

fn file_item(
    entry: &BrowseEntry,
    sort: FolderSort,
    language: super::interface_language::InterfaceLanguage,
) -> Item {
    let (action, detail) = match &entry.kind {
        BrowseKind::Folder => (
            Action::Browse(entry.path.clone()),
            language.library_view_text("Folder").into(),
        ),
        BrowseKind::Readable(book) => (
            Action::Open(book.clone()),
            file_detail(
                &entry.path,
                book.size,
                reading_detail(entry, sort, language).as_deref(),
            ),
        ),
        BrowseKind::KindleProtected { size } => (
            Action::Heading,
            file_detail(
                &entry.path,
                *size,
                Some(language.library_view_text("Protected · Open in Kindle Library")),
            ),
        ),
        BrowseKind::Unavailable { size, too_large } => (
            Action::Heading,
            file_detail(
                &entry.path,
                *size,
                Some(
                    language.library_view_text(if *too_large {
                        "Too large for Reader"
                    } else if entry
                        .path
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("kfx"))
                    {
                        "Open in Kindle Library"
                    } else {
                        "Not supported in Reader"
                    }),
                ),
            ),
        ),
    };
    let mut item = if matches!(entry.kind, BrowseKind::Readable(_))
        && crate::epub_members::is_folder_book(&entry.path)
    {
        let description = reading_detail(entry, sort, language).map_or_else(
            || {
                language
                    .library_view_text("EPUB · Extracted publication")
                    .to_owned()
            },
            |reading| format!("EPUB · {reading}"),
        );
        Item::new(language.library_view_text("Read this book"), action).detail(description)
    } else {
        Item::new(&entry.name, action).detail(detail)
    };
    item.folder = matches!(entry.kind, BrowseKind::Folder);
    item.leading_icon = Some(if item.folder {
        FOLDER
    } else {
        document_icon_for_path(&entry.path)
    });
    item
}

fn archive_member_prefix(
    contents: &super::ArchiveContents,
    directory: &Path,
) -> io::Result<String> {
    let relative = directory
        .strip_prefix(&contents.navigation_root)
        .map_err(|_| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "That archive folder is unavailable",
            )
        })?;
    let mut components = Vec::new();
    for component in relative.components() {
        let std::path::Component::Normal(name) = component else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "That archive folder is unavailable",
            ));
        };
        let name = name.to_str().ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "That archive folder is unavailable",
            )
        })?;
        components.push(name);
    }
    let prefix = if components.is_empty() {
        String::new()
    } else {
        format!("{}/", components.join("/"))
    };
    if !prefix.is_empty()
        && !contents
            .entries
            .iter()
            .any(|entry| entry.name.starts_with(&prefix))
    {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "That archive folder no longer contains readable documents",
        ));
    }
    Ok(prefix)
}

fn archive_directory_listing(
    contents: &super::ArchiveContents,
    directory: &Path,
    prefix: &str,
) -> BrowseList {
    let mut folders = BTreeMap::<String, PathBuf>::new();
    let mut entries = Vec::new();
    for entry in &contents.entries {
        let Some(remainder) = entry.name.strip_prefix(prefix) else {
            continue;
        };
        if let Some((folder, _)) = remainder.split_once('/') {
            if !folder.is_empty() {
                folders
                    .entry(folder.to_owned())
                    .or_insert_with(|| directory.join(folder));
            }
            continue;
        }
        if remainder.is_empty() {
            continue;
        }
        entries.push(BrowseEntry {
            path: entry.preview.path.clone(),
            name: crate::library::display_filename(remainder),
            kind: if entry.too_large {
                BrowseKind::Unavailable {
                    size: entry.size,
                    too_large: true,
                }
            } else {
                BrowseKind::Readable(entry.preview.clone())
            },
            reading: Default::default(),
        });
    }
    entries.extend(folders.into_iter().map(|(name, path)| BrowseEntry {
        path,
        name,
        kind: BrowseKind::Folder,
        reading: Default::default(),
    }));
    BrowseList {
        entries,
        truncated: false,
    }
}

fn reading_detail(
    entry: &BrowseEntry,
    sort: FolderSort,
    language: super::interface_language::InterfaceLanguage,
) -> Option<String> {
    // Reflowable books have no fixed page total. Like KOReader's detailed list
    // ("42 % of 310 pages"), a reflow book shows its page total from its last
    // save beside its progress.
    let pages_read = match (entry.reading.pages_read, entry.reading.page_total) {
        (Some(read), Some(total)) => Some(format!(
            "{read} / {total} {}",
            language.library_view_text("pages read")
        )),
        _ => entry
            .reading
            .reflow_pages
            .map(|total| format!("{total} {}", language.library_view_text("pages"))),
    };
    let unopened = entry.reading.last_read.is_none()
        && matches!(entry.reading.progress, FolderProgress::Unopened);
    // An untouched book has nothing to report, except in the progress sort, where
    // its status is the sort key.
    if pages_read.is_none() && unopened && sort != FolderSort::ReadingProgress {
        return None;
    }
    let join = |status: String| match &pages_read {
        Some(pages) => format!("{pages} · {status}"),
        None => status,
    };
    if sort == FolderSort::LastRead {
        let label = if entry.reading.last_read.is_some() {
            "Opened"
        } else {
            "Unopened"
        };
        return Some(join(language.library_view_text(label).to_owned()));
    }
    let progress = if sort == FolderSort::ReadingProgress {
        match entry.reading.progress {
            FolderProgress::Started(Some(percent)) => format!("{percent}%"),
            FolderProgress::Started(None) => language.library_view_text("In progress").into(),
            FolderProgress::OnHold => language.library_view_text("On hold").into(),
            FolderProgress::Unopened => language.library_view_text("Unopened").into(),
            FolderProgress::Finished => language.library_view_text("Finished").into(),
            FolderProgress::LastPage => "100%".into(),
        }
    } else {
        match entry.reading.progress {
            FolderProgress::Started(Some(percent)) => {
                format!("{percent}% · {}", language.library_view_text("In progress"))
            }
            FolderProgress::Started(None) => language.library_view_text("In progress").into(),
            FolderProgress::OnHold => language.library_view_text("On hold").into(),
            FolderProgress::Unopened => language.library_view_text("Unopened").into(),
            FolderProgress::Finished => language.library_view_text("Finished").into(),
            FolderProgress::LastPage => {
                format!("100% · {}", language.library_view_text("Finished"))
            }
        }
    };
    Some(join(progress))
}

pub(super) fn file_type(path: &Path) -> String {
    if crate::epub_members::is_folder_book(path) {
        return "EPUB".into();
    }
    path.extension()
        .and_then(|extension| extension.to_str())
        .filter(|extension| !extension.is_empty() && extension.chars().count() <= 8)
        .map_or_else(|| "File".into(), str::to_uppercase)
}

fn file_detail(path: &Path, size: u64, status: Option<&str>) -> String {
    let size = if size < 1024 {
        format!("{size} B")
    } else if size < 1_048_576 {
        format!("{:.1} KB", size as f64 / 1024.0)
    } else if size < 1_073_741_824 {
        format!("{:.1} MB", size as f64 / 1_048_576.0)
    } else {
        format!("{:.1} GB", size as f64 / 1_073_741_824.0)
    };
    let mut detail = format!("{} · {size}", file_type(path));
    if let Some(status) = status {
        detail.push_str(" · ");
        detail.push_str(status);
    }
    detail
}

fn encode_cover_thumbnail(image: &GrayImage) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(8 + image.pixels.len());
    bytes.extend_from_slice(COVER_THUMB_MAGIC);
    bytes.extend_from_slice(&(image.width as u16).to_le_bytes());
    bytes.extend_from_slice(&(image.height as u16).to_le_bytes());
    bytes.extend_from_slice(&image.pixels);
    bytes
}

fn decode_cover_thumbnail(bytes: &[u8]) -> Option<GrayImage> {
    if bytes.get(..4)? != &COVER_THUMB_MAGIC[..] {
        return None;
    }
    let width = u16::from_le_bytes(bytes.get(4..6)?.try_into().ok()?) as u32;
    let height = u16::from_le_bytes(bytes.get(6..8)?.try_into().ok()?) as u32;
    if width != COVER_THUMB_WIDTH || height != COVER_THUMB_HEIGHT {
        return None;
    }
    let expected = (width * height) as usize;
    let pixels = bytes.get(8..)?;
    if pixels.len() != expected {
        return None;
    }
    Some(GrayImage {
        width,
        height,
        pixels: pixels.to_vec(),
    })
}

fn draw_continue(
    canvas: &mut Canvas,
    layout: NavigationLayout,
    row: Rect,
    item: &Item,
    book: &crate::library::BookState,
    cover: Option<GrayImage>,
    percent: Option<u8>,
) {
    let pressed = canvas.control_pressed(row, false);
    let (ink, secondary) = if pressed {
        (PAPER, PAPER)
    } else {
        (BLACK, SECONDARY)
    };
    let rtl = layout.chrome_is_rtl();
    canvas.panel(row, 22, 3, if pressed { BLACK } else { PAPER });
    if let Some(cover) = cover {
        draw_list_cover(canvas, layout, row, cover, false);
    } else {
        let glyph = layout.chrome_horizontal(Rect::new(row.x + 20, row.y + 24, 68, 68));
        canvas.icon(glyph, bar_icons::BOOK, ink);
    }
    let width = row.w - 188 - if percent.is_some() { 218 } else { 0 };
    let label = format!("{} · {}", item.title, file_type(&book.path));
    let caption = layout.chrome_horizontal(Rect::new(row.x + 104, row.y + 11, width, 40));
    let title = layout.chrome_horizontal(Rect::new(row.x + 104, row.y + 49, width, 56));
    canvas.text(caption, &label, aligned(CAPTION.ink(secondary), rtl));
    canvas.text(
        title,
        &book.title,
        aligned(TextStyle::new(38).bold().ink(ink), rtl),
    );
    if let Some(percent) = percent {
        let track = layout.chrome_horizontal(Rect::new(row.right() - 274, row.y + 76, 178, 7));
        let label = Rect::new(track.x, row.y + 22, track.w, 46);
        canvas.text(
            label,
            &format!("{percent}%"),
            TextStyle::new(30).bold().center().ink(ink),
        );
        draw_progress(canvas, track, percent, ink, rtl);
    }
    let glyph = layout.chrome_horizontal(Rect::new(row.right() - 66, row.y + 37, 42, 42));
    canvas.icon(glyph, arrow(!rtl), ink);
}

fn draw_progress(canvas: &mut Canvas, track: Rect, percent: u8, ink: u8, rtl: bool) {
    canvas.fill(track, if ink == PAPER { SECONDARY } else { HAIRLINE });
    let width = track.w * i32::from(percent.min(100)) / 100;
    if width > 0 {
        let x = if rtl { track.right() - width } else { track.x };
        canvas.fill(Rect::new(x, track.y, width, track.h), ink);
    }
}

fn draw_list_cover(
    canvas: &mut Canvas,
    layout: NavigationLayout,
    row: Rect,
    cover: GrayImage,
    described: bool,
) {
    let mut cover = resize_cover(cover, LIST_COVER_WIDTH, LIST_COVER_HEIGHT);
    if described {
        paint_cover_description_mark(&mut cover);
    }
    let target = layout.chrome_horizontal(Rect::new(
        row.x + 23,
        row.y + (row.h - LIST_COVER_HEIGHT as i32) / 2,
        LIST_COVER_WIDTH as i32,
        LIST_COVER_HEIGHT as i32,
    ));
    canvas.picture(target, cover);
}

fn draw_file(
    canvas: &mut Canvas,
    layout: NavigationLayout,
    row: Rect,
    item: &Item,
    cover: Option<GrayImage>,
    described: bool,
    details: Option<Rect>,
) {
    let rtl = layout.chrome_is_rtl();
    let folder = matches!(item.action, Action::Browse(_));
    let available = !matches!(item.action, Action::Heading);
    let button_width = details.map_or(0, |target| target.w);
    let target = layout.chrome_horizontal(Rect::new(row.x, row.y, row.w - button_width, row.h));
    let ink = if available {
        control_ink(canvas, target)
    } else {
        SECONDARY
    };
    let secondary = if ink == PAPER { PAPER } else { SECONDARY };
    if let Some(cover) = cover {
        draw_list_cover(canvas, layout, row, cover, described);
    } else {
        let icon = if folder {
            FOLDER
        } else {
            item.leading_icon.unwrap_or(FILE)
        };
        let size = if folder { 62 } else { 58 };
        let glyph = layout.chrome_horizontal(Rect::new(
            row.x + (104 - size) / 2,
            row.y + (row.h - size) / 2,
            size,
            size,
        ));
        canvas.icon(glyph, icon, ink);
    }
    let start = row.x + 104;
    let width = row.right() - start - button_width - if folder { 76 } else { 14 };
    let title = layout.chrome_horizontal(Rect::new(start, row.y + 11, width, 52));
    canvas.text(
        title,
        &item.title,
        aligned(
            TextStyle::new(38)
                .bold()
                .ink(if item.dim { secondary } else { ink }),
            rtl,
        ),
    );
    if let Some(detail) = &item.detail {
        let caption = layout.chrome_horizontal(Rect::new(start, row.y + 65, width, 42));
        canvas.text(caption, detail, aligned(CAPTION.ink(secondary), rtl));
    }
    if let Some(target) = details {
        let dots = control_ink(canvas, target);
        for offset in [-17, 0, 17] {
            canvas.circle(
                Rect::new(
                    target.x + target.w / 2 + offset - 5,
                    target.y + target.h / 2 - 5,
                    10,
                    10,
                ),
                dots,
            );
        }
    } else if folder {
        let glyph = layout.chrome_horizontal(Rect::new(row.right() - 68, row.y + 38, 40, 40));
        canvas.icon(glyph, arrow(!rtl), ink);
    }
}

fn resize_cover(image: GrayImage, width: u32, height: u32) -> GrayImage {
    let source = image::GrayImage::from_raw(image.width, image.height, image.pixels)
        .expect("cover thumbnail dimensions were validated");
    if source.width() == width && source.height() == height {
        return GrayImage {
            width,
            height,
            pixels: source.into_raw(),
        };
    }
    let resized = image::imageops::resize(
        &source,
        width,
        height,
        image::imageops::FilterType::Triangle,
    );
    GrayImage {
        width,
        height,
        pixels: resized.into_raw(),
    }
}

/// KOReader's mosaic marks: a dog-ear for opened, on hold and finished books,
/// a star for books in a collection, and a progress bar under the cover.
#[derive(Clone, Copy, Default)]
struct MosaicMarks {
    status: Option<ReadingStatus>,
    percent: Option<u8>,
    in_collection: bool,
    /// KOReader marks a cover whose book has a description.
    described: bool,
}

impl Reader {
    fn mosaic_marks(&self, item: &Item) -> MosaicMarks {
        let state = match &item.action {
            Action::Continue => self.library.recently_read().next(),
            Action::OpenTracked(id) => self.library.state(*id),
            Action::Open(book) => self.library.state_for_path(&book.path, book.size),
            _ => None,
        };
        let Some(state) = state else {
            return MosaicMarks::default();
        };
        MosaicMarks {
            status: Some(state.status()).filter(|status| *status != ReadingStatus::Unread),
            percent: state
                .reading_percent
                .filter(|_| self.controls.mosaic_progress),
            in_collection: !self.controls.hide_collection_mark
                && self
                    .library
                    .collections()
                    .iter()
                    .any(|collection| collection.contains(state.id)),
            described: !self.controls.hide_description_hint
                && state
                    .imported_document_properties
                    .description
                    .as_deref()
                    .is_some_and(|text| !text.trim().is_empty()),
        }
    }
}

/// Paint KOReader's dog-ear into the top-right corner of a cover picture:
/// filled for a finished book, an outline for one being read or on hold.
fn paint_cover_dogear(cover: &mut GrayImage, status: ReadingStatus) {
    let size = (cover.width.min(cover.height) / 5).max(12) as i32;
    let width = cover.width as i32;
    for y in 0..size {
        for x in (width - size + y)..width {
            let edge = x == width - size + y || y == 0 || x == width - 1;
            let ink = match status {
                ReadingStatus::Finished => Some(0),
                _ if edge => Some(0),
                ReadingStatus::OnHold if (x + y) % 4 == 0 => Some(0),
                _ => Some(255),
            };
            if let Some(ink) = ink {
                cover.pixels[(y * width + x) as usize] = ink;
            }
        }
    }
}

/// A small filled corner at the cover's bottom right: the book has a description.
fn paint_cover_description_mark(cover: &mut GrayImage) {
    let size = (cover.width.min(cover.height) / 10).max(6) as i32;
    let (width, height) = (cover.width as i32, cover.height as i32);
    for y in (height - size)..height {
        for x in (width - (y - (height - size)) - 1)..width {
            if x >= 0 {
                cover.pixels[(y * width + x) as usize] = 0;
            }
        }
    }
}

fn draw_mosaic_item(
    canvas: &mut Canvas,
    tile: Rect,
    item: &Item,
    cover: Option<GrayImage>,
    marks: MosaicMarks,
) {
    let available = !matches!(item.action, Action::Heading);
    let resume = matches!(item.action, Action::Continue);
    let folder = matches!(item.action, Action::Browse(_));
    let ink = if available {
        control_ink(canvas, tile)
    } else {
        SECONDARY
    };
    let secondary = if ink == PAPER { PAPER } else { SECONDARY };
    if resume && ink != PAPER {
        canvas.card(tile);
    }
    let cover_rect = Rect::new(
        tile.x + (tile.w - COVER_THUMB_WIDTH as i32) / 2,
        tile.y + 10,
        COVER_THUMB_WIDTH as i32,
        COVER_THUMB_HEIGHT as i32,
    );
    let mut title = item.title.as_str();
    let mut detail = item.detail.as_deref().unwrap_or_default();
    let mut resume_format = "";
    if resume {
        if let Some((name, format)) = detail.rsplit_once(" · ") {
            resume_format = format;
            detail = title;
            title = name;
        }
    } else if marks.in_collection {
        detail = detail.strip_prefix("☆ ").unwrap_or(detail);
    }
    if let Some(mut cover) = cover {
        if let Some(status) = marks.status {
            paint_cover_dogear(&mut cover, status);
        }
        if marks.described {
            paint_cover_description_mark(&mut cover);
        }
        canvas.picture(cover_rect, cover);
    } else if folder {
        canvas.icon(
            Rect::new(tile.x + (tile.w - 164) / 2, tile.y + 32, 164, 164),
            FOLDER,
            ink,
        );
    } else {
        // A plain book spine and format make uncovered books recognizable
        // even when their names are too long for the title underneath.
        let rect = cover_rect.inset(4);
        for edge in [
            Rect::new(rect.x, rect.y, rect.w, 3),
            Rect::new(rect.x, rect.bottom() - 3, rect.w, 3),
            Rect::new(rect.x, rect.y, 3, rect.h),
            Rect::new(rect.x + 14, rect.y, 2, rect.h),
            Rect::new(rect.right() - 3, rect.y, 3, rect.h),
        ] {
            canvas.fill(edge, ink);
        }
        let icon = item
            .leading_icon
            .unwrap_or(if resume { bar_icons::BOOK } else { FILE });
        canvas.icon(Rect::new(rect.x + 40, rect.y + 32, 66, 66), icon, ink);
        let format = match &item.action {
            Action::Open(book) => file_type(&book.path),
            Action::Continue => resume_format.to_owned(),
            _ => detail.split(" · ").next().unwrap_or_default().to_owned(),
        };
        if !resume
            && let Some((prefix, rest)) = detail.split_once(" · ")
            && prefix == format
        {
            detail = rest;
        }
        let size = caption_size(canvas, &format, rect.w - 26);
        canvas.text(
            Rect::new(rect.x + 18, rect.y + 112, rect.w - 22, 46),
            &format,
            TextStyle::new(size).bold().center().ink(ink),
        );
    }
    if let (Some(percent), Some(status)) = (marks.percent, marks.status) {
        let bar = Rect::new(cover_rect.x, cover_rect.bottom() + 1, cover_rect.w, 5);
        let fill = if status == ReadingStatus::OnHold {
            secondary
        } else {
            ink
        };
        draw_progress(canvas, bar, percent, fill, false);
    }
    let title = if marks.in_collection {
        format!("☆ {title}")
    } else {
        title.to_owned()
    };
    let title_y = cover_rect.bottom() + 7;
    let width = tile.w - 16;
    let title_rect = Rect::new(tile.x + 8, title_y, width, 79);
    let style = TextStyle::new(30)
        .bold()
        .center()
        .ink(ink)
        .break_long_words();
    let lines = canvas
        .text_pages(title_rect, &title, style)
        .len()
        .clamp(1, 2);
    let detail_y = title_y + if lines == 1 { 45 } else { 79 };
    canvas.text(title_rect, &title, style.lines(lines));
    canvas.text(
        Rect::new(tile.x + 8, detail_y, width, 42),
        detail,
        CAPTION.center().ink(secondary),
    );
}

#[cfg(test)]
mod tests {
    use super::super::{HEIGHT, WIDTH};
    use super::*;
    use crate::app::tests::{Fixture, capture_test_screen, tap_reading_control};
    use crate::library::{CollectionSort, FolderReading, ReadingStatus};
    use primitive_app::{App, Lifecycle};
    use std::fs;

    fn tap(rect: Rect) -> Input {
        Input::Tap((rect.x + rect.w / 2) as f32, (rect.y + rect.h / 2) as f32)
    }

    fn app(fixture: &Fixture) -> Reader {
        Reader::open(
            &fixture.root,
            &fixture.state,
            vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")],
        )
        .unwrap()
    }

    fn visible_file(app: &Reader, path: &Path) -> bool {
        let layout = app.navigation_layout();
        let rows = file_rows(layout);
        app.library_items()
            .skip(app.browser.page(layout) * rows)
            .take(rows)
            .any(|item| match item.action {
                Action::Open(book) => book.library_path() == path,
                Action::Browse(folder) => folder == path,
                _ => false,
            })
    }

    #[test]
    fn library_layout_persists_each_choice_and_resets_the_item_anchor() {
        let fixture = Fixture::new();
        fs::write(fixture.root.join("one.txt"), "first book").unwrap();
        fs::write(fixture.root.join("two.txt"), "second book").unwrap();
        let mut reader = app(&fixture);
        assert_eq!(reader.controls.library_layout, LibraryLayout::Details);
        reader.browser.first_item = 1;

        let action = reader
            .library_layout_items()
            .into_iter()
            .find(|item| item.title == "Cover mosaic")
            .unwrap()
            .action;
        reader.activate(action).unwrap();

        assert_eq!(reader.controls.library_layout, LibraryLayout::CoverMosaic);
        assert_eq!(reader.browser.first_item, 0);
        assert_eq!(
            library_page_size(
                reader.navigation_layout(),
                reader.controls.library_layout,
                false,
                MOSAIC_COLUMNS
            ),
            mosaic_rows(reader.navigation_layout()) * MOSAIC_COLUMNS
        );
        assert_eq!(
            app(&fixture).controls.library_layout,
            LibraryLayout::CoverMosaic
        );

        reader.browser.first_item = 2;
        let details = reader
            .library_layout_items()
            .into_iter()
            .find(|item| item.title == "Details")
            .unwrap()
            .action;
        reader.activate(details).unwrap();
        assert_eq!(reader.controls.library_layout, LibraryLayout::Details);
        assert_eq!(reader.browser.first_item, 0);
        assert_eq!(
            app(&fixture).controls.library_layout,
            LibraryLayout::Details
        );
    }

    #[test]
    fn library_home_resumes_a_book_and_keeps_browsing_context() {
        let fixture = Fixture::new();
        let documents = fixture.root.join("Documents");
        fs::create_dir_all(documents.join("Reading list")).unwrap();
        fs::create_dir_all(documents.join("Reference")).unwrap();
        for (source, destination) in [
            ("field-notes-epub3.epub", "Field Notes.epub"),
            ("beacon-atlas.djvu", "Beacon Atlas.djvu"),
            ("harbor-signals.cbz", "Harbor Signals.cbz"),
            ("harbor-survey.fb3", "Harbor Survey.fb3"),
            ("gray-background-scan.pdf", "Soundings.pdf"),
            ("gif-signals.epub", "Reference/Signals.epub"),
        ] {
            fs::copy(crate::test_fixture(source), documents.join(destination)).unwrap();
        }
        let fonts = vec![
            crate::test_fixture("fonts/NotoSans-Regular.ttf"),
            crate::test_fixture("fonts/NotoSans-Bold.ttf"),
        ];
        let mut reader = Reader::open(&documents, &fixture.state, fonts).unwrap();
        reader.open_path(Path::new("Field Notes.epub")).unwrap();
        let book = reader.open_book_id().unwrap();
        reader.input(Input::PageForward);
        reader.save().unwrap();
        reader.close_book_to_library();
        reader.refresh_browser().unwrap();
        assert!(matches!(
            reader.library_items().next().unwrap().action,
            Action::Continue
        ));
        let layout = reader.navigation_layout();
        let resume = file_row(layout, 0);
        assert_rect_feedback(&reader, resume);
        capture_test_screen(&reader, &reader.fonts, "READER_LIBRARY_HOME", false);
        capture_test_screen(&reader, &reader.fonts, "READER_LIBRARY_HOME_DARK", true);

        reader.controls.library_layout = LibraryLayout::CoverMosaic;
        let tile = mosaic_tile(layout, 0, reader.mosaic_columns(layout));
        assert_rect_feedback(&reader, tile);
        capture_test_screen(&reader, &reader.fonts, "READER_LIBRARY_COVERS", false);

        reader.controls.library_layout = LibraryLayout::Details;
        let slot = reader
            .library_items()
            .position(|item| item.title == "Reading list")
            .unwrap();
        assert_eq!(reader.input(tap(file_row(layout, slot))), Change::Partial);
        assert_eq!(
            reader.library_heading(),
            ("Reading list".into(), "Documents".into())
        );
        assert_eq!(reader.library_item_count(), 0);
        assert_rect_feedback(&reader, UP);
        capture_test_screen(&reader, &reader.fonts, "READER_LIBRARY_EMPTY", false);
        assert_eq!(reader.input(tap(UP)), Change::Partial);
        reader.input(tap(resume));
        assert_eq!(reader.open_book_id(), Some(book));
    }

    #[test]
    fn book_details_has_an_explicit_target_separate_from_opening_the_book() {
        let fixture = Fixture::new();
        let mut reader = app(&fixture);
        let layout = reader.navigation_layout();
        let (slot, item) = reader.library_items().enumerate()
            .find(|(_, item)| matches!(&item.action, Action::Open(book) if book.path == Path::new("Field Notes.epub")))
            .unwrap();
        let row = file_row(layout, slot);
        let details = reader
            .library_details_button(layout, row, &item.action)
            .unwrap();
        assert!(details.w >= 100 && details.h >= 100);
        assert_eq!(details.right(), row.right());
        assert_rect_feedback(&reader, details);
        assert_eq!(reader.input(tap(details)), Change::Partial);
        assert_eq!(reader.screen, Screen::BookDetails);
        assert_eq!(
            reader.book_details.as_ref().unwrap().entry.path,
            Path::new("Field Notes.epub")
        );
        let items = reader.items();
        let cover = items
            .iter()
            .position(|item| matches!(item.action, Action::ChooseBookCover))
            .unwrap();
        assert!(
            items[..cover]
                .iter()
                .any(|item| matches!(item.action, Action::Favorite(_)))
        );
        assert!(
            items[..cover]
                .iter()
                .any(|item| matches!(item.action, Action::SetStatus(_)))
        );
        capture_test_screen(&reader, &reader.fonts, "READER_BOOK_ACTIONS", false);
        reader.show(Screen::Library);
        assert_eq!(reader.input(tap(row)), Change::Partial);
        assert_eq!(reader.screen, Screen::Book);
    }

    #[test]
    fn library_navigation_mirrors_and_keeps_the_parent_separate_from_the_tools() {
        for base in [NavigationLayout::PORTRAIT, NavigationLayout::LANDSCAPE] {
            let rtl = NavigationLayout {
                rtl_chrome: true,
                ..base
            };
            let parent = rtl.chrome_horizontal(UP);
            for ((_, screen, target, _), (_, mirrored, hit, _)) in
                toolbar_controls(base).zip(toolbar_controls(rtl))
            {
                assert_eq!(screen, mirrored);
                assert_eq!(rtl.chrome_horizontal(target), hit);
                assert!(hit.w >= 100 && hit.h >= 100);
                assert!(parent.bottom() <= hit.y);
                assert!(hit.bottom() < LIBRARY_LIST_Y);
            }
            let (previous, next, counter) = library_pager(rtl);
            assert!(previous.x > counter.right() && next.right() < counter.x);
            assert!(file_row(rtl, file_rows(rtl) - 1).bottom() < counter.y);
        }
    }

    #[test]
    fn direct_book_lists_return_to_the_same_page_in_documents() {
        let fixture = Fixture::new();
        let shelf = fixture.root.join("Shelf");
        fs::create_dir_all(&shelf).unwrap();
        for n in 0..15 {
            fs::write(shelf.join(format!("Essay {n}.txt")), "An essay.").unwrap();
        }
        let mut reader = app(&fixture);
        reader.browse_to(PathBuf::from("Shelf")).unwrap();
        assert_eq!(reader.input(Input::PageForward), Change::Partial);
        let first = reader.browser.first_item;
        assert!(first > 0);
        for (tool, list) in [
            (LibraryTool::Recent, BookList::Recent),
            (LibraryTool::Favorites, BookList::Favorites),
        ] {
            let button = toolbar_target(tool);
            assert_rect_feedback(&reader, button);
            assert_eq!(reader.input(tap(button)), Change::Partial);
            assert_eq!(reader.screen, Screen::BookList);
            assert!(reader.book_list.as_ref() == Some(&list));
            let back = tap(reader.list_navigation().back());
            assert_eq!(reader.input(back), Change::Partial);
            assert_eq!(reader.screen, Screen::Library);
            assert_eq!(reader.browser.directory, Path::new("Shelf"));
            assert_eq!(reader.browser.first_item, first);
        }
    }

    #[test]
    fn library_groups_return_to_their_original_menu_page() {
        let fixture = Fixture::new();
        let mut reader = app(&fixture);
        for name in ["Essays", "Reference", "Travel"] {
            reader.library.create_collection(name).unwrap();
        }
        assert_eq!(
            reader.input(tap(tool_button(Screen::OrganizeLibrary))),
            Change::Partial
        );
        assert_eq!(reader.screen, Screen::OrganizeLibrary);
        capture_test_screen(&reader, &reader.fonts, "READER_LIBRARY_ACTIONS", false);
        let back = tap(reader.list_navigation().back());
        for target in [Screen::ReadingData, Screen::BookList] {
            let index = reader
                .items()
                .iter()
                .position(|item| match target {
                    Screen::ReadingData => matches!(item.action, Action::Show(Screen::ReadingData)),
                    _ => matches!(
                        item.action,
                        Action::ListBooks(BookList::Status(ReadingStatus::Unread))
                    ),
                })
                .unwrap();
            let rows = reader.list_geometry().rows;
            let page = index / rows;
            if target == Screen::BookList {
                assert!(page > 0);
            }
            for _ in 0..page {
                assert_eq!(reader.input(Input::PageForward), Change::Partial);
            }
            let row = reader.list_geometry().row(index % rows);
            assert_eq!(reader.input(tap(row)), Change::Partial);
            assert_eq!(reader.screen, target);
            assert_eq!(reader.input(back), Change::Partial);
            assert_eq!(reader.screen, Screen::OrganizeLibrary);
            assert_eq!(reader.list_page, page);
        }
        assert_eq!(reader.input(back), Change::Partial);
        assert_eq!(reader.screen, Screen::Library);
    }

    #[test]
    fn library_toolbar_opens_layout_picker_and_marks_the_saved_choice() {
        let fixture = Fixture::new();
        let mut reader = app(&fixture);
        let view = tool_button(Screen::LibraryLayout);
        assert_eq!(reader.library_input(tap(view)), Change::Partial);
        assert_eq!(reader.screen, Screen::LibraryLayout);
        assert!(reader.library_layout_items().iter().any(|item| {
            item.title == "Details"
                && item
                    .detail
                    .as_deref()
                    .is_some_and(|detail| detail.contains("Selected"))
        }));
    }

    #[test]
    fn mosaic_tiles_stay_inside_the_reading_area_in_both_orientations() {
        for layout in [NavigationLayout::PORTRAIT, NavigationLayout::LANDSCAPE] {
            let count = mosaic_rows(layout) * MOSAIC_COLUMNS;
            for slot in 0..count {
                let tile = mosaic_tile(layout, slot, MOSAIC_COLUMNS);
                assert!(tile.x >= LIST_X);
                assert!(tile.right() <= layout.width - LIST_X);
                assert!(tile.y >= LIBRARY_LIST_Y);
                assert!(tile.bottom() <= layout.previous().y - 16);
            }
        }
    }

    #[test]
    fn default_library_sort_shows_reading_progress_and_status() {
        let language = super::super::interface_language::InterfaceLanguage::default();
        let entry = |progress| BrowseEntry {
            path: PathBuf::from("sample.epub"),
            name: "sample.epub".into(),
            kind: BrowseKind::Folder,
            reading: FolderReading {
                last_read: Some(0),
                progress,
                pages_read: Some(12),
                page_total: Some(100),
                reflow_pages: None,
                modified: None,
                percent: None,
            },
        };

        assert_eq!(
            reading_detail(
                &entry(FolderProgress::Started(Some(42))),
                FolderSort::NaturalName,
                language,
            ),
            Some("12 / 100 pages read · 42% · In progress".into())
        );
        assert_eq!(
            reading_detail(
                &entry(FolderProgress::OnHold),
                FolderSort::NaturalName,
                language,
            ),
            Some("12 / 100 pages read · On hold".into())
        );
    }

    #[test]
    fn library_details_leave_out_page_counts_when_no_exact_total_exists() {
        let language = super::super::interface_language::InterfaceLanguage::default();
        let entry = BrowseEntry {
            path: PathBuf::from("reflow.epub"),
            name: "reflow.epub".into(),
            kind: BrowseKind::Folder,
            reading: FolderReading {
                progress: FolderProgress::Started(Some(31)),
                ..FolderReading::default()
            },
        };

        assert_eq!(
            reading_detail(&entry, FolderSort::NaturalName, language),
            Some("31% · In progress".into())
        );
    }

    #[test]
    fn library_details_show_a_reflow_books_saved_page_total() {
        // KOReader's detailed list shows "31 % of 310 pages" for a book whose
        // page count is in its sidecar; Reader shows the saved total beside
        // its progress.
        let language = super::super::interface_language::InterfaceLanguage::default();
        let entry = BrowseEntry {
            path: PathBuf::from("reflow.epub"),
            name: "reflow.epub".into(),
            kind: BrowseKind::Folder,
            reading: FolderReading {
                last_read: Some(0),
                progress: FolderProgress::Started(Some(31)),
                reflow_pages: Some(310),
                ..FolderReading::default()
            },
        };
        assert_eq!(
            reading_detail(&entry, FolderSort::NaturalName, language),
            Some("310 pages · 31% · In progress".into())
        );
    }

    fn assert_button_feedback(reader: &Reader, label: &str) {
        assert_rect_feedback(
            reader,
            reader.visible_setting(label).expect("Library row visible"),
        );
    }

    fn assert_rect_feedback(reader: &Reader, rect: Rect) {
        let paths: Vec<_> = reader
            .fonts
            .iter()
            .map(|font| font.display().to_string())
            .collect();
        let mut canvas = Canvas::new(WIDTH, HEIGHT, &paths).unwrap();
        let normal = primitive_app::frame(reader, &mut canvas, false);
        let pressed = Lifecycle::default()
            .press_feedback(reader, &mut canvas, tap(rect), false)
            .unwrap();
        assert!(normal != pressed);
        assert!(
            normal
                .iter()
                .zip(&pressed)
                .enumerate()
                .all(|(index, (a, b))| {
                    a == b
                        || rect.contains(
                            (index % WIDTH as usize) as f32,
                            (index / WIDTH as usize) as f32,
                        )
                })
        );
    }

    fn library_titles(reader: &Reader) -> Vec<String> {
        reader.library_items().map(|row| row.title).collect()
    }

    #[test]
    fn archive_picker_navigates_nested_documents_and_opens_selected_member() {
        use zip::write::SimpleFileOptions;

        let fixture = Fixture::new();
        let archive_path = fixture.root.join("Reading.zip");
        let mut archive = zip::ZipWriter::new(fs::File::create(&archive_path).unwrap());
        for (name, text) in [
            ("Books/Series/Field Notes.txt", "A note from the coast."),
            ("Books/Series/Appendix.txt", "A short appendix."),
            ("Books/Loose.txt", "A separate note."),
        ] {
            archive
                .start_file(name, SimpleFileOptions::default())
                .unwrap();
            std::io::Write::write_all(&mut archive, text.as_bytes()).unwrap();
        }
        archive.finish().unwrap();
        let original_archive = fs::read(&archive_path).unwrap();

        let mut reader = app(&fixture);
        reader.open_path(Path::new("Reading.zip")).unwrap();
        assert_eq!(library_titles(&reader), ["Books"]);

        let books = reader
            .library_items()
            .find(|item| item.title == "Books")
            .unwrap();
        reader.activate(books.action).unwrap();
        assert_eq!(library_titles(&reader), ["Series", "Loose.txt"]);

        let series = reader
            .library_items()
            .find(|item| item.title == "Series")
            .unwrap();
        reader.activate(series.action).unwrap();
        assert_eq!(library_titles(&reader), ["Appendix.txt", "Field Notes.txt"]);
        let series_directory = reader.browser.directory.clone();
        let books_directory = series_directory.parent().unwrap().to_owned();
        reader.browse_to(books_directory.clone()).unwrap();
        assert_eq!(library_titles(&reader), ["Series", "Loose.txt"]);
        let series = reader
            .library_items()
            .find(|item| item.title == "Series")
            .unwrap();
        reader.activate(series.action).unwrap();
        assert_eq!(reader.browser.directory, series_directory);

        let field_notes = reader
            .library_items()
            .find(|item| item.title == "Field Notes.txt")
            .unwrap();
        assert!(
            field_notes
                .detail
                .as_deref()
                .is_some_and(|detail| detail.starts_with("TXT · "))
        );
        let Action::Open(book) = field_notes.action else {
            panic!("a supported archive member should open as a document")
        };
        reader.open_book_now(book).unwrap();
        assert!(reader.current_document().is_some());
        assert!(reader.archive_contents.is_none());
        assert_eq!(fs::read(&archive_path).unwrap(), original_archive);
    }

    #[test]
    fn archive_picker_opens_pml_member_with_the_bounded_text_reader() {
        use zip::write::SimpleFileOptions;

        let fixture = Fixture::new();
        let archive_path = fixture.root.join("Reading.zip");
        let pml = (0..11)
            .map(|index| format!(r"\bPML passage {index}\b"))
            .collect::<Vec<_>>()
            .join("\n");
        let mut archive = zip::ZipWriter::new(fs::File::create(&archive_path).unwrap());
        archive
            .start_file("Reading/Legacy.pml", SimpleFileOptions::default())
            .unwrap();
        std::io::Write::write_all(&mut archive, pml.as_bytes()).unwrap();
        archive
            .start_file("Reading/Notes.txt", SimpleFileOptions::default())
            .unwrap();
        std::io::Write::write_all(&mut archive, b"A plain companion document.").unwrap();
        archive.finish().unwrap();
        let original_archive = fs::read(&archive_path).unwrap();

        let mut reader = app(&fixture);
        reader.open_path(Path::new("Reading.zip")).unwrap();
        let folder = reader
            .library_items()
            .find(|item| item.title == "Reading")
            .unwrap();
        reader.activate(folder.action).unwrap();
        let pml = reader
            .library_items()
            .find(|item| item.title == "Legacy.pml")
            .unwrap();
        assert!(
            pml.detail
                .as_deref()
                .is_some_and(|detail| detail.starts_with("PML · "))
        );
        let Action::Open(book) = pml.action else {
            panic!("a PML archive member should open as a Reader document")
        };
        reader.open_book_now(book).unwrap();
        assert!(reader.current_document().is_some());
        assert_eq!(fs::read(&archive_path).unwrap(), original_archive);
    }

    #[test]
    fn archive_picker_opens_nested_epub_and_pdf_without_modifying_the_archive() {
        use zip::write::SimpleFileOptions;

        let fixture = Fixture::new();
        let archive_path = fixture.root.join("Reading.zip");
        let mut archive = zip::ZipWriter::new(fs::File::create(&archive_path).unwrap());
        archive
            .start_file("Books/Field Notes.epub", SimpleFileOptions::default())
            .unwrap();
        std::io::Write::write_all(
            &mut archive,
            include_bytes!("../../tests/fixtures/field-notes-epub2.epub"),
        )
        .unwrap();
        archive
            .start_file("Books/Scan.pdf", SimpleFileOptions::default())
            .unwrap();
        std::io::Write::write_all(
            &mut archive,
            include_bytes!("../../tests/fixtures/scan-reflow/raster.pdf"),
        )
        .unwrap();
        archive.finish().unwrap();
        let original_archive = fs::read(&archive_path).unwrap();

        for (name, opens_fixed_document) in [("Field Notes.epub", false), ("Scan.pdf", true)] {
            let mut reader = app(&fixture);
            reader.open_path(Path::new("Reading.zip")).unwrap();
            let books = reader
                .library_items()
                .find(|item| item.title == "Books")
                .unwrap();
            reader.activate(books.action).unwrap();
            let entry = reader
                .library_items()
                .find(|item| item.title == name)
                .unwrap();
            let Action::Open(book) = entry.action else {
                panic!("supported documents inside an archive should be selectable")
            };
            reader.open_book_now(book).unwrap();
            assert!(reader.archive_contents.is_none());
            assert_eq!(reader.fixed.is_some(), opens_fixed_document, "{name}");
            assert_eq!(fs::read(&archive_path).unwrap(), original_archive);
        }
    }

    #[test]
    fn nested_archive_picker_returns_to_parent_and_opens_its_book() {
        use zip::write::SimpleFileOptions;

        let fixture = Fixture::new();
        let nested_zip = {
            let mut bytes = std::io::Cursor::new(Vec::new());
            let mut archive = zip::ZipWriter::new(&mut bytes);
            archive
                .start_file("Inside.epub", SimpleFileOptions::default())
                .unwrap();
            std::io::Write::write_all(
                &mut archive,
                include_bytes!("../../tests/fixtures/field-notes-epub2.epub"),
            )
            .unwrap();
            archive.finish().unwrap();
            bytes.into_inner()
        };
        let archive_path = fixture.root.join("Reading.zip");
        let mut archive = zip::ZipWriter::new(fs::File::create(&archive_path).unwrap());
        archive
            .start_file("Bundles/Inside.zip", SimpleFileOptions::default())
            .unwrap();
        std::io::Write::write_all(&mut archive, &nested_zip).unwrap();
        archive
            .start_file("Outside.txt", SimpleFileOptions::default())
            .unwrap();
        std::io::Write::write_all(&mut archive, b"Outside the nested archive.").unwrap();
        archive.finish().unwrap();
        let original_archive = fs::read(&archive_path).unwrap();

        let mut reader = app(&fixture);
        reader.open_path(Path::new("Reading.zip")).unwrap();
        let nested = reader
            .library_items()
            .find(|item| item.title == "Bundles")
            .unwrap();
        reader.activate(nested.action).unwrap();
        let nested = reader
            .library_items()
            .find(|item| item.title == "Inside.zip")
            .unwrap();
        let Action::Open(nested_book) = nested.action else {
            panic!("a supported nested ZIP should open as an archive")
        };
        reader.open_book_now(nested_book).unwrap();
        assert_eq!(
            reader
                .library_items()
                .map(|item| item.title)
                .collect::<Vec<_>>(),
            ["Inside.epub"]
        );
        assert!(
            reader
                .archive_contents
                .as_ref()
                .is_some_and(|contents| contents.parent.is_some())
        );

        reader.browse_to(PathBuf::new()).unwrap();
        assert!(
            reader
                .archive_contents
                .as_ref()
                .is_some_and(|contents| contents.source.title == "Reading")
        );
        assert_eq!(library_titles(&reader), ["Inside.zip"]);
        let archive_root = reader.browser.directory.parent().unwrap().to_owned();
        reader.browse_to(archive_root).unwrap();
        assert_eq!(library_titles(&reader), ["Bundles", "Outside.txt"]);

        let nested = reader
            .library_items()
            .find(|item| item.title == "Bundles")
            .unwrap();
        reader.activate(nested.action).unwrap();
        let nested = reader
            .library_items()
            .find(|item| item.title == "Inside.zip")
            .unwrap();
        let Action::Open(nested_book) = nested.action else {
            panic!("a supported nested ZIP should open as an archive")
        };
        reader.open_book_now(nested_book).unwrap();
        let inside = reader
            .library_items()
            .find(|item| item.title == "Inside.epub")
            .unwrap();
        let Action::Open(book) = inside.action else {
            panic!("a readable book inside a nested ZIP should be selectable")
        };
        reader.open_book_now(book).unwrap();
        assert!(reader.current_document().is_some());
        assert!(
            reader
                .archive_contents
                .as_ref()
                .is_some_and(|contents| contents.source.title == "Reading")
        );
        assert_eq!(fs::read(&archive_path).unwrap(), original_archive);
    }

    #[test]
    fn archive_picker_opens_books_through_four_nested_zip_layers() {
        use zip::write::SimpleFileOptions;

        fn zip_with_member(name: &str, contents: &[u8]) -> Vec<u8> {
            let mut bytes = std::io::Cursor::new(Vec::new());
            let mut archive = zip::ZipWriter::new(&mut bytes);
            archive
                .start_file(name, SimpleFileOptions::default())
                .unwrap();
            std::io::Write::write_all(&mut archive, contents).unwrap();
            archive.finish().unwrap();
            bytes.into_inner()
        }

        let fixture = Fixture::new();
        let beyond_limit = zip_with_member(
            "Too deep.epub",
            include_bytes!("../../tests/fixtures/field-notes-epub2.epub"),
        );
        let mut deepest = std::io::Cursor::new(Vec::new());
        let mut archive = zip::ZipWriter::new(&mut deepest);
        archive
            .start_file("Inside.epub", SimpleFileOptions::default())
            .unwrap();
        std::io::Write::write_all(
            &mut archive,
            include_bytes!("../../tests/fixtures/field-notes-epub2.epub"),
        )
        .unwrap();
        archive
            .start_file("Level5.zip", SimpleFileOptions::default())
            .unwrap();
        std::io::Write::write_all(&mut archive, &beyond_limit).unwrap();
        archive.finish().unwrap();
        let mut contents = deepest.into_inner();
        for depth in (1..=MAX_NESTED_ZIP_DEPTH).rev() {
            contents = zip_with_member(&format!("Level{depth}.zip"), &contents);
        }
        let archive_path = fixture.root.join("Reading.zip");
        fs::write(&archive_path, &contents).unwrap();
        let original_archive = fs::read(&archive_path).unwrap();

        let mut reader = app(&fixture);
        reader.open_path(Path::new("Reading.zip")).unwrap();
        for depth in 1..=MAX_NESTED_ZIP_DEPTH {
            let name = format!("Level{depth}.zip");
            let item = reader
                .library_items()
                .find(|item| item.title == name)
                .unwrap_or_else(|| panic!("missing nested archive {name}"));
            let Action::Open(book) = item.action else {
                panic!("a supported nested ZIP should be selectable")
            };
            reader.open_book_now(book).unwrap();
            assert_eq!(reader.archive_contents.as_ref().unwrap().depth, depth);
        }

        let mut active = reader.archive_contents.as_ref();
        while let Some(contents) = active {
            let source = reader.library.absolute_path(&contents.source.path).unwrap();
            assert!(
                source.is_file(),
                "an archive on the active return path was pruned: {}",
                contents.source.title
            );
            active = contents.parent.as_deref();
        }

        assert!(
            reader
                .library_items()
                .any(|item| item.title == "Inside.epub")
        );
        assert!(
            !reader
                .library_items()
                .any(|item| item.title == "Level5.zip")
        );

        let item = reader
            .library_items()
            .find(|item| item.title == "Inside.epub")
            .unwrap();
        let Action::Open(book) = item.action else {
            panic!("a readable book inside nested ZIPs should be selectable")
        };
        reader.open_book_now(book).unwrap();
        assert!(reader.current_document().is_some());
        assert_eq!(fs::read(&archive_path).unwrap(), original_archive);
    }

    #[test]
    fn book_details_can_select_validate_and_preview_a_documents_cover() {
        use image::ImageEncoder;

        let fixture = Fixture::new();
        let mut png = Vec::new();
        image::codecs::png::PngEncoder::new(&mut png)
            .write_image(&[0, 255, 255, 0], 2, 2, image::ExtendedColorType::L8)
            .unwrap();
        let cover_path = fixture.root.join("Custom cover.png");
        fs::write(&cover_path, &png).unwrap();
        let source_before = fs::read(&fixture.book).unwrap();
        let mut reader = app(&fixture);
        let entry = reader
            .library
            .resolve(Path::new("Field Notes.epub"))
            .unwrap();
        let id = reader.library.identify(&entry).unwrap();
        reader.organize_book(entry, Screen::Library).unwrap();

        reader.activate(Action::ChooseBookCover).unwrap();
        assert_eq!(reader.screen, Screen::Library);
        assert!(reader.cover_selection.is_some());
        assert_eq!(
            reader.library_input(tap(SearchBar::new(
                NavigationLayout::PORTRAIT,
                false,
                false
            )
            .field)),
            Change::None
        );
        assert_eq!(reader.screen, Screen::Library);
        reader.refresh_browser().unwrap();
        let image_row = reader
            .book_cover_items()
            .position(|item| matches!(item.action, Action::SetCustomCover(ref path) if path == Path::new("Custom cover.png")))
            .unwrap();
        assert_eq!(
            reader.input(tap(file_row(NavigationLayout::PORTRAIT, image_row))),
            Change::Partial
        );
        assert_eq!(reader.screen, Screen::BookDetails);
        assert_eq!(
            reader.library.custom_cover_path(id),
            Some(Path::new("Custom cover.png"))
        );
        reader.cover_thumbnails.borrow_mut().clear();
        let thumbnail = reader.cover_thumbnail(id).unwrap();
        assert_eq!(
            (thumbnail.width, thumbnail.height),
            (COVER_THUMB_WIDTH, COVER_THUMB_HEIGHT)
        );

        let mut legacy_cache = b"PCOV".to_vec();
        legacy_cache.extend_from_slice(&58u16.to_le_bytes());
        legacy_cache.extend_from_slice(&82u16.to_le_bytes());
        legacy_cache.extend(std::iter::repeat(127).take(58 * 82));
        fs::write(reader.cover_thumbnail_path(id), legacy_cache).unwrap();
        reader.cover_thumbnails.borrow_mut().clear();
        let migrated = reader.cover_thumbnail(id).unwrap();
        assert_eq!(
            (migrated.width, migrated.height),
            (COVER_THUMB_WIDTH, COVER_THUMB_HEIGHT)
        );
        assert_eq!(
            fs::read(reader.cover_thumbnail_path(id)).unwrap().get(..4),
            Some(&COVER_THUMB_MAGIC[..])
        );
        reader.activate(Action::ViewCover).unwrap();
        assert_eq!(reader.screen, Screen::Illustration);
        assert_eq!(fs::read(&cover_path).unwrap(), png);
        assert_eq!(fs::read(&fixture.book).unwrap(), source_before);
    }

    #[test]
    fn cover_thumbnail_cache_rejects_wrong_dimensions_and_trailing_data() {
        let image = GrayImage {
            width: COVER_THUMB_WIDTH,
            height: COVER_THUMB_HEIGHT,
            pixels: vec![127; (COVER_THUMB_WIDTH * COVER_THUMB_HEIGHT) as usize],
        };
        let encoded = encode_cover_thumbnail(&image);
        assert_eq!(decode_cover_thumbnail(&encoded), Some(image));

        let mut wrong_dimensions = encoded.clone();
        wrong_dimensions[4] = 1;
        assert_eq!(decode_cover_thumbnail(&wrong_dimensions), None);

        let mut trailing = encoded;
        trailing.push(0);
        assert_eq!(decode_cover_thumbnail(&trailing), None);
    }

    #[test]
    fn embedded_epub_cover_thumbnail_is_bounded_and_leaves_the_book_unchanged() {
        let path = crate::test_fixture("gif-signals.epub");
        let before = fs::read(&path).unwrap();
        let size = before.len() as u64;

        let CoverThumbnailResult::Ready(Some(thumbnail)) = embedded_cover_thumbnail(&path, size)
        else {
            panic!("expected a readable embedded cover")
        };

        assert_eq!(thumbnail.width, COVER_THUMB_WIDTH);
        assert_eq!(thumbnail.height, COVER_THUMB_HEIGHT);
        assert_eq!(
            thumbnail.pixels.len(),
            (COVER_THUMB_WIDTH * COVER_THUMB_HEIGHT) as usize
        );
        assert_eq!(fs::read(path).unwrap(), before);
    }

    #[test]
    fn embedded_cover_worker_deduplicates_an_active_book() {
        let path = PathBuf::from("library/book.epub");
        let key = EmbeddedCoverKey {
            path: path.clone(),
            size: 128,
        };
        let mut worker = CoverThumbnailWorker::default();
        let (_sender, receiver) = mpsc::sync_channel(1);
        worker.active = Some(EmbeddedCoverJob {
            key: key.clone(),
            path: path.clone(),
            receiver,
            poll_at: Instant::now(),
        });
        worker.request(key.clone(), path.clone());
        worker.request(key, path);

        assert_eq!(worker.queued.len(), 0);
        assert!(worker.active.is_some());
    }

    #[test]
    fn embedded_cover_worker_does_not_retry_a_failed_cover_until_its_key_changes() {
        let key = EmbeddedCoverKey {
            path: PathBuf::from("library/book.epub"),
            size: 128,
        };
        let mut worker = CoverThumbnailWorker::default();
        worker.failed.push_back(key.clone());

        worker.request(key, PathBuf::from("library/book.epub"));

        assert!(worker.queued.is_empty());
        assert!(worker.active.is_none());
    }

    fn tool_button(screen: Screen) -> Rect {
        toolbar_target(LibraryTool::Show(screen))
    }

    fn toolbar_target(tool: LibraryTool) -> Rect {
        toolbar_controls(NavigationLayout::PORTRAIT)
            .find(|(_, target, _, _)| *target == tool)
            .unwrap()
            .2
    }

    fn open_sort(reader: &mut Reader) {
        if reader.library_query.is_empty() {
            assert_eq!(
                reader.input(tap(tool_button(Screen::LibraryLayout))),
                Change::Partial
            );
        } else {
            let options = SearchBar::new(reader.navigation_layout(), true, false).options;
            assert_eq!(reader.input(tap(options)), Change::Partial);
            let slot = reader
                .items()
                .iter()
                .position(|item| matches!(item.action, Action::Show(Screen::LibraryLayout)))
                .unwrap();
            assert_eq!(
                reader.input(tap(reader.list_geometry().row(slot))),
                Change::Partial
            );
        }
        assert_eq!(reader.screen, Screen::LibraryLayout);
        assert_eq!(reader.items()[0].title, "Sort");
        assert_eq!(
            reader.input(tap(reader.list_geometry().row(0))),
            Change::Partial
        );
        assert_eq!(reader.screen, Screen::FolderOrder);
    }

    fn close_sort(reader: &mut Reader) {
        let back = tap(reader.list_navigation().back());
        assert_eq!(reader.input(back), Change::Partial);
        assert_eq!(reader.screen, Screen::LibraryLayout);
        assert_eq!(reader.input(back), Change::Partial);
        assert_eq!(reader.screen, Screen::Library);
    }

    #[test]
    fn document_browser_keeps_the_same_file_visible_through_negotiated_rotation() {
        use crate::session::ReadingViewport;
        use primitive_app::viewport::{LogicalTurn, Viewport, ViewportDecision, ViewportRequest};
        use primitive_ui::Key;

        let fixture = Fixture::new();
        let folder = fixture.root.join("Field library");
        fs::create_dir(&folder).unwrap();
        fs::create_dir(folder.join("Reference")).unwrap();
        for i in 1..=19 {
            fs::write(
                folder.join(format!("Survey {i:02}.txt")),
                "Keep a record of the tides.",
            )
            .unwrap();
        }
        let fonts = vec![
            crate::test_fixture("fonts/NotoSans-Regular.ttf"),
            crate::test_fixture("fonts/NotoSans-Bold.ttf"),
        ];
        let mut reader = Reader::open(&fixture.root, &fixture.state, fonts).unwrap();
        reader.browse_to(PathBuf::from("Field library")).unwrap();
        let portrait = NavigationLayout::PORTRAIT;
        assert_eq!(file_rows(portrait), 10);
        assert_eq!(reader.input(Input::PageForward), Change::Partial);
        let retained = Path::new("Field library/Survey 10.txt");
        assert!(visible_file(&reader, retained));

        reader.controls.sticky_orientation = Some(super::super::ReadingOrientation::LandscapeRight);
        let candidate = Viewport {
            generation: 1,
            turn: LogicalTurn::Clockwise,
            logical_size: (1680, 1264),
        };
        assert_eq!(
            reader.viewport_request(),
            Some(ViewportRequest::Fixed(candidate.turn))
        );
        let font_paths: Vec<_> = reader
            .fonts
            .iter()
            .map(|p| p.display().to_string())
            .collect();
        let mut canvas = Canvas::new_viewport(1680, 1264, 1264, &font_paths).unwrap();
        reader.stage_viewport(candidate).unwrap();
        canvas.begin();
        reader.draw_staged_viewport(&mut canvas).unwrap();
        let staged = canvas.finish(false);
        assert_eq!(reader.reading_viewport(), ReadingViewport::PORTRAIT);
        reader.finish_viewport(candidate, ViewportDecision::Abort);
        assert_eq!(reader.reading_viewport(), ReadingViewport::PORTRAIT);
        assert!(visible_file(&reader, retained));

        reader.stage_viewport(candidate).unwrap();
        canvas.begin();
        reader.draw_staged_viewport(&mut canvas).unwrap();
        assert_eq!(canvas.finish(false), staged);
        reader.finish_viewport(candidate, ViewportDecision::Commit);
        let landscape = reader.navigation_layout();
        assert_eq!(file_rows(landscape), 7);
        assert_eq!(reader.browser.page(landscape), 1);
        assert!(visible_file(&reader, retained));
        assert_eq!(primitive_app::frame(&reader, &mut canvas, false), staged);
        if let Some(path) = std::env::var_os("READER_LANDSCAPE_DOCUMENTS") {
            primitive_app::write_png(Path::new(&path), 1680, 1264, &staged).unwrap();
        }

        assert!(landscape.next().x > WIDTH as i32);
        assert_eq!(reader.input(tap(landscape.next())), Change::Partial);
        assert!(!visible_file(&reader, retained));
        assert_eq!(reader.input(Input::PageBack), Change::Partial);
        assert!(visible_file(&reader, retained));
        let find = SearchBar::new(landscape, false, false).field;
        assert_eq!(reader.input(tap(find)), Change::Partial);
        assert_eq!(
            reader.viewport_request(),
            Some(ViewportRequest::Fixed(candidate.turn))
        );
        reader.editor.text = "Survey 19".chars().collect();
        reader.editor.caret = reader.editor.text.len();
        let (_, go) = landscape
            .keyboard()
            .keyboard_keys_with(reader.editor.layer, "Find")
            .into_iter()
            .find(|(key, _)| key.key == Key::Go)
            .unwrap();
        assert!(go.x + go.w / 2 > WIDTH as i32);
        if let Some(path) = std::env::var_os("READER_LANDSCAPE_DOCUMENT_FIND") {
            let frame = primitive_app::frame(&reader, &mut canvas, false);
            primitive_app::write_png(Path::new(&path), 1680, 1264, &frame).unwrap();
        }
        assert_eq!(reader.input(tap(go)), Change::Partial);
        assert_eq!(reader.screen, Screen::Library);
        assert_eq!(library_titles(&reader), ["Survey 19"]);
        let clear = reader.up_action().unwrap();
        assert_eq!(clear.1, "Clear");
        let clear = SearchBar::new(landscape, true, false).clear.unwrap();
        assert_eq!(reader.input(tap(clear)), Change::Partial);
        assert!(visible_file(&reader, Path::new("Field library/Reference")));

        let portrait_candidate = Viewport {
            generation: 2,
            turn: LogicalTurn::Upright,
            logical_size: (WIDTH, HEIGHT),
        };
        reader.stage_viewport(portrait_candidate).unwrap();
        reader.finish_viewport(portrait_candidate, ViewportDecision::Commit);
        assert_eq!(reader.reading_viewport(), ReadingViewport::PORTRAIT);
        assert_eq!(reader.browser.page(portrait), 0);
        assert!(visible_file(&reader, Path::new("Field library/Reference")));
    }

    #[test]
    fn folder_order_picker_keeps_query_pages_and_restores_the_saved_choice() {
        use primitive_ui::{Key, Layout};

        let fixture = Fixture::new();
        // Legacy profiles get natural ordering even when an older option is saved.
        fs::write(
            fixture.root.join("reading-controls.json"),
            r#"{"footnote_popups":false}"#,
        )
        .unwrap();
        let folder = fixture.root.join("Reading list");
        fs::create_dir(&folder).unwrap();
        for name in ["Set 2", "Set 10"] {
            fs::create_dir(folder.join(name)).unwrap();
        }
        for volume in 1..=12 {
            fs::write(
                folder.join(format!("Volume {volume}.txt")),
                format!("A field account from volume {volume}."),
            )
            .unwrap();
        }
        fs::copy(
            crate::test_fixture("pdf-password/plain.pdf"),
            folder.join("Atlas.pdf"),
        )
        .unwrap();
        let mut reader = app(&fixture);
        assert_eq!(reader.controls.folder_order, FolderOrder::default());
        assert!(!reader.controls.footnote_popups);
        reader.browse_to(PathBuf::from("Reading list")).unwrap();
        assert_eq!(
            &library_titles(&reader)[..3],
            ["Set 2", "Set 10", "Atlas.pdf"]
        );
        assert!(visible_file(
            &reader,
            Path::new("Reading list/Volume 2.txt")
        ));
        assert!(!visible_file(
            &reader,
            Path::new("Reading list/Volume 10.txt")
        ));
        assert_eq!(reader.input(Input::PageForward), Change::Partial);
        assert!(visible_file(
            &reader,
            Path::new("Reading list/Volume 10.txt")
        ));
        assert_eq!(reader.input(Input::PageBack), Change::Partial);

        assert_rect_feedback(&reader, tool_button(Screen::LibraryLayout));
        open_sort(&mut reader);
        assert_eq!(reader.screen, Screen::FolderOrder);
        let file_name = reader.list_geometry().row(1);
        assert_rect_feedback(&reader, file_name);
        assert_eq!(reader.input(tap(file_name)), Change::Partial);
        capture_test_screen(&reader, &reader.fonts, "READER_FOLDER_ORDER_MENU", false);
        close_sort(&mut reader);
        assert_eq!(
            &library_titles(&reader)[..3],
            ["Set 10", "Set 2", "Atlas.pdf"]
        );
        assert!(visible_file(
            &reader,
            Path::new("Reading list/Volume 10.txt")
        ));
        capture_test_screen(&reader, &reader.fonts, "READER_FOLDER_ORDER_PICKER", false);
        assert_eq!(reader.input(Input::PageForward), Change::Partial);
        assert!(visible_file(
            &reader,
            Path::new("Reading list/Volume 9.txt")
        ));
        assert!(!visible_file(
            &reader,
            Path::new("Reading list/Volume 10.txt")
        ));
        assert_eq!(reader.input(Input::PageBack), Change::Partial);
        assert!(visible_file(
            &reader,
            Path::new("Reading list/Volume 10.txt")
        ));

        // Search follows changed folder ordering and keeps the current page.
        assert_eq!(
            reader.input(tap(SearchBar::new(
                NavigationLayout::PORTRAIT,
                false,
                false
            )
            .field)),
            Change::Partial
        );
        reader.editor.text = "Volume".chars().collect();
        reader.editor.caret = reader.editor.text.len();
        let (_, go) = Layout::new(WIDTH, HEIGHT, 4, 5)
            .keyboard_keys_with(reader.editor.layer, "Find")
            .into_iter()
            .find(|(key, _)| key.key == Key::Go)
            .unwrap();
        assert_eq!(reader.input(tap(go)), Change::Partial);
        let search = library_titles(&reader);
        assert_eq!(search.len(), 12);
        assert_eq!(reader.input(Input::PageForward), Change::Partial);
        open_sort(&mut reader);
        assert_eq!(
            reader.input(tap(reader.list_geometry().row(5))),
            Change::Partial
        );
        close_sort(&mut reader);
        assert_eq!(reader.browser.page(reader.navigation_layout()), 1);
        assert_eq!(
            library_titles(&reader),
            search.into_iter().rev().collect::<Vec<_>>()
        );
        assert_eq!(reader.input(Input::PageBack), Change::Partial);
        assert_eq!(reader.input(Input::PageBack), Change::Partial);
        let reversed = library_titles(&reader);
        assert_eq!(&reversed[..3], ["Set 2", "Set 10", "Volume 9.txt"]);
        assert_eq!(reader.browser.directory, Path::new("Reading list"));

        let mut reopened = app(&fixture);
        assert_eq!(reopened.controls.folder_order, reader.controls.folder_order);
        assert!(reopened.controls.folder_order.reverse);
        assert!(!reopened.controls.footnote_popups);
        reopened.browse_to(PathBuf::from("Reading list")).unwrap();
        assert_eq!(library_titles(&reopened), reversed);
    }

    #[test]
    fn folder_order_write_failure_keeps_the_current_picker_and_saved_choice() {
        let fixture = Fixture::new();
        let mut reader = app(&fixture);
        let before = library_titles(&reader);
        fs::create_dir(&reader.controls_path).unwrap();
        let order = FolderOrder {
            sort: FolderSort::FileType,
            reverse: true,
            ..Default::default()
        };
        assert!(reader.set_folder_order(order).is_err());
        assert_eq!(reader.controls.folder_order, FolderOrder::default());
        assert_eq!(library_titles(&reader), before);
        assert_eq!(app(&fixture).controls.folder_order, FolderOrder::default());
    }

    #[test]
    fn folder_order_uses_saved_reading_history_and_progress_without_touching_books() {
        let fixture = Fixture::new();
        let shelf = Path::new("Field library");
        let folder = fixture.root.join(shelf);
        fs::create_dir(&folder).unwrap();
        for name in ["Archives 2", "Archives 10"] {
            fs::create_dir(folder.join(name)).unwrap();
        }
        let publications = [
            ("Coast 10.pdf", 10, Some(4), None),
            ("Coast 2.pdf", 8, Some(3), None),
            ("Harbor survey.pdf", 4, Some(0), None),
            ("Old notebook.pdf", 6, Some(0), None),
            ("Supplement.pdf", 3, Some(1), Some(ReadingStatus::OnHold)),
            (
                "Finished survey.pdf",
                7,
                Some(0),
                Some(ReadingStatus::Finished),
            ),
            ("Last chart.pdf", 5, Some(4), None),
            ("Unopened field guide.pdf", 2, None, None),
            ("Unopened reading list.pdf", 1, None, None),
        ];
        let originals: Vec<_> = publications
            .iter()
            .map(|(name, pages, _, _)| {
                let path = folder.join(name);
                let bytes = crate::fixed_session::tests::striped_pdf_bytes(*pages);
                fs::write(&path, &bytes).unwrap();
                let modified = fs::metadata(&path).unwrap().modified().unwrap();
                (path, bytes, modified)
            })
            .collect();
        let mut reader = app(&fixture);
        for (name, _, page, status) in publications {
            let Some(page) = page else { continue };
            reader.open_path(&folder.join(name)).unwrap();
            reader.follow_fixed(page, None).unwrap();
            let id = reader.open_book_id().unwrap();
            let state = reader.library.state_mut(id).unwrap();
            if let Some(status) = status {
                state.set_status(status);
            }
            if name == "Old notebook.pdf" {
                state.reading_percent = None;
            }
        }
        let unread = reader
            .library
            .resolve(&shelf.join("Unopened reading list.pdf"))
            .unwrap();
        let unread_id = reader.library.identify(&unread).unwrap();
        reader.library.track(&unread, unread_id).favorite = true;
        reader.activate(Action::Show(Screen::Library)).unwrap();
        reader.browse_to(shelf.to_owned()).unwrap();
        let ordinary_order_entry = reader
            .browser
            .listing
            .entries
            .iter()
            .find(|entry| entry.path == shelf.join("Coast 10.pdf"))
            .unwrap();
        assert!(matches!(
            ordinary_order_entry.reading.progress,
            FolderProgress::Started(_)
        ));
        open_sort(&mut reader);
        assert_eq!(
            reader.input(tap(reader.list_geometry().row(3))),
            Change::Partial
        );
        close_sort(&mut reader);
        assert_eq!(
            library_titles(&reader),
            [
                "Archives 2",
                "Archives 10",
                "Last chart.pdf",
                "Finished survey.pdf",
                "Supplement.pdf",
                "Old notebook.pdf",
                "Harbor survey.pdf",
                "Coast 2.pdf",
                "Coast 10.pdf",
                "Unopened field guide.pdf",
                "Unopened reading list.pdf"
            ]
        );
        assert_eq!(reader.input(Input::PageForward), Change::Partial);
        assert!(visible_file(
            &reader,
            &shelf.join("Unopened reading list.pdf")
        ));
        assert_eq!(reader.input(Input::PageBack), Change::Partial);
        reader.open_path(&folder.join("Coast 10.pdf")).unwrap();
        let origin = reader.current_position();
        let previous = Action::OpenFolderFile(FolderDirection::Previous);
        assert!(
            reader
                .activate(previous)
                .unwrap_err()
                .to_string()
                .contains("Last read")
        );
        assert_eq!(reader.current_position(), origin);
        reader.activate(Action::Show(Screen::Library)).unwrap();
        assert_eq!(library_titles(&reader)[2], "Coast 10.pdf");

        reader.library_query = "Coast".into();
        let search = library_titles(&reader);
        assert_eq!(search.len(), 2);
        open_sort(&mut reader);
        assert_eq!(
            reader.input(tap(reader.list_geometry().row(4))),
            Change::Partial
        );
        capture_test_screen(&reader, &reader.fonts, "READER_READING_SORT_MENU", false);
        close_sort(&mut reader);
        assert_eq!(
            library_titles(&reader),
            search.into_iter().rev().collect::<Vec<_>>()
        );
        reader.activate(Action::ClearLibraryFilter).unwrap();
        let expected = [
            "Archives 2",
            "Archives 10",
            "Coast 2.pdf",
            "Coast 10.pdf",
            "Harbor survey.pdf",
            "Old notebook.pdf",
            "Supplement.pdf",
            "Unopened field guide.pdf",
            "Unopened reading list.pdf",
            "Finished survey.pdf",
            "Last chart.pdf",
        ];
        assert_eq!(library_titles(&reader), expected);
        let details: Vec<_> = reader
            .library_items()
            .skip(2)
            .map(|item| item.detail.unwrap())
            .collect();
        assert!(details[0].ends_with("50%"));
        assert!(details[1].ends_with("50%"));
        assert!(details[2].ends_with("25%"));
        assert!(details[3].ends_with("In progress"));
        assert!(details[4].ends_with("On hold"));
        assert!(details[5].ends_with("Unopened"));
        assert!(details[7].ends_with("Finished"));
        assert!(details[8].ends_with("100%"));
        capture_test_screen(&reader, &reader.fonts, "READER_READING_SORT_PICKER", false);

        reader.open_path(&folder.join("Coast 2.pdf")).unwrap();
        let origin = reader.current_position();
        reader
            .activate(Action::OpenFolderFile(FolderDirection::Next))
            .unwrap();
        assert_eq!(
            reader.current_document().unwrap().0.path,
            shelf.join("Coast 10.pdf")
        );
        reader
            .activate(Action::OpenFolderFile(FolderDirection::Previous))
            .unwrap();
        assert_eq!(
            reader.current_document().unwrap().0.path,
            shelf.join("Coast 2.pdf")
        );
        assert_eq!(reader.current_position(), origin);
        reader.save().unwrap();
        let mut reopened = app(&fixture);
        assert_eq!(
            reopened.controls.folder_order.sort,
            FolderSort::ReadingProgress
        );
        reopened.browse_to(shelf.to_owned()).unwrap();
        assert_eq!(library_titles(&reopened), expected);
        open_sort(&mut reopened);
        assert_eq!(
            reopened.input(tap(reopened.list_geometry().row(5))),
            Change::Partial
        );
        assert!(
            reopened.folder_order_items()[4]
                .detail
                .as_deref()
                .unwrap()
                .contains("Finished first")
        );
        close_sort(&mut reopened);
        assert_eq!(
            &library_titles(&reopened)[..3],
            ["Archives 10", "Archives 2", "Last chart.pdf"]
        );
        for (path, bytes, modified) in originals {
            assert_eq!(fs::read(&path).unwrap(), bytes);
            assert_eq!(fs::metadata(path).unwrap().modified().unwrap(), modified);
        }
    }

    #[test]
    fn folder_progress_is_saved_for_reflow_without_reopening_the_title_from_the_picker() {
        let fixture = Fixture::new();
        let mut reader = app(&fixture);
        reader.open_path(&fixture.book).unwrap();
        let id = reader.open_book_id().unwrap();
        let opening = reader.library.state(id).unwrap().reading_percent.unwrap();
        let reading = &reader.active.as_ref().unwrap().reading;
        let last = reading.probe.chapter_count() - 1;
        reader.follow_reflow_page(last, 0).unwrap();
        let reading = &reader.active.as_ref().unwrap().reading;
        reader
            .follow_reflow_page(last, reading.probe.page_count() - 1)
            .unwrap();
        assert!(opening < 100);
        assert_eq!(reader.library.state(id).unwrap().reading_percent, Some(100));
        reader.save().unwrap();
        let reopened = app(&fixture);
        assert!(reopened.open_book_id().is_none());
        assert_eq!(
            reopened.library.state(id).unwrap().reading_percent,
            Some(100)
        );
    }

    #[test]
    fn folder_order_by_type_matches_current_book_folder_and_adjacent_open() {
        let fixture = Fixture::new();
        let shelf = Path::new("Mixed books");
        let folder = fixture.root.join(shelf);
        fs::create_dir(&folder).unwrap();
        let epub = folder.join("Z Book.epub");
        let pdf = folder.join("B Atlas.PDF");
        fs::copy(&fixture.book, &epub).unwrap();
        fs::copy(crate::test_fixture("pdf-password/plain.pdf"), &pdf).unwrap();
        fs::write(folder.join("A Notes.txt"), "A text publication.").unwrap();
        fs::write(folder.join("C Appendix.xyz"), "An unsupported file.").unwrap();
        let mut reader = app(&fixture);
        reader.browse_to(shelf.to_owned()).unwrap();
        open_sort(&mut reader);
        assert_eq!(
            reader.input(tap(reader.list_geometry().row(2))),
            Change::Partial
        );
        close_sort(&mut reader);
        let expected = [
            "Z Book.epub",
            "B Atlas.PDF",
            "A Notes.txt",
            "C Appendix.xyz",
        ];
        assert_eq!(library_titles(&reader), expected);
        assert_eq!(
            reader.input(tap(file_row(NavigationLayout::PORTRAIT, 0))),
            Change::Partial
        );
        reader.follow_reflow_page(1, 0).unwrap();
        let epub_position = reader.current_position().unwrap();
        reader.activate(Action::ToggleBookmark).unwrap();
        let next = || Action::OpenFolderFile(FolderDirection::Next);
        let previous = || Action::OpenFolderFile(FolderDirection::Previous);
        reader.activate(next()).unwrap();
        assert_eq!(
            reader.current_document().unwrap().0.path,
            shelf.join("B Atlas.PDF")
        );
        reader.activate(previous()).unwrap();
        assert_eq!(reader.current_position(), Some(epub_position.clone()));
        assert!(reader.page_is_bookmarked());

        reader.current_book_folder().unwrap();
        assert_eq!(reader.browser.directory, shelf);
        assert_eq!(library_titles(&reader), expected);
        open_sort(&mut reader);
        assert_eq!(
            reader.input(tap(reader.list_geometry().row(5))),
            Change::Partial
        );
        close_sort(&mut reader);
        assert_eq!(
            library_titles(&reader),
            expected.into_iter().rev().collect::<Vec<_>>()
        );
        reader.activate(Action::Continue).unwrap();
        assert_eq!(reader.current_position(), Some(epub_position));
        let error = reader.activate(next()).unwrap_err().to_string();
        assert!(error.contains("no next"));
        reader.activate(previous()).unwrap();
        assert_eq!(
            reader.current_document().unwrap().0.path,
            shelf.join("B Atlas.PDF")
        );
        reader.activate(previous()).unwrap();
        assert_eq!(
            reader.current_document().unwrap().0.path,
            shelf.join("A Notes.txt")
        );
        let error = reader.activate(previous()).unwrap_err().to_string();
        assert!(error.contains("no previous"));
    }

    #[test]
    fn current_book_folder_reveals_a_nested_resumed_epub_and_saves_its_bookmark() {
        let fixture = Fixture::new();
        let shelf = Path::new("Series/Harbor Shelf");
        let folder = fixture.root.join(shelf);
        fs::create_dir_all(&folder).unwrap();
        fs::create_dir(fixture.root.join("Other books")).unwrap();
        for volume in (1..=11).chain(std::iter::once(13)) {
            fs::write(
                folder.join(format!("Volume {volume}.txt")),
                "The same harbor at dusk.",
            )
            .unwrap();
        }
        let relative = shelf.join("Volume 12.epub");
        let book = fixture.root.join(&relative);
        fs::copy(&fixture.book, &book).unwrap();

        let mut reader = app(&fixture);
        reader.open_path(&book).unwrap();
        reader.follow_reflow_page(1, 0).unwrap();
        let position = reader.current_position().unwrap();
        let id = reader.open_book_id().unwrap();
        reader.activate(Action::Show(Screen::Library)).unwrap();
        reader.browse_to(PathBuf::from("Other books")).unwrap();
        reader.library_query = "unrelated".into();
        reader.activate(Action::Continue).unwrap();
        assert_eq!(reader.library_query, "unrelated");
        assert_eq!(reader.current_position(), Some(position.clone()));
        reader.activate(Action::ToggleBookmark).unwrap();
        assert!(reader.dirty);

        reader.open_reading_edge(true, 630.0);
        assert_eq!(
            tap_reading_control(&mut reader, "Settings"),
            Change::Partial
        );
        assert_eq!(tap_reading_control(&mut reader, "Library"), Change::Partial);
        assert_button_feedback(&reader, "Current book folder");
        capture_test_screen(
            &reader,
            &reader.fonts,
            "READER_BOOK_FOLDER_MENU_SCREENSHOT",
            false,
        );
        assert_eq!(
            tap_reading_control(&mut reader, "Current book folder"),
            Change::Partial
        );
        assert_eq!(reader.screen, Screen::Library);
        assert!(reader.open_book_id().is_none());
        assert_eq!(reader.browser.directory, shelf);
        assert_eq!(reader.browser.page(reader.navigation_layout()), 1);
        assert!(reader.library_query.is_empty());
        assert!(visible_file(&reader, &relative));
        capture_test_screen(
            &reader,
            &reader.fonts,
            "READER_BOOK_FOLDER_SCREENSHOT",
            false,
        );

        let mut reopened = app(&fixture);
        assert_eq!(
            reopened.library.state(id).unwrap().position.as_ref(),
            Some(&position)
        );
        assert_eq!(reopened.library.state(id).unwrap().bookmarks.len(), 1);
        reopened.activate(Action::Continue).unwrap();
        assert_eq!(reopened.current_position(), Some(position));
    }

    #[test]
    fn current_book_folder_handles_fixed_pdf_and_an_extracted_publication() {
        let fixture = Fixture::new();
        let folder = fixture.root.join("Reference");
        let unpacked = folder.join("Coastal notes.epub");
        fs::create_dir_all(&unpacked).unwrap();
        let mut archive = zip::ZipArchive::new(fs::File::open(&fixture.book).unwrap()).unwrap();
        for index in 0..archive.len() {
            let mut member = archive.by_index(index).unwrap();
            let path = unpacked.join(member.enclosed_name().unwrap());
            if member.is_dir() {
                fs::create_dir_all(path).unwrap();
            } else {
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                io::copy(&mut member, &mut fs::File::create(path).unwrap()).unwrap();
            }
        }
        let pdf = folder.join("Harbor charts.pdf");
        fs::write(&pdf, crate::fixed::tests::document()).unwrap();
        let mut reader = app(&fixture);

        reader.open_path(&pdf).unwrap();
        assert!(reader.fixed.is_some());
        reader.activate(Action::CurrentBookFolder).unwrap();
        assert_eq!(reader.browser.directory, Path::new("Reference"));
        assert!(visible_file(
            &reader,
            Path::new("Reference/Harbor charts.pdf")
        ));

        reader.open_path(&unpacked.join("mimetype")).unwrap();
        assert!(reader.active.is_some());
        reader
            .activate(Action::OpenFolderFile(FolderDirection::Next))
            .unwrap();
        assert!(reader.fixed.is_some());
        reader
            .activate(Action::OpenFolderFile(FolderDirection::Previous))
            .unwrap();
        assert!(reader.active.is_some());
        assert_eq!(
            reader.current_document().unwrap().0.path,
            Path::new("Reference/Coastal notes.epub/mimetype")
        );
        reader.activate(Action::CurrentBookFolder).unwrap();
        assert_eq!(reader.browser.directory, Path::new("Reference"));
        assert!(visible_file(
            &reader,
            Path::new("Reference/Coastal notes.epub")
        ));
    }

    #[test]
    fn current_book_folder_leaves_the_book_and_picker_intact_on_list_or_save_failure() {
        let fixture = Fixture::new();
        let folder = fixture.root.join("Series");
        fs::create_dir(&folder).unwrap();
        let file = folder.join("Field Notes.epub");
        fs::copy(&fixture.book, &file).unwrap();
        let mut reader = app(&fixture);
        reader.open_path(&file).unwrap();
        let id = reader.open_book_id();
        let position = reader.current_position();
        let absent = fixture.root.join("Moved");
        fs::rename(&folder, &absent).unwrap();

        assert!(reader.activate(Action::CurrentBookFolder).is_err());
        assert_eq!(reader.screen, Screen::Book);
        assert_eq!(reader.open_book_id(), id);
        assert_eq!(reader.current_position(), position);
        assert!(reader.browser.directory.as_os_str().is_empty());

        fs::rename(&absent, &folder).unwrap();
        reader.save().unwrap();
        let backup = fixture.root.join("saved-library.json");
        fs::rename(&fixture.state, &backup).unwrap();
        fs::create_dir(&fixture.state).unwrap();
        reader.activate(Action::ToggleBookmark).unwrap();
        assert!(reader.activate(Action::CurrentBookFolder).is_err());
        assert_eq!(reader.screen, Screen::Book);
        assert_eq!(reader.open_book_id(), id);
        assert_eq!(reader.current_position(), position);
        assert!(reader.browser.directory.as_os_str().is_empty());
    }

    #[test]
    fn adjacent_folder_files_resume_epub_and_pdf_and_stop_at_each_boundary() {
        use super::super::ReadingStatus;

        let fixture = Fixture::new();
        let shelf = Path::new("Series/Harbor Shelf");
        let folder = fixture.root.join(shelf);
        let other_folder = fixture.root.join("Other");
        fs::create_dir_all(&folder).unwrap();
        fs::create_dir(&other_folder).unwrap();
        let epub = folder.join("Volume 2.epub");
        let pdf = folder.join("Volume 10.pdf");
        let finished = folder.join("Volume 3.txt");
        let unrelated = other_folder.join("Tidal notes.txt");
        fs::copy(crate::test_fixture("long-chapter.epub"), &epub).unwrap();
        fs::write(&pdf, crate::fixed::tests::document()).unwrap();
        fs::write(&finished, "Completed old").unwrap();
        fs::write(folder.join("Volume 4.bin"), "Unsupported").unwrap();
        fs::write(folder.join("Volume 5.kfx"), "Opens in Kindle Library").unwrap();
        fs::write(&unrelated, "An unrelated reading record.").unwrap();

        let mut reader = app(&fixture);
        let completed = reader.library.resolve(&finished).unwrap();
        let completed_id = reader.library.identify(&completed).unwrap();
        reader
            .library
            .track(&completed, completed_id)
            .set_status(ReadingStatus::Finished);
        reader.mark_book_changed();

        reader.open_path(&pdf).unwrap();
        reader.follow_fixed(1, None).unwrap();
        reader.activate(Action::ToggleBookmark).unwrap();
        let pdf_position = reader.current_position().unwrap();
        let pdf_id = reader.open_book_id().unwrap();
        reader.open_path(&unrelated).unwrap();
        let unrelated_id = reader.open_book_id().unwrap();
        reader.browse_to(PathBuf::from("Other")).unwrap();
        reader.library_query = "tidal".into();

        reader.open_path(&epub).unwrap();
        reader.follow_reflow_page(0, 2).unwrap();
        reader.activate(Action::ToggleBookmark).unwrap();
        let epub_position = reader.current_position().unwrap();
        let epub_id = reader.open_book_id().unwrap();
        assert_eq!(
            reader
                .library
                .recently_read()
                .find(|book| book.id != epub_id)
                .unwrap()
                .id,
            unrelated_id
        );
        assert_eq!(
            reader
                .library
                .next_book_in_folder(reader.current_document().unwrap().0, FolderOrder::default())
                .unwrap()
                .unwrap()
                .path,
            shelf.join("Volume 3.txt")
        );
        let open_previous = Action::OpenFolderFile(FolderDirection::Previous);
        let open_next = Action::OpenFolderFile(FolderDirection::Next);
        let error = reader.activate(open_previous).unwrap_err().to_string();
        assert!(error.contains("no previous"));
        assert_eq!(reader.current_position(), Some(epub_position.clone()));

        reader.open_reading_edge(true, 630.0);
        assert_eq!(
            tap_reading_control(&mut reader, "Settings"),
            Change::Partial
        );
        assert_eq!(tap_reading_control(&mut reader, "Library"), Change::Partial);
        capture_test_screen(&reader, &reader.fonts, "READER_ADJACENT_FILE_MENU", false);
        assert_button_feedback(&reader, "Previous file in folder");
        assert_button_feedback(&reader, "Next file in folder");
        assert_eq!(
            tap_reading_control(&mut reader, "Next file in folder"),
            Change::Partial
        );
        assert_eq!(reader.open_book_id(), Some(pdf_id));
        assert_eq!(reader.current_position(), Some(pdf_position.clone()));
        assert!(reader.page_is_bookmarked());
        let error = reader.activate(open_next).unwrap_err().to_string();
        assert!(error.contains("no next"));
        assert_eq!(reader.current_position(), Some(pdf_position.clone()));

        reader.open_reading_edge(true, 630.0);
        assert_eq!(
            tap_reading_control(&mut reader, "Settings"),
            Change::Partial
        );
        assert_eq!(tap_reading_control(&mut reader, "Library"), Change::Partial);
        assert_eq!(
            tap_reading_control(&mut reader, "Previous file in folder"),
            Change::Partial
        );
        assert_eq!(reader.open_book_id(), Some(epub_id));
        assert_eq!(reader.current_position(), Some(epub_position.clone()));
        assert!(reader.page_is_bookmarked());
        capture_test_screen(&reader, &reader.fonts, "READER_ADJACENT_FILE_TARGET", false);
        assert_eq!(reader.browser.directory, Path::new("Other"));
        assert_eq!(reader.library_query, "tidal");
        let mut recovered = app(&fixture);
        recovered.activate(Action::OpenTracked(pdf_id)).unwrap();
        assert_eq!(recovered.current_position(), Some(pdf_position));
        assert!(recovered.page_is_bookmarked());
        recovered.activate(Action::OpenTracked(epub_id)).unwrap();
        assert_eq!(recovered.current_position(), Some(epub_position));
        assert!(recovered.page_is_bookmarked());
        assert_eq!(
            recovered.library.state(completed_id).unwrap().status(),
            ReadingStatus::Finished
        );
        assert_eq!(
            recovered.library.state(epub_id).unwrap().status(),
            ReadingStatus::Reading
        );
        assert_eq!(
            recovered.library.state(pdf_id).unwrap().status(),
            ReadingStatus::Reading
        );

        fs::write(&finished, "Unread volume").unwrap();
        recovered
            .activate(Action::OpenFolderFile(FolderDirection::Next))
            .unwrap();
        assert_eq!(
            recovered.current_document().unwrap().0.path,
            shelf.join("Volume 3.txt")
        );
        assert_ne!(recovered.open_book_id(), Some(completed_id));
    }

    #[test]
    fn adjacent_folder_files_cancel_wrong_pdf_password_and_can_retry() {
        use primitive_ui::{Key, Layout};

        let fixture = Fixture::new();
        let folder = fixture.root.join("Readings");
        fs::create_dir(&folder).unwrap();
        let epub = folder.join("Volume 1.epub");
        let locked = folder.join("Volume 2.pdf");
        fs::copy(&fixture.book, &epub).unwrap();
        fs::copy(crate::test_fixture("password-required.pdf"), &locked).unwrap();
        let mut reader = app(&fixture);
        reader.open_path(&epub).unwrap();
        reader.follow_reflow_page(1, 0).unwrap();
        let origin = reader.current_position().unwrap();
        let id = reader.open_book_id().unwrap();
        let next = || Action::OpenFolderFile(FolderDirection::Next);
        reader.activate(next()).unwrap();
        assert_eq!(reader.screen, Screen::PdfPassword);
        assert_eq!(reader.open_book_id(), Some(id));
        let submit = |reader: &mut Reader, password: &str| {
            reader.editor.text = password.chars().collect();
            reader.editor.caret = reader.editor.text.len();
            let (_, go) = Layout::new(WIDTH, HEIGHT, 4, 5)
                .keyboard_keys_with(reader.editor.layer, "Open")
                .into_iter()
                .find(|(key, _)| key.key == Key::Go)
                .unwrap();
            assert_eq!(
                reader.input(Input::Tap(
                    (go.x + go.w / 2) as f32,
                    (go.y + go.h / 2) as f32
                )),
                Change::Partial
            );
        };
        submit(&mut reader, "incorrect");
        assert_eq!(reader.screen, Screen::PdfPassword);
        assert!(
            reader
                .notice
                .as_deref()
                .unwrap()
                .contains("Password rejected")
        );
        assert_eq!(reader.input(Input::PageBack), Change::Partial);
        assert_eq!(reader.screen, Screen::Book);
        assert_eq!(reader.open_book_id(), Some(id));
        assert_eq!(reader.current_position(), Some(origin.clone()));
        assert!(reader.locked.is_none());
        assert!(reader.editor.string().is_empty());

        reader.activate(next()).unwrap();
        submit(&mut reader, "reader-test");
        assert_eq!(reader.screen, Screen::Fixed);
        assert!(reader.fixed.as_ref().unwrap().reading.is_encrypted_pdf());
        assert!(reader.folder_password_return.is_none());
        reader
            .activate(Action::OpenFolderFile(FolderDirection::Previous))
            .unwrap();
        assert_eq!(reader.current_position(), Some(origin));
        assert_eq!(reader.open_book_id(), Some(id));

        reader.open_path(&locked).unwrap();
        assert_eq!(reader.screen, Screen::PdfPassword);
        assert_eq!(reader.input(Input::PageBack), Change::Partial);
        assert_eq!(reader.screen, Screen::Library);
    }

    #[test]
    fn library_rows_show_book_metadata_and_covers_can_be_ignored_like_koreaders_cover_browser() {
        let fixture = Fixture::new();
        let mut reader = fixture.app();
        reader.open_path(&fixture.book).unwrap();
        let entry = reader.active.as_ref().unwrap().entry.clone();
        let id = reader.open_book_id().unwrap();
        reader.save().unwrap();
        reader.close_book_to_library();
        let state = reader.library.track(&entry, id);
        state.reflow_page_count = Some(100);
        state.reading_percent = Some(40);
        state.imported_document_properties.series = Some("Harbor".into());
        state.imported_document_properties.series_index = Some("2".into());
        let file_name = entry
            .path
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let row = |reader: &Reader| {
            reader
                .library_items()
                .find(|item| matches!(&item.action, Action::Open(book) if book.path == entry.path))
                .expect("the book is listed")
        };
        assert_eq!(row(&reader).title, file_name);
        let mut controls = reader.controls;
        controls.library_metadata = true;
        reader
            .activate(Action::SetReadingControls(controls))
            .unwrap();
        let shown = row(&reader);
        let title = reader.library.state(id).unwrap().title.clone();
        assert_eq!(shown.title, title);
        let detail = shown.detail.unwrap();
        assert!(detail.contains("Harbor #2"), "{detail}");
        assert!(detail.contains("60 pages left"), "{detail}");
        // KOReader's options: pages read, and the series after the title.
        let mut controls = reader.controls;
        controls.library_progress_style = 1;
        controls.library_series_place = 1;
        reader
            .activate(Action::SetReadingControls(controls))
            .unwrap();
        let shown = row(&reader);
        assert_eq!(shown.title, format!("{title} · Harbor #2"));
        let detail = shown.detail.unwrap();
        assert!(
            detail.contains("40 / 100") && !detail.contains("Harbor"),
            "{detail}"
        );
        controls.library_progress_style = 3;
        controls.library_series_place = 0;
        reader
            .activate(Action::SetReadingControls(controls))
            .unwrap();
        let detail = row(&reader).detail.unwrap();
        assert!(
            !detail.contains("40") && detail.contains("Harbor #2"),
            "{detail}"
        );

        // Ignore metadata keeps the file name for this book.
        reader
            .organize_book(entry.clone(), Screen::Library)
            .unwrap();
        reader.activate(Action::ToggleIgnoreMetadata).unwrap();
        assert_eq!(row(&reader).title, file_name);
        reader.activate(Action::ToggleIgnoreMetadata).unwrap();
        assert_eq!(row(&reader).title, title);

        // Ignore cover and refresh cover from Book details.
        reader
            .organize_book(entry.clone(), Screen::Library)
            .unwrap();
        assert!(!reader.item_cover_ignored(&row(&reader)));
        reader.activate(Action::ToggleIgnoreCover).unwrap();
        assert!(reader.library.state(id).unwrap().ignore_cover);
        assert!(reader.item_cover_ignored(&row(&reader)));
        assert!(reader.item_cover_thumbnail(&row(&reader)).is_none());
        reader.activate(Action::RefreshCover).unwrap();
        assert_eq!(
            reader.notice.as_deref(),
            Some("The cover will be read again")
        );
    }

    #[test]
    fn mosaic_columns_follow_the_chosen_grid_in_each_orientation_like_koreader() {
        let fixture = Fixture::new();
        let mut reader = fixture.app();
        let portrait = NavigationLayout::PORTRAIT;
        let landscape = NavigationLayout::LANDSCAPE;
        assert_eq!(reader.mosaic_columns(portrait), 3);
        let row = |reader: &Reader, title: &str| {
            reader
                .library_layout_items()
                .into_iter()
                .find(|item| item.title == title)
                .unwrap()
        };
        let portrait_row = row(&reader, "Mosaic columns in portrait");
        assert_eq!(portrait_row.detail.as_deref(), Some("3"));
        reader.activate(portrait_row.action).unwrap();
        assert_eq!(reader.mosaic_columns(portrait), 4);
        assert_eq!(reader.mosaic_columns(landscape), 3);
        reader
            .activate(row(&reader, "Mosaic columns in landscape").action)
            .unwrap();
        assert_eq!(reader.mosaic_columns(landscape), 4);
        // Four columns per row; every tile stays inside the reading area.
        for layout in [portrait, landscape] {
            let columns = reader.mosaic_columns(layout);
            assert_eq!(
                library_page_size(layout, LibraryLayout::CoverMosaic, false, columns),
                mosaic_rows(layout) * 4
            );
            for slot in 0..mosaic_rows(layout) * columns {
                let tile = mosaic_tile(layout, slot, columns);
                assert!(tile.x >= LIST_X && tile.right() <= layout.width - LIST_X);
                assert!(tile.w >= COVER_THUMB_WIDTH as i32);
            }
        }
        // Past four the setting wraps to two.
        reader
            .activate(row(&reader, "Mosaic columns in portrait").action)
            .unwrap();
        assert_eq!(reader.mosaic_columns(portrait), 2);
    }

    #[test]
    fn documents_rows_show_folder_counts_and_collection_stars_like_koreader() {
        let fixture = Fixture::new();
        let shelf = fixture.root.join("Shelf");
        fs::create_dir_all(shelf.join("Old")).unwrap();
        for (name, pages) in [("A.pdf", 2), ("B.pdf", 3), ("Old/C.pdf", 4)] {
            fs::write(
                shelf.join(name),
                crate::fixed_session::tests::striped_pdf_bytes(pages),
            )
            .unwrap();
        }
        let mut reader = fixture.app();
        reader.open_path(&shelf.join("A.pdf")).unwrap();
        let id = reader.open_book_id().unwrap();
        reader.close_book_to_library();
        reader.library.scan().unwrap();
        let folder = reader
            .library_items()
            .find(|item| item.title == "Shelf")
            .unwrap();
        assert_eq!(folder.detail.as_deref(), Some("1 folder · 2 books"));
        reader.library.create_collection("Coast").unwrap();
        reader
            .library
            .set_collection_membership("Coast", id, true)
            .unwrap();
        reader.browse_to(PathBuf::from("Shelf")).unwrap();
        let starred: Vec<_> = reader
            .library_items()
            .filter(|item| item.detail.as_deref().is_some_and(|d| d.starts_with("☆ ")))
            .map(|item| item.title)
            .collect();
        assert_eq!(starred, ["A.pdf"]);
    }

    #[test]
    fn documents_hide_books_by_status_like_koreaders_book_status_filter() {
        let fixture = Fixture::new();
        let mut reader = fixture.app();
        reader.open_path(&fixture.book).unwrap();
        let id = reader.open_book_id().unwrap();
        reader
            .library
            .state_mut(id)
            .unwrap()
            .set_status(ReadingStatus::Finished);
        reader.save().unwrap();
        reader.close_book_to_library();
        let name = fixture
            .book
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let listed = |reader: &Reader| reader.library_items().any(|item| item.title == name);
        assert!(listed(&reader));
        reader.show(Screen::FolderOrder);
        let finished = reader
            .items()
            .into_iter()
            .find(|item| item.title.ends_with("Finished") && item.title.starts_with("Show books"))
            .unwrap();
        reader.activate(finished.action).unwrap();
        assert_eq!(reader.controls.hidden_statuses, 1 << 3);
        assert!(!listed(&reader));
        // Turning it back on shows the book again.
        let finished = reader
            .items()
            .into_iter()
            .find(|item| item.title.ends_with("Finished") && item.title.starts_with("Show books"))
            .unwrap();
        reader.activate(finished.action).unwrap();
        assert!(listed(&reader));
    }

    #[test]
    fn a_random_book_opens_from_organize_like_koreader() {
        let fixture = Fixture::new();
        let mut reader = fixture.app();
        reader.show(Screen::OrganizeLibrary);
        let random = reader
            .items()
            .into_iter()
            .find(|item| item.title == "Open a random unread book")
            .unwrap();
        reader.activate(random.action).unwrap();
        assert!(reader.open_book_id().is_some());
        let id = reader.open_book_id().unwrap();
        reader
            .library
            .state_mut(id)
            .unwrap()
            .set_status(ReadingStatus::Finished);
        reader.close_book_to_library();
        // The only book is finished: no unread book is left to choose.
        assert!(reader.open_random_document(true).is_err());
        reader.open_random_document(false).unwrap();
        assert_eq!(reader.open_book_id(), Some(id));
    }

    #[test]
    fn reader_starts_with_the_chosen_screen_like_koreader() {
        use crate::reading_controls::StartWith;
        let fixture = Fixture::new();
        let mut reader = fixture.app();
        reader.open_path(&fixture.book).unwrap();
        let id = reader.open_book_id().unwrap();
        reader.save().unwrap();
        reader.close_book_to_library();
        let row = reader
            .library_layout_items()
            .into_iter()
            .find(|item| item.title == "Start with")
            .unwrap();
        assert_eq!(row.detail.as_deref(), Some("Documents"));
        reader.activate(row.action).unwrap();
        assert_eq!(reader.controls.start_with, StartWith::RecentlyRead);
        reader.apply_start_with();
        assert_eq!(reader.screen, Screen::BookList);
        let mut controls = reader.controls;
        controls.start_with = StartWith::LastBook;
        reader
            .activate(Action::SetReadingControls(controls))
            .unwrap();
        let mut reopened = fixture.app();
        assert_eq!(reopened.controls.start_with, StartWith::LastBook);
        reopened.apply_start_with();
        assert_eq!(reopened.open_book_id(), Some(id));
    }

    #[test]
    fn documents_sort_by_book_information_and_percent_like_koreader() {
        let fixture = Fixture::new();
        let shelf = fixture.root.join("Shelf");
        fs::create_dir_all(&shelf).unwrap();
        let names = ["a.pdf", "b.pdf", "c.pdf", "d.pdf"];
        for (index, name) in names.iter().enumerate() {
            fs::write(
                shelf.join(name),
                crate::fixed_session::tests::striped_pdf_bytes(index + 2),
            )
            .unwrap();
        }
        let mut reader = fixture.app();
        reader.library.scan().unwrap();
        // a, b and c are opened; d never is.
        let mut ids = Vec::new();
        for name in &names[..3] {
            reader.open_path(&shelf.join(name)).unwrap();
            ids.push(reader.open_book_id().unwrap());
            reader.save().unwrap();
        }
        reader.close_book_to_library();
        let details = [
            (
                Some("Zola"),
                Some("Rivers"),
                Some("2"),
                Some("sea, wind"),
                Some(3),
                80,
            ),
            (
                Some("Austen"),
                Some("Rivers"),
                Some("1"),
                Some("hills"),
                Some(5),
                10,
            ),
            (None, None, None, None, None, 40),
        ];
        for (id, (author, series, number, keywords, rating, percent)) in ids.iter().zip(details) {
            let state = reader.library.state_mut(*id).unwrap();
            let properties = &mut state.imported_document_properties;
            properties.authors = author.map(str::to_owned);
            properties.series = series.map(str::to_owned);
            properties.series_index = number.map(str::to_owned);
            properties.keywords = keywords.map(str::to_owned);
            state.rating = rating;
            state.reading_percent = Some(percent);
        }
        let mut sorted = |sort| {
            reader.browse_to(PathBuf::from("Shelf")).unwrap();
            reader
                .set_folder_order(FolderOrder {
                    sort,
                    ..reader.controls.folder_order
                })
                .unwrap();
            reader
                .library_items()
                .filter(|item| matches!(item.action, Action::Open(_)))
                .map(|item| item.title)
                .collect::<Vec<_>>()
        };
        // Books without the value go last, ordered by title.
        assert_eq!(
            sorted(FolderSort::Authors),
            ["b.pdf", "a.pdf", "c.pdf", "d.pdf"]
        );
        assert_eq!(
            sorted(FolderSort::Series),
            ["b.pdf", "a.pdf", "c.pdf", "d.pdf"]
        );
        assert_eq!(
            sorted(FolderSort::Keywords),
            ["b.pdf", "a.pdf", "c.pdf", "d.pdf"]
        );
        assert_eq!(
            sorted(FolderSort::Rating),
            ["b.pdf", "a.pdf", "c.pdf", "d.pdf"]
        );
        assert_eq!(
            sorted(FolderSort::PercentUnopenedFirst),
            ["d.pdf", "b.pdf", "c.pdf", "a.pdf"]
        );
        assert_eq!(
            sorted(FolderSort::PercentUnopenedLast),
            ["b.pdf", "c.pdf", "a.pdf", "d.pdf"]
        );
    }

    #[test]
    fn documents_sort_by_size_and_book_title_like_koreader() {
        let fixture = Fixture::new();
        let shelf = fixture.root.join("Shelf");
        fs::create_dir_all(&shelf).unwrap();
        for (name, pages) in [("a-large.pdf", 6), ("b-small.pdf", 2), ("c-medium.pdf", 4)] {
            fs::write(
                shelf.join(name),
                crate::fixed_session::tests::striped_pdf_bytes(pages),
            )
            .unwrap();
        }
        let mut reader = fixture.app();
        reader.library.scan().unwrap();
        reader.browse_to(PathBuf::from("Shelf")).unwrap();
        reader
            .set_folder_order(FolderOrder {
                sort: FolderSort::Size,
                ..reader.controls.folder_order
            })
            .unwrap();
        let names: Vec<_> = reader.library_items().map(|item| item.title).collect();
        assert_eq!(names, ["b-small.pdf", "c-medium.pdf", "a-large.pdf"]);
        // Date modified: newest first.
        let day = std::time::Duration::from_secs(86_400);
        for (name, age) in [("a-large.pdf", 3), ("b-small.pdf", 1), ("c-medium.pdf", 2)] {
            let file = fs::File::options()
                .write(true)
                .open(shelf.join(name))
                .unwrap();
            file.set_modified(std::time::SystemTime::now() - day * age)
                .unwrap();
        }
        reader.browse_to(PathBuf::from("Shelf")).unwrap();
        reader
            .set_folder_order(FolderOrder {
                sort: FolderSort::DateModified,
                ..reader.controls.folder_order
            })
            .unwrap();
        let names: Vec<_> = reader.library_items().map(|item| item.title).collect();
        assert_eq!(names, ["b-small.pdf", "c-medium.pdf", "a-large.pdf"]);
        let mut sizes = CollectionSort::ALL.to_vec();
        sizes.dedup();
        assert!(sizes.contains(&CollectionSort::Progress));
    }

    #[test]
    fn mosaic_covers_carry_koreaders_status_marks() {
        let mut cover = GrayImage {
            width: 140,
            height: 198,
            pixels: vec![128; 140 * 198],
        };
        paint_cover_dogear(&mut cover, ReadingStatus::Finished);
        assert_eq!(cover.pixels[139], 0, "the top-right corner is inked");
        assert_eq!(cover.pixels[0], 128, "the rest of the cover is untouched");
        let fixture = Fixture::new();
        fs::copy(crate::test_fixture("gif-signals.epub"), &fixture.book).unwrap();
        let mut reader = fixture.app();
        reader.open_path(&fixture.book).unwrap();
        let id = reader.open_book_id().unwrap();
        let state = reader.library.state_mut(id).unwrap();
        state.reading_percent = Some(40);
        reader.library.create_collection("Coast").unwrap();
        reader
            .library
            .set_collection_membership("Coast", id, true)
            .unwrap();
        let item = Item::new("Book", Action::OpenTracked(id));
        // KOReader shows mosaic progress only with "Show progress in mosaic mode".
        assert_eq!(reader.mosaic_marks(&item).percent, None);
        reader.controls.mosaic_progress = true;
        let marks = reader.mosaic_marks(&item);
        assert_eq!(marks.status, Some(ReadingStatus::Reading));
        assert_eq!(marks.percent, Some(40));
        assert!(marks.in_collection);
        assert!(!marks.described);
        // "Show collection mark" off drops the ☆.
        reader.controls.hide_collection_mark = true;
        assert!(!reader.mosaic_marks(&item).in_collection);
        reader.controls.hide_collection_mark = false;
        reader
            .library
            .state_mut(id)
            .unwrap()
            .imported_document_properties
            .description = Some("A coast.".into());
        assert!(reader.mosaic_marks(&item).described);
        reader.controls.hide_description_hint = true;
        assert!(!reader.mosaic_marks(&item).described);
        reader.controls.hide_description_hint = false;
        reader
            .library
            .state_mut(id)
            .unwrap()
            .imported_document_properties
            .description = None;
        // "Flash when displaying covers" turns cover redraws into full refreshes.
        assert_eq!(reader.cover_refresh(), Change::Partial);
        reader.controls.flash_covers = true;
        assert_eq!(reader.cover_refresh(), Change::Full);
        reader.controls.flash_covers = false;
        let mut described = GrayImage {
            width: 140,
            height: 198,
            pixels: vec![255; 140 * 198],
        };
        paint_cover_description_mark(&mut described);
        assert_eq!(described.pixels[140 * 198 - 1], 0);
        assert_eq!(described.pixels[0], 255);
        let plain = reader.mosaic_marks(&Item::new("Folder", Action::Heading));
        assert!(plain.status.is_none() && !plain.in_collection);
        reader.save().unwrap();
        reader.close_book_to_library();
        reader.controls.library_layout = LibraryLayout::CoverMosaic;
        capture_test_screen(
            &reader,
            &[crate::test_fixture("fonts/NotoSans-Regular.ttf")],
            "READER_MOSAIC_MARKS",
            false,
        );
    }

    #[test]
    fn the_documents_page_counter_goes_to_a_page_or_letter_like_koreader() {
        let fixture = Fixture::new();
        let shelf = fixture.root.join("Shelf");
        fs::create_dir_all(&shelf).unwrap();
        for letter in 'a'..='z' {
            fs::write(shelf.join(format!("{letter} notes.txt")), "Tide.").unwrap();
        }
        let mut reader = fixture.app();
        reader.library.scan().unwrap();
        reader.browse_to(PathBuf::from("Shelf")).unwrap();
        let layout = reader.navigation_layout();
        let counter = layout.footer_text(310, 104, 80);
        assert_eq!(
            reader.input(Input::Tap(
                (counter.x + counter.w / 2) as f32,
                (counter.y + counter.h / 2) as f32
            )),
            Change::Partial
        );
        assert_eq!(reader.screen, Screen::LibraryFind);
        assert!(reader.library_goto);
        reader.library_go_to("2");
        let page_size = library_page_size(layout, reader.controls.library_layout, false, 3);
        assert_eq!(reader.browser.first_item, page_size);
        reader.library_go_to("t");
        let index = reader
            .library_items()
            .position(|item| item.title == "t notes.txt")
            .unwrap();
        assert_eq!(reader.browser.first_item, index / page_size * page_size);
        reader.library_go_to("notes");
        assert_eq!(reader.library_query, "notes");
    }

    #[test]
    fn documents_show_a_flat_view_and_mixed_folders_like_koreader() {
        let fixture = Fixture::new();
        let shelf = fixture.root.join("Shelf");
        fs::create_dir_all(shelf.join("M folder/Deep")).unwrap();
        for name in ["A.txt", "Z.txt", "M folder/Deep/Inner.txt"] {
            fs::write(shelf.join(name), "Tide.").unwrap();
        }
        let mut reader = fixture.app();
        reader.library.scan().unwrap();
        reader.browse_to(PathBuf::from("Shelf")).unwrap();
        let titles = |reader: &Reader| -> Vec<String> {
            reader.library_items().map(|item| item.title).collect()
        };
        assert_eq!(titles(&reader), ["M folder", "A.txt", "Z.txt"]);
        let order = reader.controls.folder_order;
        reader
            .set_folder_order(FolderOrder {
                mixed: true,
                sort: FolderSort::FileName,
                ..order
            })
            .unwrap();
        assert_eq!(titles(&reader), ["A.txt", "M folder", "Z.txt"]);
        let mut controls = reader.controls;
        controls.flat_view = true;
        reader
            .activate(Action::SetReadingControls(controls))
            .unwrap();
        assert_eq!(titles(&reader), ["A.txt", "Inner.txt", "Z.txt"]);
    }
}
