//! Local document discovery and reading state. Paths stored in state are relative to the library.

#[cfg(feature = "kindle")]
pub(crate) mod archive;
pub(crate) mod contents_depths;
pub(crate) mod custom_contents;
pub(crate) mod hidden_flows;
#[cfg(feature = "kindle")]
pub(crate) mod live_metadata;
#[cfg(feature = "kindle")]
pub(crate) mod metadata_archive;
#[cfg(feature = "kindle")]
mod nearby_custom_metadata;
#[cfg(feature = "kindle")]
mod odt_migration;
pub(crate) mod raw_positions;
mod raw_v2;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf};

use icu_casemap::CaseMapper;
use icu_normalizer::{ComposingNormalizer, DecomposingNormalizer};
use serde::{Deserialize, Serialize};
use zip::ZipArchive;

use crate::comic::{MAX_COMIC_BYTES, MAX_IMAGE_BYTES, MAX_WEBP_BYTES, natural_cmp};
use crate::djvu::MAX_DJVU_BYTES;
use crate::epub::{Book, MAX_ARCHIVE, check_zip_directory};
use crate::fixed::MAX_PDF_BYTES;
use crate::fixed_text::PdfTextRect;
use crate::loose::{Format, MAX_FB2_INPUT, MAX_HTMLZ_INPUT, MAX_INPUT};
use crate::mobi::MAX_MOBI_BYTES;
use crate::selection::TextSelection;
use crate::{Anchor, Settings, TextAlignment};

pub(crate) const MAX_PATH_DEPTH: usize = 9;
pub(crate) const MAX_SCAN_ENTRIES: usize = 20_000;
/// Keep a bounded, recent window of continuous fixed-page positions per book.
pub(crate) const MAX_FIXED_PAGE_POSITIONS: usize = 4096;
const ARCHIVE_CACHE_NAMESPACE: &str = "__reader_archive_cache";
const ARCHIVE_PREVIEW_NAMESPACE: &str = "__reader_archive_candidate";
const MAX_ARCHIVE_CACHE_BYTES: u64 = 256 * 1024 * 1024;
const MAX_BOOKS: usize = 4_096;
pub(crate) const MAX_BROWSE_ENTRIES: usize = 4_096;
const MAX_RELOCATION_CHECKS: usize = 64;
const MAX_RELOCATION_READ_BYTES: u64 = 64 * 1024 * 1024;
pub(crate) const MAX_STATE_BYTES: u64 = 4 * 1024 * 1024;
pub const MAX_BACKUP_BYTES: u64 = MAX_STATE_BYTES + 1024;
pub const MAX_PDF_HIGHLIGHTS: usize = 256;
pub(crate) const MAX_PDF_HIGHLIGHT_BOUNDS: usize = 64;
pub(crate) const MAX_HIGHLIGHT_TEXT_BYTES: usize = 8192;
pub(crate) const MAX_NOTE_BYTES: usize = 4096;
pub(crate) const MAX_FIXED_ZOOM: usize = 4;
const MAX_FIXED_OFFSET: f32 = 32_768.0;
pub const MAX_CONTINUOUS_GAP: u16 = 256;
/// KOReader's page gap units (`koptoptions.lua` `page_gap_height`), scaled with
/// `Screen:scaleBySize` like page margins.
pub const KOREADER_PAGE_GAP_UNITS: [u32; 7] = [0, 2, 4, 8, 16, 32, 64];
/// KOReader's default gap of 8 units, scaled for the Oasis 3's 1264 px short edge.
pub const DEFAULT_CONTINUOUS_GAP: u16 = 17;
pub const MAX_STRAIGHTEN_DEGREES: u8 = 25;
pub(crate) const SCAN_GAMMA_DEFAULT: u16 = 10;
pub(crate) const SCAN_GAMMA_MIN: u16 = 8;
pub(crate) const SCAN_GAMMA_MAX: u16 = 500;
/// KOReader's scan reflow text size (`DKOPTREADER_CONFIG_FONT_SIZE = 1.0`). Its
/// fine-tune step is added only when the reader taps a size button.
pub(crate) const DEFAULT_SCAN_REFLOW_TEXT_SCALE: u16 = 100;
pub(crate) const MIN_SCAN_REFLOW_TEXT_SCALE: u16 = 20;
pub(crate) const MAX_SCAN_REFLOW_TEXT_SCALE: u16 = 200;
pub(crate) const SCAN_REFLOW_TEXT_SCALE_STEP: u16 = 5;
pub(crate) const DEFAULT_CROP_MARGIN: u8 = 10;
pub(crate) const MAX_CROP_MARGIN: u8 = 150;
const MIN_CROP_SIZE: f32 = 0.025;
const BACKUP_VERSION: u32 = 1;
const MAX_BACKUP_BOOKS: usize = 16_384;
pub(crate) const MAX_COLLECTIONS: usize = 128;
const MAX_COLLECTION_MEMBERS: usize = 4096;
const MAX_COLLECTION_NAME_CHARS: usize = 64;
const MAX_IMPORTED_MARKS: usize = 512;
const MAX_ANCHOR_PATH_BYTES: usize = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocumentFormat {
    Epub,
    Text,
    Html,
    Htmlz,
    Archive,
    RarArchive,
    Doc,
    Docx,
    Pptx,
    Xlsx,
    Xps,
    Odt,
    Chm,
    Markdown,
    Fb2,
    Fb3,
    Mobi,
    Rtf,
    Tcr,
    Pdf,
    Djvu,
    Cbz,
    Cbt,
    Cbr,
    Jpeg,
    JpegXr,
    Jpeg2000,
    Farbfeld,
    Ico,
    Png,
    Gif,
    Bmp,
    Pnm,
    Qoi,
    Tga,
    Svg,
    WebP,
    Tiff,
}

impl DocumentFormat {
    pub(crate) const fn supports_alternate_reflow_engine(self) -> bool {
        matches!(
            self,
            Self::Text
                | Self::Html
                | Self::Htmlz
                | Self::Doc
                | Self::Docx
                | Self::Xlsx
                | Self::Odt
                | Self::Chm
                | Self::Markdown
                | Self::Fb2
                | Self::Fb3
                | Self::Mobi
                | Self::Rtf
                | Self::Tcr
        )
    }

    pub fn for_path(path: &Path) -> Option<Self> {
        if let Some(format) = Format::for_path(path) {
            return Some(match format {
                Format::Text => Self::Text,
                Format::Html => Self::Html,
                Format::Htmlz => Self::Htmlz,
                Format::Archive => Self::Archive,
                Format::Doc => Self::Doc,
                Format::Docx | Format::Docm => Self::Docx,
                Format::Pptx => Self::Pptx,
                Format::Xlsx => Self::Xlsx,
                Format::Xps => Self::Xps,
                Format::Odt => Self::Odt,
                Format::Chm => Self::Chm,
                Format::Markdown => Self::Markdown,
                Format::Fb2 => Self::Fb2,
                Format::Fb3 => Self::Fb3,
                Format::Mobi => Self::Mobi,
                Format::Rtf => Self::Rtf,
                Format::Tcr => Self::Tcr,
            });
        }
        if crate::epub_members::is_folder_book(path) {
            return Some(Self::Epub);
        }
        let extension = path.extension()?.to_str()?;
        match extension.to_ascii_lowercase().as_str() {
            "epub" | "epub3" => Some(Self::Epub),
            "pdf" => Some(Self::Pdf),
            "djvu" | "djv" => Some(Self::Djvu),
            "cbz" => Some(Self::Cbz),
            "cbt" => Some(Self::Cbt),
            "cbr" => Some(Self::Cbr),
            "rar" => Some(Self::RarArchive),
            "svg" => Some(Self::Svg),
            _ => Self::raster_for_extension(extension),
        }
    }

    /// Keep path-based admission in sync with the library scanner for archive
    /// families whose extension alone is not enough to identify an opener.
    pub(crate) fn has_supported_signature(self, path: &Path) -> bool {
        match self {
            Self::Archive => is_zip_archive(path),
            Self::RarArchive => is_rar_archive(path),
            _ => true,
        }
    }

    pub(crate) fn is_image(self) -> bool {
        matches!(
            self,
            Self::Jpeg
                | Self::JpegXr
                | Self::Jpeg2000
                | Self::Farbfeld
                | Self::Ico
                | Self::Png
                | Self::Gif
                | Self::Bmp
                | Self::Pnm
                | Self::Qoi
                | Self::Tga
                | Self::Svg
                | Self::WebP
                | Self::Tiff
        )
    }

    pub(crate) fn raster_for_extension(extension: &str) -> Option<Self> {
        match extension.to_ascii_lowercase().as_str() {
            "jpg" | "jpeg" => Some(Self::Jpeg),
            "jxr" | "wdp" | "hdp" => Some(Self::JpegXr),
            "jp2" | "j2k" => Some(Self::Jpeg2000),
            "ff" => Some(Self::Farbfeld),
            "ico" => Some(Self::Ico),
            "png" => Some(Self::Png),
            "gif" => Some(Self::Gif),
            "bmp" => Some(Self::Bmp),
            "pnm" | "pbm" | "pgm" | "ppm" | "pam" => Some(Self::Pnm),
            "qoi" => Some(Self::Qoi),
            "tga" => Some(Self::Tga),
            "webp" => Some(Self::WebP),
            "tif" | "tiff" => Some(Self::Tiff),
            _ => None,
        }
    }

    pub const fn is_still_image(self) -> bool {
        matches!(
            self,
            Self::Jpeg
                | Self::JpegXr
                | Self::Jpeg2000
                | Self::Farbfeld
                | Self::Ico
                | Self::Png
                | Self::Gif
                | Self::Bmp
                | Self::Pnm
                | Self::Qoi
                | Self::Tga
                | Self::Svg
                | Self::WebP
                | Self::Tiff
        )
    }

    pub const fn is_comic(self) -> bool {
        matches!(self, Self::Cbz | Self::Cbt | Self::Cbr)
    }

    pub const fn max_bytes(self) -> u64 {
        match self {
            Self::Epub => MAX_ARCHIVE,
            Self::Text => crate::loose::MAX_TEXT_INPUT as u64,
            Self::Html | Self::Markdown => MAX_INPUT as u64,
            Self::Htmlz => MAX_HTMLZ_INPUT as u64,
            Self::Archive => MAX_HTMLZ_INPUT as u64,
            Self::RarArchive => crate::cbr::MAX_CBR_BYTES,
            Self::Doc => crate::word_doc::MAX_INPUT as u64,
            Self::Docx => crate::docx::MAX_INPUT as u64,
            Self::Pptx => crate::pptx::MAX_INPUT as u64,
            Self::Xlsx => crate::xlsx::MAX_INPUT as u64,
            Self::Xps => crate::xps::MAX_INPUT as u64,
            Self::Odt => crate::odt::MAX_INPUT as u64,
            Self::Chm => crate::chm::MAX_CHM_BYTES,
            Self::Fb2 => MAX_FB2_INPUT as u64,
            Self::Fb3 => crate::fb3::MAX_INPUT as u64,
            Self::Mobi => MAX_MOBI_BYTES as u64,
            Self::Rtf => crate::rtf::MAX_INPUT as u64,
            Self::Tcr => crate::tcr::MAX_INPUT as u64,
            Self::Pdf => MAX_PDF_BYTES as u64,
            Self::Djvu => MAX_DJVU_BYTES as u64,
            Self::Cbz | Self::Cbt => MAX_COMIC_BYTES,
            Self::Cbr => crate::cbr::MAX_CBR_BYTES,
            Self::Jpeg
            | Self::JpegXr
            | Self::Farbfeld
            | Self::Ico
            | Self::Png
            | Self::Gif
            | Self::Bmp
            | Self::Pnm
            | Self::Qoi
            | Self::Tga
            | Self::Tiff => MAX_IMAGE_BYTES,
            Self::Svg => crate::svg_image::MAX_SVG_BYTES as u64,
            Self::WebP => MAX_WEBP_BYTES,
            Self::Jpeg2000 => crate::jpeg2000::MAX_INPUT,
        }
    }

    pub(crate) fn tag(self) -> &'static [u8] {
        match self {
            Self::Epub => b"",
            Self::Text => b"reader-txt\0",
            Self::Html => b"reader-html\0",
            Self::Htmlz => b"reader-htmlz\0",
            Self::Archive => b"reader-generic-zip-v1\0",
            Self::RarArchive => b"reader-generic-rar-v1\0",
            Self::Doc => b"reader-doc-v1\0",
            Self::Docx => b"reader-docx\0",
            Self::Pptx => b"reader-pptx\0",
            Self::Xlsx => b"reader-xlsx\0",
            Self::Xps => b"reader-xps\0",
            Self::Odt => b"reader-odt\0",
            Self::Chm => b"reader-chm\0",
            Self::Markdown => b"reader-markdown\0",
            Self::Fb2 => b"reader-fb2\0",
            Self::Fb3 => b"reader-fb3\0",
            Self::Mobi => b"reader-mobi\0",
            Self::Rtf => b"reader-rtf\0",
            Self::Tcr => b"reader-tcr\0",
            Self::Pdf => b"reader-pdf\0",
            Self::Djvu => b"reader-djvu\0",
            Self::Cbz => b"reader-cbz\0",
            Self::Cbt => b"reader-cbt\0",
            Self::Cbr => b"reader-cbr\0",
            Self::Jpeg2000 => b"reader-jpeg2000\0",
            Self::Jpeg => b"reader-jpeg\0",
            Self::JpegXr => b"reader-jpegxr\0",
            Self::Farbfeld => b"reader-farbfeld\0",
            Self::Ico => b"reader-ico\0",
            Self::Png => b"reader-png\0",
            Self::Gif => b"reader-gif\0",
            Self::Bmp => b"reader-bmp\0",
            Self::Pnm => b"reader-pnm\0",
            Self::Qoi => b"reader-qoi\0",
            Self::Tga => b"reader-tga\0",
            Self::Svg => b"reader-svg\0",
            Self::WebP => b"reader-webp\0",
            Self::Tiff => b"reader-tiff\0",
        }
    }
}

#[derive(Clone, Debug)]
pub struct LibraryBook {
    pub path: PathBuf,
    pub title: String,
    pub author: Option<String>,
    pub size: u64,
    pub format: DocumentFormat,
    searchable: String,
}

impl LibraryBook {
    pub(crate) fn library_path(&self) -> &Path {
        if crate::epub_members::is_folder_book(&self.path) {
            self.path.parent().expect("a folder EPUB has a marker path")
        } else {
            &self.path
        }
    }

    pub(crate) fn can_delete_file(&self) -> bool {
        self.library_path() == self.path && !is_archive_cache_path(&self.path)
    }
}

#[derive(Clone, Debug)]
pub(crate) struct ArchiveDocumentEntry {
    pub(crate) index: usize,
    pub(crate) name: String,
    pub(crate) format: DocumentFormat,
    pub(crate) size: u64,
    pub(crate) too_large: bool,
    pub(crate) archive_root: PathBuf,
    pub(crate) preview: LibraryBook,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FolderDirection {
    Previous,
    Next,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum FolderSort {
    #[default]
    NaturalName,
    FileName,
    FileType,
    LastRead,
    ReadingProgress,
    /// KOReader's "size" order: smallest file first.
    Size,
    /// KOReader's "Title" order, by the book's title rather than its file name.
    Title,
    /// KOReader's "date modified" order: newest first.
    DateModified,
    /// KOReader's "Authors" order: by author, then title; books without an author last.
    Authors,
    /// KOReader's "Series" order: by series, then number, then title.
    Series,
    /// KOReader's "Keywords" order: by the keywords, then title.
    Keywords,
    /// KOReader's "rating" order: highest rated first.
    Rating,
    /// KOReader's "percent - unopened first": unopened books by name, then the least read.
    PercentUnopenedFirst,
    /// KOReader's "percent - unopened last": the least read first, unopened books last.
    PercentUnopenedLast,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum LibraryLayout {
    #[default]
    Details,
    CoverMosaic,
}

impl LibraryLayout {
    pub(crate) fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct FolderOrder {
    pub(crate) sort: FolderSort,
    pub(crate) reverse: bool,
    /// KOReader's "Folders and files mixed": folders sort among the files.
    #[serde(skip_serializing_if = "is_false")]
    pub(crate) mixed: bool,
}

impl FolderOrder {
    pub(crate) fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub(crate) fn uses_reading_data(self) -> bool {
        matches!(
            self.sort,
            FolderSort::LastRead
                | FolderSort::ReadingProgress
                | FolderSort::Authors
                | FolderSort::Series
                | FolderSort::Keywords
                | FolderSort::Rating
                | FolderSort::PercentUnopenedFirst
                | FolderSort::PercentUnopenedLast
        )
    }

    pub(crate) fn supports_adjacent_files(self) -> bool {
        self.sort != FolderSort::LastRead
    }
}

#[derive(Clone, Debug)]
pub struct BrowseList {
    pub entries: Vec<BrowseEntry>,
    pub truncated: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum BrowseGroup {
    EpubMarker,
    Folder,
    File,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct FolderReading {
    pub(crate) last_read: Option<usize>,
    pub(crate) progress: FolderProgress,
    /// Exact counts are recorded only for fixed-page layouts whose page keys
    /// are stable physical page numbers.
    pub(crate) pages_read: Option<u32>,
    pub(crate) page_total: Option<u32>,
    /// A reflow book's whole-book page total at its last save.
    pub(crate) reflow_pages: Option<u32>,
    /// The file's modification time (Unix seconds), for KOReader's date order.
    pub(crate) modified: Option<i64>,
    /// The saved reading percentage, for KOReader's percent orders.
    pub(crate) percent: Option<u8>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum FolderProgress {
    Started(Option<u8>),
    OnHold,
    #[default]
    Unopened,
    Finished,
    LastPage,
}

impl FolderProgress {
    fn new(state: &BookState) -> Self {
        match state.status() {
            ReadingStatus::Finished => Self::Finished,
            ReadingStatus::OnHold => Self::OnHold,
            ReadingStatus::Reading if state.position.is_some() => match state.reading_percent {
                Some(100) => Self::LastPage,
                percent => Self::Started(percent),
            },
            _ => Self::Unopened,
        }
    }

    fn key(self) -> (u8, std::cmp::Reverse<Option<u8>>) {
        let (group, percent) = match self {
            Self::Started(percent) => (0, percent),
            Self::OnHold => (1, None),
            Self::Unopened => (2, None),
            Self::Finished | Self::LastPage => (3, None),
        };
        (group, std::cmp::Reverse(percent))
    }
}

impl BrowseList {
    pub(crate) fn sort(&mut self, order: FolderOrder, recents: &[BookState]) {
        self.populate_reading_data(recents);
        match order.sort {
            FolderSort::NaturalName => self.entries.sort_by(|left, right| {
                left.sort_group(order.mixed)
                    .cmp(&right.sort_group(order.mixed))
                    .then_with(|| natural_cmp(&left.name, &right.name))
                    .then_with(|| left.path.cmp(&right.path))
            }),
            FolderSort::FileName | FolderSort::FileType => {
                self.entries.sort_by_cached_key(|entry| {
                    let group = entry.sort_group(order.mixed);
                    let extension =
                        if order.sort == FolderSort::FileType && group == BrowseGroup::File {
                            entry.path.extension().and_then(|value| value.to_str())
                        } else {
                            None
                        };
                    (
                        group,
                        extension.map(fold_search),
                        fold_search(&entry.name),
                        entry.path.clone(),
                    )
                });
            }
            FolderSort::LastRead | FolderSort::ReadingProgress => {
                self.sort_by_reading(order.sort, order.mixed);
            }
            FolderSort::PercentUnopenedFirst | FolderSort::PercentUnopenedLast => {
                let unopened_first = order.sort == FolderSort::PercentUnopenedFirst;
                self.entries.sort_by_cached_key(|entry| {
                    let opened = entry.reading.progress != FolderProgress::Unopened
                        && matches!(entry.kind, BrowseKind::Readable(_));
                    (
                        entry.sort_group(order.mixed),
                        opened == unopened_first,
                        if opened {
                            entry.reading.percent.unwrap_or(0)
                        } else {
                            0
                        },
                        fold_search(&entry.name),
                        entry.path.clone(),
                    )
                });
            }
            FolderSort::Authors
            | FolderSort::Series
            | FolderSort::Keywords
            | FolderSort::Rating => {
                self.sort_by_metadata(order, recents);
            }
            FolderSort::DateModified => self.entries.sort_by_cached_key(|entry| {
                (
                    entry.sort_group(order.mixed),
                    std::cmp::Reverse(entry.reading.modified.unwrap_or(i64::MIN)),
                    fold_search(&entry.name),
                    entry.path.clone(),
                )
            }),
            FolderSort::Size | FolderSort::Title => {
                self.entries.sort_by_cached_key(|entry| {
                    let (size, title) = match &entry.kind {
                        BrowseKind::Readable(book) => (book.size, fold_search(&book.title)),
                        BrowseKind::KindleProtected { size }
                        | BrowseKind::Unavailable { size, .. } => (*size, fold_search(&entry.name)),
                        _ => (0, fold_search(&entry.name)),
                    };
                    let key = if order.sort == FolderSort::Size {
                        (size, String::new())
                    } else {
                        (0, title)
                    };
                    (
                        entry.sort_group(order.mixed),
                        key,
                        fold_search(&entry.name),
                        entry.path.clone(),
                    )
                });
            }
        }
        if order.reverse {
            for group in self.entries.chunk_by_mut(|left, right| {
                left.sort_group(order.mixed) == right.sort_group(order.mixed)
            }) {
                group.reverse();
            }
        }
    }

    fn populate_reading_data(&mut self, recents: &[BookState]) {
        let states: HashMap<_, _> = recents
            .iter()
            .enumerate()
            .filter(|(_, state)| !state.file_deleted)
            .map(|(rank, state)| (state.path.as_path(), (rank, state)))
            .collect();
        for entry in &mut self.entries {
            let previous = entry.reading;
            let reading = match &entry.kind {
                BrowseKind::Readable(book) => states
                    .get(entry.path.as_path())
                    .filter(|(_, state)| state.size == book.size)
                    .map_or_else(FolderReading::default, |(rank, state)| FolderReading {
                        last_read: state.position.as_ref().map(|_| *rank),
                        progress: FolderProgress::new(state),
                        pages_read: previous.pages_read,
                        page_total: previous.page_total,
                        reflow_pages: state.reflow_page_count.filter(|total| *total > 0),
                        modified: previous.modified,
                        percent: state.reading_percent,
                    }),
                _ => FolderReading::default(),
            };
            entry.reading = FolderReading {
                modified: previous.modified,
                ..reading
            };
        }
    }

    /// KOReader's book-information orders: authors, series, keywords and rating, then the title.
    fn sort_by_metadata(&mut self, order: FolderOrder, recents: &[BookState]) {
        let states: HashMap<_, _> = recents
            .iter()
            .filter(|state| !state.file_deleted)
            .map(|state| (state.path.as_path(), state))
            .collect();
        self.entries.sort_by_cached_key(|entry| {
            let (book, state) = match &entry.kind {
                BrowseKind::Readable(book) => (
                    Some(book),
                    states
                        .get(entry.path.as_path())
                        .copied()
                        .filter(|state| state.size == book.size),
                ),
                _ => (None, None),
            };
            let properties = state.map(|state| &state.imported_document_properties);
            let title = properties
                .and_then(|properties| properties.title.as_deref())
                .filter(|title| !title.trim().is_empty())
                .or(book.map(|book| book.title.as_str()))
                .unwrap_or(&entry.name);
            let text = |value: Option<&str>| {
                let value = value.map(str::trim).filter(|value| !value.is_empty());
                (value.is_none(), value.map(fold_search).unwrap_or_default())
            };
            let (missing, name, number, rating) = match order.sort {
                FolderSort::Authors => {
                    let author = properties
                        .and_then(|properties| properties.authors.as_deref())
                        .or_else(|| state.and_then(|state| state.author.as_deref()))
                        .or_else(|| book.and_then(|book| book.author.as_deref()));
                    let (missing, name) = text(author);
                    (missing, name, 0, 0)
                }
                FolderSort::Series => {
                    let (missing, name) =
                        text(properties.and_then(|properties| properties.series.as_deref()));
                    let number = properties
                        .and_then(|properties| properties.series_index.as_deref())
                        .and_then(|index| index.trim().parse::<f64>().ok())
                        .map_or(i64::MAX, |index| (index * 1000.0) as i64);
                    (missing, name, number, 0)
                }
                FolderSort::Keywords => {
                    let keywords =
                        state.map(|state| book_keywords(state).collect::<Vec<_>>().join(", "));
                    let (missing, name) = text(keywords.as_deref());
                    (missing, name, 0, 0)
                }
                _ => (
                    false,
                    String::new(),
                    0,
                    state.and_then(|state| state.rating).unwrap_or(0),
                ),
            };
            (
                entry.sort_group(order.mixed),
                missing,
                name,
                number,
                std::cmp::Reverse(rating),
                fold_search(title),
                fold_search(&entry.name),
                entry.path.clone(),
            )
        });
    }

    fn sort_by_reading(&mut self, sort: FolderSort, mixed: bool) {
        self.entries.sort_by(|left, right| {
            left.sort_group(mixed)
                .cmp(&right.sort_group(mixed))
                .then_with(|| {
                    if sort == FolderSort::LastRead {
                        left.reading
                            .last_read
                            .unwrap_or(usize::MAX)
                            .cmp(&right.reading.last_read.unwrap_or(usize::MAX))
                    } else {
                        left.reading
                            .progress
                            .key()
                            .cmp(&right.reading.progress.key())
                    }
                })
                .then_with(|| natural_cmp(&left.name, &right.name))
                .then_with(|| left.path.cmp(&right.path))
        });
    }
}

#[derive(Clone, Debug)]
pub struct BrowseEntry {
    pub path: PathBuf,
    pub name: String,
    pub kind: BrowseKind,
    pub(crate) reading: FolderReading,
}

impl BrowseEntry {
    /// The sort group, with folders among files when they are mixed.
    fn sort_group(&self, mixed: bool) -> BrowseGroup {
        match self.group() {
            BrowseGroup::Folder if mixed => BrowseGroup::File,
            group => group,
        }
    }

    fn group(&self) -> BrowseGroup {
        if crate::epub_members::is_folder_book(&self.path) {
            BrowseGroup::EpubMarker
        } else if matches!(self.kind, BrowseKind::Folder) {
            BrowseGroup::Folder
        } else {
            BrowseGroup::File
        }
    }
}

#[derive(Clone, Debug)]
pub enum BrowseKind {
    Folder,
    Readable(LibraryBook),
    Unavailable { size: u64, too_large: bool },
    KindleProtected { size: u64 },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BookMetadata {
    pub title: String,
    pub author: Option<String>,
    pub series: Vec<crate::epub::BookSeries>,
    pub has_cover: bool,
    pub supports_alternate_reflow_engine: bool,
    /// The publication language (KOReader's Book information "Language").
    pub language: Option<String>,
}

/// The EPUB layout provider to use for one book. `Auto` preserves Reader's
/// standard provider choice; explicit choices remain attached to that book.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReflowEngineChoice {
    #[default]
    Auto,
    Parley,
    Blitz,
}

impl ReflowEngineChoice {
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto (Parley)",
            Self::Parley => "Parley",
            Self::Blitz => "Blitz",
        }
    }

    pub(crate) const fn engine(self) -> crate::Engine {
        match self {
            Self::Auto | Self::Parley => crate::Engine::Parley,
            Self::Blitz => crate::Engine::Blitz,
        }
    }

    pub(crate) const fn next(self) -> Self {
        match self {
            Self::Auto => Self::Parley,
            Self::Parley => Self::Blitz,
            Self::Blitz => Self::Auto,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BookPreferences {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) reflow_engine_choice: Option<ReflowEngineChoice>,
    pub font_size: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub logical_font_size: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub render_dpi: Option<u16>,
    pub margin: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub margin_sides: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub margin_left: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub margin_right: Option<u32>,
    #[serde(skip_serializing_if = "is_false")]
    pub link_vertical_margins: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub margin_top: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub margin_bottom: Option<u32>,
    pub line_height: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line_spacing_percent: Option<u16>,
    pub word_spacing: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub percent_word_spacing: Option<crate::WordSpacePercent>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub word_expansion: Option<u8>,
    pub letter_spacing: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cjk_width_percent: Option<u8>,
    pub scroll: bool,
    pub facing_pages: bool,
    pub alignment: TextAlignment,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auto_detect_txt_layout: Option<bool>,
    pub bold_text: bool,
    pub text_contrast: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_gamma_index: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_weight_delta: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub publisher_styles: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub embedded_fonts: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_stylesheet: Option<crate::BaseStylesheet>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub publisher_render_mode: Option<crate::PublisherRenderMode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_kerning: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_kerning_mode: Option<crate::FontKerningMode>,
    pub font_hinting: crate::FontHinting,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub smooth_images: Option<bool>,
    pub invert_night_images: bool,
    pub override_fonts: bool,
    pub disable_soft_hyphens: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub automatic_hyphenation: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub algorithmic_hyphenation: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trust_soft_hyphens: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub typography_language: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub respect_embedded_languages: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hanging_punctuation: Option<bool>,
    /// Per-book scroll-page overlap switch; `None` follows new-book defaults.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_overlap_enabled: Option<bool>,
    /// Per-book repeated-line count, valid from 1 through 10.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_overlap_lines: Option<u8>,
    /// Per-book repeated-area marker.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_overlap_style: Option<crate::PageOverlapStyle>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_file: Option<String>,
}

impl BookPreferences {
    /// Explicit application policy for new books; legacy deserialization stays unchanged.
    pub(crate) fn for_new_reflow() -> Self {
        Self {
            logical_font_size: Some(crate::logical_font::DEFAULT),
            line_spacing_percent: Some(crate::DEFAULT_LINE_SPACING_PERCENT),
            percent_word_spacing: Some(crate::WordSpacePercent::MEDIUM),
            ..Self::default()
        }
    }

    #[cfg(feature = "kindle")]
    pub(crate) fn record_typography(&mut self, probe: &crate::Probe) {
        self.typography_language = probe
            .main_language
            .map(|language| language.as_str().to_owned());
        self.respect_embedded_languages = Some(probe.settings.typography.respect_embedded);
        self.hanging_punctuation = Some(probe.settings.hanging_punctuation);
    }

    #[cfg(feature = "kindle")]
    pub(crate) fn record_hyphenation(&mut self, settings: Settings) {
        self.disable_soft_hyphens = settings.disable_soft_hyphens;
        self.automatic_hyphenation = Some(settings.automatic_hyphenation);
        self.algorithmic_hyphenation = Some(settings.algorithmic_hyphenation);
        self.trust_soft_hyphens = Some(settings.trust_soft_hyphens);
    }

    pub(crate) fn saved_font_kerning_mode(&self) -> Option<crate::FontKerningMode> {
        self.font_kerning_mode.or_else(|| {
            self.font_kerning.map(|enabled| {
                if enabled {
                    crate::FontKerningMode::Best
                } else {
                    crate::FontKerningMode::Off
                }
            })
        })
    }

    pub fn apply_to(&self, settings: Settings) -> Settings {
        let saved_hyphenation_mode =
            self.automatic_hyphenation.is_some() || self.disable_soft_hyphens;
        let typography_language = self
            .typography_language
            .as_deref()
            .and_then(crate::TypographyLocale::parse)
            .or(settings.typography.main);
        let permitted_margin = |margin: &u32| *margin <= settings.width.min(settings.height) / 4;
        let edge = |specific: Option<u32>, inherited: Option<u32>| {
            specific.filter(permitted_margin).or_else(|| {
                if self.margin_sides.is_some_and(|n| permitted_margin(&n))
                    || self.margin.is_some_and(|n| permitted_margin(&n))
                {
                    None
                } else {
                    inherited
                }
            })
        };
        let kerning_mode = self
            .saved_font_kerning_mode()
            .or(settings.font_kerning_mode);
        let font_kerning = kerning_mode.map_or_else(
            || self.font_kerning.unwrap_or(settings.font_kerning),
            |mode| mode != crate::FontKerningMode::Off,
        );
        let adjusted = Settings {
            font_size: self
                .logical_font_size
                .and_then(|value| settings.font_scale.effective(value).ok())
                .unwrap_or_else(|| self.font_size.unwrap_or(settings.font_size)),
            logical_font_size: self.logical_font_size,
            render_dpi: self
                .render_dpi
                .filter(|dpi| crate::valid_render_dpi(*dpi))
                .unwrap_or(settings.render_dpi),
            margin: self.margin.unwrap_or(settings.margin),
            margin_sides: self
                .margin_sides
                .filter(permitted_margin)
                .or(settings.margin_sides),
            margin_left: edge(self.margin_left, settings.margin_left),
            margin_right: edge(self.margin_right, settings.margin_right),
            link_vertical_margins: self.link_vertical_margins,
            margin_top: self
                .margin_top
                .filter(|&v| v <= settings.height / 4)
                .or(settings.margin_top),
            margin_bottom: self
                .margin_bottom
                .filter(|&v| v <= settings.height / 4)
                .or(settings.margin_bottom),
            line_height: self.line_height.unwrap_or(settings.line_height),
            line_spacing_percent: self
                .line_spacing_percent
                .filter(|&percent| crate::valid_line_spacing_percent(percent))
                .or(settings.line_spacing_percent),
            word_spacing: if (-2.0..=12.0).contains(&self.word_spacing) {
                self.word_spacing
            } else {
                settings.word_spacing
            },
            // Missing policy is legacy, never an inheritance request.
            percent_word_spacing: self.percent_word_spacing.filter(|pair| pair.valid()),
            word_expansion: self
                .word_expansion
                .filter(|&percent| percent <= 20)
                .unwrap_or(settings.word_expansion),
            cjk_width_percent: self
                .cjk_width_percent
                .filter(|n| (100..=150).contains(n))
                .unwrap_or(settings.cjk_width_percent),
            letter_spacing: if (-1.0..=4.0).contains(&self.letter_spacing) {
                self.letter_spacing
            } else {
                settings.letter_spacing
            },
            alignment: self.alignment,
            auto_detect_txt_layout: self.auto_detect_txt_layout.unwrap_or(false),
            bold_text: self.bold_text,
            text_contrast: self.text_contrast,
            font_gamma_index: self
                .font_gamma_index
                .filter(|&index| usize::from(index) < crate::font_render::GAMMA_LEVELS.len())
                .unwrap_or(settings.font_gamma_index),
            font_weight_delta: self
                .font_weight_delta
                .filter(|delta| (-3.0..=5.5).contains(delta))
                .unwrap_or(settings.font_weight_delta),
            publisher_styles: self.publisher_styles.unwrap_or(settings.publisher_styles),
            embedded_fonts: self.embedded_fonts.unwrap_or(settings.embedded_fonts),
            base_stylesheet: self.base_stylesheet.unwrap_or(settings.base_stylesheet),
            font_kerning,
            font_kerning_mode: kerning_mode,
            font_hinting: self.font_hinting,
            smooth_images: self.smooth_images.unwrap_or(settings.smooth_images),
            invert_night_images: self.invert_night_images,
            override_fonts: self.override_fonts,
            disable_soft_hyphens: if saved_hyphenation_mode {
                self.disable_soft_hyphens
            } else {
                settings.disable_soft_hyphens
            },
            automatic_hyphenation: self
                .automatic_hyphenation
                .unwrap_or(settings.automatic_hyphenation),
            algorithmic_hyphenation: self
                .algorithmic_hyphenation
                .unwrap_or(!saved_hyphenation_mode && settings.algorithmic_hyphenation),
            trust_soft_hyphens: self
                .trust_soft_hyphens
                .unwrap_or(settings.trust_soft_hyphens),
            hanging_punctuation: self
                .hanging_punctuation
                .unwrap_or(settings.hanging_punctuation),
            typography: crate::TypographyLanguages {
                main: typography_language,
                fallback: settings
                    .typography
                    .fallback
                    .filter(|_| typography_language.is_none()),
                respect_embedded: self
                    .respect_embedded_languages
                    .unwrap_or(settings.typography.respect_embedded),
            },
            page_overlap_enabled: self
                .page_overlap_enabled
                .unwrap_or(settings.page_overlap_enabled),
            page_overlap_lines: self
                .page_overlap_lines
                .filter(|value| (1..=10).contains(value))
                .unwrap_or(settings.page_overlap_lines.clamp(1, 10)),
            page_overlap_style: self
                .page_overlap_style
                .unwrap_or(settings.page_overlap_style),
            ..settings
        };
        let adjusted = self
            .publisher_render_mode
            .map_or(adjusted, |mode| mode.apply(adjusted));
        // Never silently replace an explicit logical choice with another size.
        if adjusted.logical_font_size.is_some() || adjusted.validate().is_ok() {
            adjusted
        } else {
            settings
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FixedTileAxis {
    Columns,
    Rows,
}

impl FixedTileAxis {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Columns => "Columns",
            Self::Rows => "Rows",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
pub struct FixedTileZoom {
    pub axis: FixedTileAxis,
    pub count_tenths: u8,
    pub width_factor: f32,
}

/// How a detected fixed-page content box is fitted to the reading viewport.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FixedContentFit {
    Full,
    Width,
    Height,
}

impl FixedTileZoom {
    fn is_valid(&self) -> bool {
        (1..=80).contains(&self.count_tenths)
            && self.width_factor.is_finite()
            && self.width_factor > 0.0
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct FixedPreferences {
    pub zoom: usize,
    /// Manual zoom factor in hundredths (100 = 1×; supported range 0.1×–20×).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zoom_factor_hundredths: Option<u16>,
    /// Use KOReader's manual zoom genus: trim to content, fit width, then scale by the factor.
    pub manual_zoom: bool,
    /// Absolute screen pixels per PDF point for a bounded destination fit.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub precise_scale: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tile_zoom: Option<FixedTileZoom>,
    /// Last selected number of horizontal tiles, retained while another target is active.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zoom_columns_tenths: Option<u8>,
    /// Last selected number of vertical tiles, retained while another target is active.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zoom_rows_tenths: Option<u8>,
    /// Fit axis retained while the active zoom target is Columns, Rows, or Manual.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zoom_fit_axis: Option<FixedContentFit>,
    pub turns: u8,
    /// Automatically trim a fixed page to its detected content and choose its fit axis.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content_fit: Option<FixedContentFit>,
    pub width_fit: bool,
    pub height_fit: bool,
    pub continuous: bool,
    pub spread: bool,
    /// Restore comic facing pages when leaving continuous mode.
    #[serde(skip_serializing_if = "is_false")]
    pub continuous_return_spread: bool,
    pub scan_contrast: bool,
    /// DjVu's per-book rendering mode. An absent value follows KOReader's Color default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub djvu_render_mode: Option<crate::djvu::DjvuRenderMode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scan_gamma_tenths: Option<u16>,
    pub straighten_limit: u8,
    pub force_ocr: bool,
    /// Whether a long press should inspect a detected comic/PDF/DjVu panel.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub panel_zoom_enabled: Option<bool>,
    /// Continue into text selection when panel detection finds no framed panel.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub panel_zoom_fallback_to_text_selection: Option<bool>,
    pub dither: bool,
    pub continuous_gap: u16,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scan_white_level: Option<u8>,
    /// Apply automatic global paper cleanup to eligible fixed-page scans.
    #[serde(skip_serializing_if = "is_false")]
    pub dewatermark: bool,
    /// KOReader's PDF background cleanup: on pages with a transparency mask,
    /// draw only the masks and drop the background pictures.
    #[serde(default, skip_serializing_if = "is_false")]
    pub background_cleanup: bool,
    pub offset_x: f32,
    pub offset_y: f32,
    pub right_to_left: bool,
    /// KOReader-compatible zoom pan overlap. Missing values inherit 40%.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zoom_overlap_h: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zoom_overlap_v: Option<u8>,
    #[serde(skip_serializing_if = "is_false")]
    pub page_overlap_enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_overlap_style: Option<crate::PageOverlapStyle>,
    /// Pan up/down before left/right, used by fixed-page AutoTurn.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zoom_direction_vertical: Option<bool>,
    /// Reverse the vertical pan direction for bottom-to-top documents.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zoom_bottom_to_top: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub epub_spread: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub epub_right_to_left: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub crop: Option<PdfTextRect>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub crop_margin_hundredths: Option<u8>,
    #[serde(skip_serializing_if = "is_false")]
    pub semi_auto_crop: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub continuous_crop: Option<ContinuousCrop>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fixed_reflow_spacing: Option<FixedReflowSpacing>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fixed_reflow_columns: Option<FixedReflowColumns>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fixed_reflow_word_gap: Option<FixedReflowWordGap>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fixed_reflow_alignment: Option<FixedReflowAlignment>,
    /// OCR word-image reflow supports horizontal LTR and RTL only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fixed_reflow_direction: Option<FixedReflowDirection>,
    /// Text-layer reflow also supports vertical top-to-bottom, right-to-left.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fixed_text_reflow_direction: Option<FixedTextReflowDirection>,
    /// OCR scan reflow scale in percent, matching KOReader's 0.05 adjustments.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fixed_reflow_text_scale: Option<u16>,
    /// Native OCR scan reflow output scale matching KOReader's 0.5/1.0/1.5 quality choices.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fixed_reflow_quality: Option<FixedReflowQuality>,
    /// Open a PDF or DjVu in its embedded-text reflow view when the book opens.
    #[serde(skip_serializing_if = "is_false")]
    pub fixed_text_reflow: bool,
    /// Old unpublished candidates stored a nominal pixel height here.
    #[serde(skip)]
    pub fixed_reflow_text_height: Option<u8>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ContinuousCrop {
    Manual,
    Auto,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FixedReflowSpacing {
    Small,
    #[default]
    Medium,
    Large,
}

/// Maximum number of scan columns to detect when reflowing OCR word images.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FixedReflowColumns {
    One,
    #[default]
    Two,
    Three,
}

impl FixedReflowColumns {
    pub(crate) fn count(self) -> u8 {
        match self {
            Self::One => 1,
            Self::Two => 2,
            Self::Three => 3,
        }
    }
}

/// OCR word spacing during fixed-page reflow.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FixedReflowWordGap {
    Small,
    #[default]
    Auto,
    Large,
}

impl FixedReflowWordGap {
    pub(crate) fn manual_ratio(self) -> Option<f32> {
        match self {
            Self::Small => Some(0.05),
            Self::Auto => None,
            Self::Large => Some(0.375),
        }
    }
}

/// Text alignment for OCR word-image reflow.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FixedReflowAlignment {
    Auto,
    Left,
    Center,
    Right,
    /// KOReader's default (`DKOPTREADER_CONFIG_JUSTIFICATION = 3`, full).
    #[default]
    Justify,
}

/// Writing direction used when OCR word images are reflowed.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FixedReflowDirection {
    #[default]
    LeftToRight,
    RightToLeft,
    TopToBottomRightToLeft,
}

/// Output-resolution choice for OCR word-image reflow.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FixedReflowQuality {
    Low,
    #[default]
    Default,
    High,
}

impl FixedReflowQuality {
    pub(crate) const ALL: [Self; 3] = [Self::Low, Self::Default, Self::High];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Low => "Low",
            Self::Default => "Default",
            Self::High => "High",
        }
    }

    pub(crate) fn layout_scale_hundredths(self) -> u32 {
        match self {
            // Calibrated against CRE's measured output extents. The labels and
            // persisted choices match KOReader; these target scales compensate
            // for Reader's native word-crop renderer's different geometry.
            Self::Low => 83,
            Self::Default => 119,
            Self::High => 149,
        }
    }
}

impl FixedReflowDirection {
    pub(crate) const ALL: [Self; 3] = [
        Self::LeftToRight,
        Self::RightToLeft,
        Self::TopToBottomRightToLeft,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::LeftToRight => "LTR",
            Self::RightToLeft => "RTL",
            Self::TopToBottomRightToLeft => "TBRTL",
        }
    }
}

/// Writing direction for embedded-text fixed-document reflow.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FixedTextReflowDirection {
    #[default]
    LeftToRight,
    RightToLeft,
    TopToBottomRightToLeft,
}

impl FixedTextReflowDirection {
    pub(crate) const ALL: [Self; 3] = [
        Self::LeftToRight,
        Self::RightToLeft,
        Self::TopToBottomRightToLeft,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::LeftToRight => "LTR",
            Self::RightToLeft => "RTL",
            Self::TopToBottomRightToLeft => "TBRTL",
        }
    }
}

impl From<FixedReflowDirection> for FixedTextReflowDirection {
    fn from(value: FixedReflowDirection) -> Self {
        match value {
            FixedReflowDirection::LeftToRight => Self::LeftToRight,
            FixedReflowDirection::RightToLeft => Self::RightToLeft,
            FixedReflowDirection::TopToBottomRightToLeft => Self::TopToBottomRightToLeft,
        }
    }
}

impl FixedReflowAlignment {
    pub(crate) const ALL: [Self; 5] = [
        Self::Auto,
        Self::Left,
        Self::Center,
        Self::Right,
        Self::Justify,
    ];
}

impl FixedReflowSpacing {
    #[cfg(feature = "kindle")]
    pub(crate) fn scaled_pitch(self, pitch: u32) -> u32 {
        let stock = match self {
            Self::Small => 100,
            Self::Medium => 120,
            Self::Large => 140,
        };
        (pitch * stock + 60) / 120
    }
}

impl FixedPreferences {
    pub(crate) fn panel_zoom_is_enabled(self, format_default: bool) -> bool {
        self.panel_zoom_enabled.unwrap_or(format_default)
    }

    pub(crate) fn panel_zoom_uses_text_fallback(self, format_default: bool) -> bool {
        self.panel_zoom_fallback_to_text_selection
            .unwrap_or(format_default)
    }

    pub(crate) fn crop_margin(self) -> u8 {
        self.crop_margin_hundredths.unwrap_or(DEFAULT_CROP_MARGIN)
    }

    pub fn zoom_overlap_h(self) -> u8 {
        self.zoom_overlap_h.unwrap_or(40)
    }

    pub fn zoom_overlap_v(self) -> u8 {
        self.zoom_overlap_v.unwrap_or(40)
    }

    pub fn zoom_direction_vertical(self) -> bool {
        self.zoom_direction_vertical.unwrap_or(false)
    }

    pub fn zoom_bottom_to_top(self) -> bool {
        self.zoom_bottom_to_top.unwrap_or(false)
    }

    pub fn is_valid(self) -> bool {
        self == self.normalized()
    }

    pub fn normalized(self) -> Self {
        let precise_scale = self
            .precise_scale
            .filter(|value| value.is_finite() && (0.001..=64.0).contains(value));
        let tile_zoom = self
            .tile_zoom
            .filter(FixedTileZoom::is_valid)
            .filter(|_| precise_scale.is_none());
        let zoom_factor_hundredths = self
            .zoom_factor_hundredths
            .filter(|factor| (10..=2000).contains(factor));
        let continuous = self.continuous && !self.spread;
        let spread = self.spread && !continuous && tile_zoom.is_none() && precise_scale.is_none();
        let manual_zoom =
            self.manual_zoom && tile_zoom.is_none() && precise_scale.is_none() && !spread;
        let content_fit = self
            .content_fit
            .filter(|_| tile_zoom.is_none() && precise_scale.is_none() && !spread);
        let width_fit = self.width_fit
            && content_fit.is_none()
            && tile_zoom.is_none()
            && precise_scale.is_none();
        let scan_gamma = self.scan_gamma_tenths.filter(valid_scan_gamma);
        Self {
            zoom: if tile_zoom.is_some() || precise_scale.is_some() {
                0
            } else {
                self.zoom.min(MAX_FIXED_ZOOM)
            },
            zoom_factor_hundredths,
            manual_zoom,
            tile_zoom,
            zoom_columns_tenths: self
                .zoom_columns_tenths
                .filter(|value| (1..=80).contains(value)),
            zoom_rows_tenths: self
                .zoom_rows_tenths
                .filter(|value| (1..=80).contains(value)),
            zoom_fit_axis: self.zoom_fit_axis,
            precise_scale,
            turns: self.turns % 4,
            content_fit,
            width_fit,
            height_fit: self.height_fit
                && content_fit.is_none()
                && !width_fit
                && tile_zoom.is_none()
                && precise_scale.is_none(),
            continuous,
            spread,
            continuous_return_spread: self.continuous_return_spread && continuous,
            continuous_gap: self.continuous_gap.min(MAX_CONTINUOUS_GAP),
            straighten_limit: self.straighten_limit.min(MAX_STRAIGHTEN_DEGREES),
            scan_white_level: self.scan_white_level.filter(|&level| level != u8::MAX),
            dewatermark: self.dewatermark,
            background_cleanup: self.background_cleanup,
            scan_contrast: self.scan_contrast && scan_gamma.is_none(),
            djvu_render_mode: self.djvu_render_mode,
            scan_gamma_tenths: scan_gamma.filter(|&value| value != SCAN_GAMMA_DEFAULT),
            zoom_overlap_h: self.zoom_overlap_h.filter(|value| *value <= 90),
            zoom_overlap_v: self.zoom_overlap_v.filter(|value| *value <= 90),
            offset_x: normalized_offset(f64::from(self.offset_x)),
            offset_y: normalized_offset(f64::from(self.offset_y)),
            semi_auto_crop: self.semi_auto_crop && content_fit.is_none() && !manual_zoom,
            continuous_crop: self
                .continuous_crop
                .filter(|_| !self.semi_auto_crop && content_fit.is_none() && !manual_zoom),
            fixed_reflow_spacing: self
                .fixed_reflow_spacing
                .filter(|value| *value != FixedReflowSpacing::Medium),
            fixed_reflow_columns: self
                .fixed_reflow_columns
                .filter(|value| *value != FixedReflowColumns::Two),
            fixed_reflow_word_gap: self
                .fixed_reflow_word_gap
                .filter(|value| *value != FixedReflowWordGap::Auto),
            fixed_reflow_alignment: self
                .fixed_reflow_alignment
                .filter(|value| *value != FixedReflowAlignment::default()),
            fixed_reflow_direction: self
                .fixed_reflow_direction
                .filter(|value| *value != FixedReflowDirection::default()),
            fixed_text_reflow_direction: self
                .fixed_text_reflow_direction
                .filter(|value| *value != FixedTextReflowDirection::default()),
            fixed_reflow_text_scale: self
                .fixed_reflow_text_scale
                .or_else(|| {
                    self.fixed_reflow_text_height
                        .and_then(legacy_scan_text_height_scale)
                })
                .filter(valid_fixed_reflow_text_scale)
                .filter(|&scale| scale != DEFAULT_SCAN_REFLOW_TEXT_SCALE),
            fixed_reflow_quality: self
                .fixed_reflow_quality
                .filter(|value| *value != FixedReflowQuality::default()),
            fixed_text_reflow: self.fixed_text_reflow,
            fixed_reflow_text_height: None,
            crop_margin_hundredths: self
                .crop_margin_hundredths
                .filter(|&value| value != DEFAULT_CROP_MARGIN && value <= MAX_CROP_MARGIN),
            crop: if self.continuous_crop.is_some() && !self.semi_auto_crop && !continuous {
                None
            } else {
                self.crop.filter(valid_crop)
            },
            ..self
        }
    }
}

impl<'de> Deserialize<'de> for FixedPreferences {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        // One unusable view field should leave the book's position and annotations readable.
        let values = serde_json::Value::deserialize(deserializer)?;
        let integer = |key| {
            values
                .get(key)
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(0)
        };
        // Absent optional numbers stay absent; `integer` substitutes 0 and must not be used for them.
        let optional_integer = |key| values.get(key).and_then(serde_json::Value::as_u64);
        let optional_switch = |key| values.get(key).and_then(serde_json::Value::as_bool);
        let optional_overlap = |key| {
            values
                .get(key)
                .and_then(serde_json::Value::as_u64)
                .and_then(|value| u8::try_from(value).ok())
                .filter(|value| *value <= 90)
        };
        let switch = |key| optional_switch(key).unwrap_or(false);
        let offset = |key| {
            normalized_offset(
                values
                    .get(key)
                    .and_then(serde_json::Value::as_f64)
                    .unwrap_or(0.0),
            )
        };
        let content_fit = values.get("content_fit").and_then(|value| match value {
            serde_json::Value::Bool(true) => Some(FixedContentFit::Full),
            serde_json::Value::Bool(false) => None,
            _ => serde_json::from_value(value.clone()).ok(),
        });
        let zoom_factor_hundredths = values
            .get("zoom_factor_hundredths")
            .and_then(serde_json::Value::as_u64)
            .and_then(|factor| u16::try_from(factor).ok());
        // Older in-progress candidate saves had a factor but no explicit target. Interpret
        // those as Manual so their visible zoom does not silently change on upgrade.
        let manual_zoom = switch("manual_zoom")
            || (values.get("manual_zoom").is_none() && zoom_factor_hundredths.is_some());
        let width_fit = switch("width_fit");
        Ok(Self {
            zoom: integer("zoom").min(MAX_FIXED_ZOOM as u64) as usize,
            zoom_factor_hundredths,
            manual_zoom,
            precise_scale: values
                .get("precise_scale")
                .and_then(serde_json::Value::as_f64)
                .map(|value| value as f32),
            tile_zoom: values
                .get("tile_zoom")
                .and_then(|value| serde_json::from_value(value.clone()).ok()),
            zoom_columns_tenths: values
                .get("zoom_columns_tenths")
                .and_then(serde_json::Value::as_u64)
                .and_then(|value| u8::try_from(value).ok()),
            zoom_rows_tenths: values
                .get("zoom_rows_tenths")
                .and_then(serde_json::Value::as_u64)
                .and_then(|value| u8::try_from(value).ok()),
            zoom_fit_axis: values
                .get("zoom_fit_axis")
                .and_then(|value| serde_json::from_value(value.clone()).ok()),
            turns: (integer("turns") % 4) as u8,
            content_fit,
            width_fit,
            height_fit: !width_fit && switch("height_fit"),
            continuous: switch("continuous"),
            spread: switch("spread"),
            continuous_return_spread: switch("continuous_return_spread"),
            scan_contrast: switch("scan_contrast"),
            djvu_render_mode: values
                .get("djvu_render_mode")
                .and_then(|value| serde_json::from_value(value.clone()).ok())
                .filter(|mode| *mode != crate::djvu::DjvuRenderMode::Color),
            scan_gamma_tenths: optional_integer("scan_gamma_tenths")
                .and_then(|value| u16::try_from(value).ok()),
            force_ocr: switch("force_ocr"),
            panel_zoom_enabled: optional_switch("panel_zoom_enabled"),
            panel_zoom_fallback_to_text_selection: optional_switch(
                "panel_zoom_fallback_to_text_selection",
            ),
            straighten_limit: integer("straighten_limit").min(u64::from(MAX_STRAIGHTEN_DEGREES))
                as u8,
            dither: switch("dither"),
            continuous_gap: integer("continuous_gap").min(u64::from(MAX_CONTINUOUS_GAP)) as u16,
            scan_white_level: optional_integer("scan_white_level")
                .and_then(|value| u8::try_from(value).ok()),
            dewatermark: switch("dewatermark"),
            background_cleanup: switch("background_cleanup"),
            offset_x: offset("offset_x"),
            offset_y: offset("offset_y"),
            right_to_left: switch("right_to_left"),
            zoom_overlap_h: optional_overlap("zoom_overlap_h"),
            zoom_overlap_v: optional_overlap("zoom_overlap_v"),
            page_overlap_enabled: switch("page_overlap_enabled"),
            page_overlap_style: values
                .get("page_overlap_style")
                .and_then(|value| serde_json::from_value(value.clone()).ok()),
            zoom_direction_vertical: optional_switch("zoom_direction_vertical"),
            zoom_bottom_to_top: optional_switch("zoom_bottom_to_top"),
            epub_spread: optional_switch("epub_spread"),
            epub_right_to_left: optional_switch("epub_right_to_left"),
            crop: values
                .get("crop")
                .and_then(|value| serde_json::from_value(value.clone()).ok())
                .filter(valid_crop),
            crop_margin_hundredths: values
                .get("crop_margin_hundredths")
                .and_then(serde_json::Value::as_u64)
                .and_then(|value| u8::try_from(value).ok()),
            semi_auto_crop: switch("semi_auto_crop"),
            continuous_crop: values
                .get("continuous_crop")
                .and_then(|value| serde_json::from_value(value.clone()).ok()),
            fixed_reflow_spacing: values
                .get("fixed_reflow_spacing")
                .and_then(|value| serde_json::from_value(value.clone()).ok()),
            fixed_reflow_columns: values
                .get("fixed_reflow_columns")
                .and_then(|value| serde_json::from_value(value.clone()).ok()),
            fixed_reflow_word_gap: values
                .get("fixed_reflow_word_gap")
                .and_then(|value| serde_json::from_value(value.clone()).ok()),
            fixed_reflow_alignment: values
                .get("fixed_reflow_alignment")
                .and_then(|value| serde_json::from_value(value.clone()).ok()),
            fixed_reflow_direction: values
                .get("fixed_reflow_direction")
                .and_then(|value| serde_json::from_value(value.clone()).ok()),
            fixed_text_reflow_direction: values
                .get("fixed_text_reflow_direction")
                .and_then(|value| serde_json::from_value(value.clone()).ok()),
            fixed_reflow_text_scale: values
                .get("fixed_reflow_text_scale")
                .and_then(serde_json::Value::as_u64)
                .and_then(|scale| u16::try_from(scale).ok())
                .filter(valid_fixed_reflow_text_scale)
                .or_else(|| {
                    values
                        .get("fixed_reflow_text_height")
                        .and_then(serde_json::Value::as_u64)
                        .and_then(|height| u8::try_from(height).ok())
                        .and_then(legacy_scan_text_height_scale)
                }),
            fixed_reflow_quality: values
                .get("fixed_reflow_quality")
                .and_then(|value| serde_json::from_value(value.clone()).ok()),
            fixed_text_reflow: switch("fixed_text_reflow"),
            fixed_reflow_text_height: None,
        }
        .normalized())
    }
}

fn valid_fixed_reflow_text_scale(scale: &u16) -> bool {
    (MIN_SCAN_REFLOW_TEXT_SCALE..=MAX_SCAN_REFLOW_TEXT_SCALE).contains(scale)
        && (*scale - MIN_SCAN_REFLOW_TEXT_SCALE) % SCAN_REFLOW_TEXT_SCALE_STEP == 0
}

pub(crate) fn legacy_scan_text_height_scale(height: u8) -> Option<u16> {
    ((24..=72).contains(&height) && (height - 24) % 8 == 0).then_some(u16::from(height) * 5 / 2)
}

pub(crate) fn valid_scan_gamma(value: &u16) -> bool {
    (SCAN_GAMMA_MIN..=SCAN_GAMMA_MAX).contains(value)
}

fn normalized_offset(value: f64) -> f32 {
    let limit = f64::from(MAX_FIXED_OFFSET);
    if value.is_finite() {
        value.clamp(-limit, limit) as f32
    } else {
        0.0
    }
}

fn valid_crop(rect: &PdfTextRect) -> bool {
    valid_page_rect(rect)
        && rect.x1 - rect.x0 >= MIN_CROP_SIZE
        && rect.y1 - rect.y0 >= MIN_CROP_SIZE
}

fn valid_page_rect(rect: &PdfTextRect) -> bool {
    rect.x0 >= 0.0
        && rect.x0 < rect.x1
        && rect.x1 <= 1.0
        && rect.y0 >= 0.0
        && rect.y0 < rect.y1
        && rect.y1 <= 1.0
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadingPosition {
    pub chapter: usize,
    #[serde(default)]
    pub page: usize,
    pub anchor: Option<Anchor>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct PinnedFixedView {
    pub(crate) preferences: FixedPreferences,
    pub(crate) viewport: [u32; 2],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) source_point: Option<[f64; 2]>,
    #[serde(default)]
    pub(crate) crop_snapshot: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) source_crop: Option<crate::fixed_text::PdfTextRect>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bookmark {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<i64>,
    #[serde(
        default,
        deserialize_with = "read_mark_chapter_title",
        skip_serializing_if = "Option::is_none"
    )]
    pub chapter_title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<i64>,
    pub label: String,
    pub position: ReadingPosition,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Highlight {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) updated_at: Option<i64>,
    #[serde(
        default,
        deserialize_with = "read_mark_chapter_title",
        skip_serializing_if = "Option::is_none"
    )]
    pub chapter_title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<i64>,
    #[serde(
        default,
        skip_serializing_if = "crate::highlight_style::HighlightStyle::is_default"
    )]
    pub style: crate::highlight_style::HighlightStyle,
    #[serde(
        default,
        skip_serializing_if = "crate::highlight_style::HighlightColor::is_default"
    )]
    pub color: crate::highlight_style::HighlightColor,
    pub selection: TextSelection,
    /// Optional user-edited quote shown in saved-mark lists and exports.
    /// The anchored selection text remains the authoritative source range.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edited_text: Option<String>,
    pub note: Option<String>,
}

/// Further pages of one saved selection, in reading order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HighlightPage {
    pub page: usize,
    pub bounds: Vec<PdfTextRect>,
    /// Start of this page in the shared quote, after the separating newline.
    pub text_offset: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PdfHighlight {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) updated_at: Option<i64>,
    #[serde(
        default,
        deserialize_with = "read_mark_chapter_title",
        skip_serializing_if = "Option::is_none"
    )]
    pub chapter_title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<i64>,
    #[serde(
        default,
        skip_serializing_if = "crate::highlight_style::HighlightStyle::is_default"
    )]
    pub style: crate::highlight_style::HighlightStyle,
    #[serde(
        default,
        skip_serializing_if = "crate::highlight_style::HighlightColor::is_default"
    )]
    pub color: crate::highlight_style::HighlightColor,
    pub page: usize,
    pub bounds: Vec<PdfTextRect>,
    pub text: String,
    /// Optional user-edited quote; geometry and `text` continue to represent the source selection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edited_text: Option<String>,
    pub note: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub continuation: Vec<HighlightPage>,
}

impl PdfHighlight {
    pub(crate) const MAX_PAGES: usize = 64;

    pub fn is_valid(&self) -> bool {
        let valid_bounds = |bounds: &[PdfTextRect]| {
            !bounds.is_empty()
                && bounds.len() <= MAX_PDF_HIGHLIGHT_BOUNDS
                && bounds.iter().all(valid_page_rect)
        };
        if !valid_bounds(&self.bounds)
            || self.text.trim().is_empty()
            || self.text.len() > MAX_HIGHLIGHT_TEXT_BYTES
            || self
                .edited_text
                .as_ref()
                .is_some_and(|text| text.trim().is_empty() || text.len() > MAX_HIGHLIGHT_TEXT_BYTES)
            || self
                .note
                .as_ref()
                .is_some_and(|note| note.len() > MAX_NOTE_BYTES)
            || self.continuation.len() >= Self::MAX_PAGES
        {
            return false;
        }
        let mut previous = (self.page, 0);
        for part in &self.continuation {
            if previous.0.checked_add(1) != Some(part.page)
                || part.text_offset <= previous.1 + 1
                || part.text_offset >= self.text.len()
                || !self.text.is_char_boundary(part.text_offset)
                || self.text.as_bytes()[part.text_offset - 1] != b'\n'
                || !valid_bounds(&part.bounds)
            {
                return false;
            }
            previous = (part.page, part.text_offset);
        }
        true
    }

    /// One slice per page, for highlighting and PDF annotation interchange.
    pub(crate) fn parts(&self) -> impl Iterator<Item = (usize, &[PdfTextRect], &str)> {
        std::iter::once((self.page, self.bounds.as_slice(), 0))
            .chain(
                self.continuation
                    .iter()
                    .map(|part| (part.page, part.bounds.as_slice(), part.text_offset)),
            )
            .enumerate()
            .filter_map(|(index, (page, bounds, start))| {
                let end = self
                    .continuation
                    .get(index)
                    .map_or(self.text.len(), |next| next.text_offset.saturating_sub(1));
                Some((page, bounds, self.text.get(start..end)?))
            })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReadingStatus {
    #[default]
    Unread,
    Reading,
    OnHold,
    Finished,
}

impl ReadingStatus {
    pub const ALL: [Self; 4] = [Self::Unread, Self::Reading, Self::OnHold, Self::Finished];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Unread => "Unread",
            Self::Reading => "Reading",
            Self::OnHold => "On hold",
            Self::Finished => "Finished",
        }
    }
}

fn read_status<'de, D: serde::Deserializer<'de>>(
    input: D,
) -> Result<Option<ReadingStatus>, D::Error> {
    let value = Option::<serde_json::Value>::deserialize(input)?;
    Ok(value.and_then(|value| serde_json::from_value(value).ok()))
}

fn read_percent<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Option<u8>, D::Error> {
    let value = Option::<serde_json::Value>::deserialize(input)?;
    Ok(value
        .and_then(|value| value.as_u64())
        .filter(|&number| number <= 100)
        .map(|number| number as u8))
}

fn read_fixed_page_count<'de, D: serde::Deserializer<'de>>(
    input: D,
) -> Result<Option<u32>, D::Error> {
    let value = Option::<serde_json::Value>::deserialize(input)?;
    Ok(value
        .and_then(|value| value.as_u64())
        .filter(|&count| (1..=10_000).contains(&count))
        .map(|count| count as u32))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum DictionaryFuzzySearch {
    #[default]
    Legacy,
    Inherit,
    Enabled,
    Disabled,
}

impl DictionaryFuzzySearch {
    fn is_legacy(&self) -> bool {
        *self == Self::Legacy
    }

    pub(crate) fn from_override(value: Option<bool>) -> Self {
        match value {
            None => Self::Inherit,
            Some(true) => Self::Enabled,
            Some(false) => Self::Disabled,
        }
    }

    pub(crate) fn override_for(self, old_word_forms: Option<bool>) -> Option<bool> {
        match self {
            Self::Legacy => old_word_forms,
            Self::Inherit => None,
            Self::Enabled => Some(true),
            Self::Disabled => Some(false),
        }
    }
}

/// A Page Browser grid is either adaptive or a saved 1–6 by 1–6 choice.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "[u8; 2]", into = "[u8; 2]")]
pub(crate) struct PageBrowserGrid {
    columns: u8,
    rows: u8,
}

impl PageBrowserGrid {
    pub(crate) fn new(columns: u8, rows: u8) -> Self {
        Self {
            columns: columns.clamp(1, 6),
            rows: rows.clamp(1, 6),
        }
    }

    pub(crate) fn dimensions(self) -> (u8, u8) {
        (self.columns, self.rows)
    }
}

impl From<[u8; 2]> for PageBrowserGrid {
    fn from([columns, rows]: [u8; 2]) -> Self {
        Self::new(columns, rows)
    }
}

impl From<PageBrowserGrid> for [u8; 2] {
    fn from(grid: PageBrowserGrid) -> Self {
        [grid.columns, grid.rows]
    }
}

/// How many thumbnails in each Page Browser row display a page number.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PageBrowserNumbers {
    None,
    RowStart,
    #[default]
    All,
}

impl PageBrowserNumbers {
    pub(crate) fn is_default(&self) -> bool {
        *self == Self::All
    }
}

/// The view used while browsing pages in KOReader's temporary page-flipping
/// mode. The ordinary reading view is restored when the mode ends.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PageFlipZoomMode {
    #[default]
    Page,
    Free,
    Width,
    Height,
    Content,
    ContentWidth,
    ContentHeight,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
pub(crate) struct PageFlippingPreferences {
    pub(crate) zoom_mode: PageFlipZoomMode,
    pub(crate) scroll: bool,
}

impl PageFlippingPreferences {
    pub(crate) fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// The parts of a book's saved data KOReader's Reset can forget.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ResetParts {
    /// Settings, progress, bookmarks, highlights and notes.
    pub(crate) settings: bool,
    pub(crate) cover: bool,
    pub(crate) metadata: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BookState {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) font_size_rendering: Option<crate::app::eager_typography::Mode>,
    /// The last text searched in this book, which the find box opens with
    /// (KOReader's `fulltext_search_last_search_text`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) last_search: Option<String>,
    /// When the reading status last changed (Unix seconds), for KOReader's
    /// "Book marked as finished" date.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) status_changed_at: Option<i64>,
    /// When the book was last opened (Unix seconds), shown in KOReader's
    /// History list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) last_read_at: Option<i64>,
    /// KOReader's "Remove from history": the book keeps its reading data but
    /// leaves Recently read until it is opened again.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) history_hidden: bool,
    /// KOReader's cover browser "Ignore cover image": the Library shows the
    /// file icon for this book.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) ignore_cover: bool,
    /// KOReader's cover browser "Ignore metadata": Library rows keep the file
    /// name for this book.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) ignore_metadata: bool,
    /// KOReader's per-book font-family fonts: a role key mapped to a font
    /// file for this book, or to nothing to turn that family off here.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) font_family_fonts: BTreeMap<String, Option<String>>,
    #[serde(default, skip_serializing_if = "hidden_flows::HiddenFlows::is_default")]
    pub(crate) hidden_flows: hidden_flows::HiddenFlows,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hide_nonlinear: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub highlight_style: Option<crate::highlight_style::HighlightStyle>,
    #[serde(
        default = "legacy_highlight_color",
        skip_serializing_if = "is_implicit_gray"
    )]
    pub highlight_color: Option<crate::highlight_style::HighlightColor>,
    pub id: u64,
    pub path: PathBuf,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(default)]
    size: u64,
    pub position: Option<ReadingPosition>,
    /// A per-book return point independent from the most recent reading position.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned_position: Option<ReadingPosition>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) pinned_fixed_view: Option<PinnedFixedView>,
    /// Normalized vertical positions for PDF pages previously viewed in
    /// continuous mode, matching KOReader's `page_positions` semantics.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) fixed_page_positions: BTreeMap<usize, f32>,
    /// User rating for this book, matching KOReader's 1–5 star summary field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) rating: Option<u8>,
    /// User-authored review, matching KOReader's summary note field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) review: Option<String>,
    /// Descriptive metadata explicitly imported from a fingerprint-matched
    /// KOReader sidecar. Publisher metadata remains untouched in the document.
    #[serde(
        default,
        skip_serializing_if = "crate::koreader_sidecar::SidecarDocumentProperties::is_empty"
    )]
    pub(crate) imported_document_properties: crate::koreader_sidecar::SidecarDocumentProperties,
    /// Optional Documents-relative image used as this book's Library cover.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) custom_cover_path: Option<PathBuf>,
    #[serde(
        default,
        deserialize_with = "read_percent",
        skip_serializing_if = "Option::is_none"
    )]
    pub(crate) reading_percent: Option<u8>,
    /// Last known bounded page total for fixed-page documents. Reflow page
    /// counts are layout-dependent and are not cached in this field.
    #[serde(
        default,
        deserialize_with = "read_fixed_page_count",
        skip_serializing_if = "Option::is_none"
    )]
    pub(crate) fixed_page_count: Option<u32>,
    /// Whole-book page total of a reflow book at its last save, as KOReader
    /// keeps `doc_pages` in the sidecar for its file browser. It follows the
    /// layout of that save and is shown only as a total.
    #[serde(
        default,
        deserialize_with = "read_fixed_page_count",
        skip_serializing_if = "Option::is_none"
    )]
    pub(crate) reflow_page_count: Option<u32>,
    #[serde(default, skip_serializing_if = "is_false")]
    file_deleted: bool,
    #[serde(
        default,
        deserialize_with = "read_status",
        skip_serializing_if = "Option::is_none"
    )]
    reading_status: Option<ReadingStatus>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub favorite: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub(crate) publisher_page_footer: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub(crate) publisher_page_margins: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) character_page_stride: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) top_status_header: Option<bool>,
    #[serde(default, skip_serializing_if = "BookIdentity::is_empty")]
    pub(crate) reading_identity: BookIdentity,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) page_browser_grid: Option<PageBrowserGrid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) page_browser_numbers: Option<PageBrowserNumbers>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) page_browser_toc_depth: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) page_browser_custom_toc_depth: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) book_map_toc_depth: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) book_map_custom_toc_depth: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) book_map_overview_toc_depth: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) book_map_overview_custom_toc_depth: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) book_map_flat: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) book_map_pages_per_row: Option<u8>,
    #[cfg(feature = "kindle")]
    #[serde(
        default,
        skip_serializing_if = "crate::app::page_turn_settings::Document::is_default"
    )]
    pub(crate) document_turns: crate::app::page_turn_settings::Document,
    #[serde(
        default,
        deserialize_with = "read_orientation",
        skip_serializing_if = "Option::is_none"
    )]
    pub(crate) screen_orientation: Option<crate::reading_controls::ReadingOrientation>,
    #[serde(default)]
    pub preferences: BookPreferences,
    #[serde(default)]
    pub fixed_preferences: FixedPreferences,
    /// Per-book browsing view used only while transient page flipping is on.
    #[serde(default, skip_serializing_if = "PageFlippingPreferences::is_default")]
    pub(crate) page_flipping: PageFlippingPreferences,
    #[serde(
        default,
        deserialize_with = "read_pdf_crop_seeds",
        skip_serializing_if = "crate::pdf_crop::Seeds::is_empty"
    )]
    pub(crate) pdf_crop_seeds: crate::pdf_crop::Seeds,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) preferred_dictionaries: Vec<PathBuf>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) excluded_dictionaries: Vec<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) dictionary_word_forms: Option<bool>,
    /// A per-book Wikipedia edition, matching KOReader's `wikipedia_language`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) wikipedia_language: Option<String>,
    #[serde(default, skip_serializing_if = "DictionaryFuzzySearch::is_legacy")]
    pub(crate) dictionary_fuzzy_search: DictionaryFuzzySearch,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "read_ocr_language"
    )]
    pub(crate) ocr_language: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "crate::book_menus::BookMenus::is_empty"
    )]
    pub(crate) menus: crate::book_menus::BookMenus,
    #[serde(default)]
    pub bookmarks: Vec<Bookmark>,
    #[serde(
        default,
        skip_serializing_if = "custom_contents::CustomContents::is_default"
    )]
    pub(crate) custom_contents: custom_contents::CustomContents,
    #[serde(default, skip_serializing_if = "is_false")]
    pub(crate) alternative_toc: bool,
    #[serde(
        default,
        skip_serializing_if = "contents_depths::ContentsDepths::is_default"
    )]
    pub(crate) contents_depths: contents_depths::ContentsDepths,
    #[serde(default)]
    pub highlights: Vec<Highlight>,
    #[serde(default)]
    pub pdf_highlights: Vec<PdfHighlight>,
    /// When enabled, saved highlights are synchronized into the original PDF.
    /// The default keeps source documents byte-for-byte unchanged.
    #[serde(default, skip_serializing_if = "is_false")]
    pub(crate) write_pdf_highlights: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) annotation_exchange_digest: Option<String>,
}

pub(crate) const BOOK_IDENTITY_FIELD_LIMIT: usize = 160;

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct BookIdentity {
    #[serde(
        default,
        deserialize_with = "read_book_identity_field",
        skip_serializing_if = "Option::is_none"
    )]
    pub(crate) title: Option<String>,
    #[serde(
        default,
        deserialize_with = "read_book_identity_field",
        skip_serializing_if = "Option::is_none"
    )]
    pub(crate) author: Option<String>,
}

impl BookIdentity {
    fn is_empty(&self) -> bool {
        self.title.is_none() && self.author.is_none()
    }
}

fn read_book_identity_field<'de, D: serde::Deserializer<'de>>(
    reader: D,
) -> Result<Option<String>, D::Error> {
    let value = serde_json::Value::deserialize(reader)?;
    Ok(value
        .as_str()
        .and_then(book_identity_field)
        .map(str::to_owned))
}

pub(crate) fn book_identity_field(input: &str) -> Option<&str> {
    let value = input.trim();
    (!value.is_empty()
        && value.chars().count() <= BOOK_IDENTITY_FIELD_LIMIT
        && !value.chars().any(char::is_control))
    .then_some(value)
}

fn read_ocr_language<'de, D: serde::Deserializer<'de>>(
    reader: D,
) -> Result<Option<String>, D::Error> {
    let value = serde_json::Value::deserialize(reader)?;
    Ok(value
        .as_str()
        .filter(|code| crate::ocr::valid_language_spec(code))
        .map(str::to_owned))
}

fn read_orientation<'de, D: serde::Deserializer<'de>>(
    reader: D,
) -> Result<Option<crate::reading_controls::ReadingOrientation>, D::Error> {
    let value = serde_json::Value::deserialize(reader)?;
    Ok(serde_json::from_value(value).ok())
}

fn read_pdf_crop_seeds<'de, D: serde::Deserializer<'de>>(
    reader: D,
) -> Result<crate::pdf_crop::Seeds, D::Error> {
    let value = serde_json::Value::deserialize(reader)?;
    Ok(serde_json::from_value(value).unwrap_or_default())
}

impl BookState {
    pub(crate) fn fixed_page_positions_are_valid(&self) -> bool {
        self.fixed_page_positions.len() <= MAX_FIXED_PAGE_POSITIONS
            && self.fixed_page_positions.iter().all(|(&page, point)| {
                page <= 1_000_000 && point.is_finite() && (0.0..=1.0).contains(point)
            })
    }

    pub(crate) fn remember_fixed_page_position(&mut self, page: usize, position: f32) -> bool {
        if page > 1_000_000 || !position.is_finite() || !(0.0..=1.0).contains(&position) {
            return false;
        }
        if position == 0.0 {
            return self.fixed_page_positions.remove(&page).is_some();
        }
        if !self.fixed_page_positions.contains_key(&page)
            && self.fixed_page_positions.len() >= MAX_FIXED_PAGE_POSITIONS
        {
            if let Some(farthest) = self
                .fixed_page_positions
                .keys()
                .max_by_key(|existing| (**existing).abs_diff(page))
                .copied()
            {
                self.fixed_page_positions.remove(&farthest);
            }
        }
        self.fixed_page_positions.insert(page, position) != Some(position)
    }

    fn new(entry: &LibraryBook, id: u64) -> Self {
        Self {
            font_size_rendering: None,
            last_search: None,
            status_changed_at: None,
            last_read_at: None,
            history_hidden: false,
            ignore_cover: false,
            ignore_metadata: false,
            font_family_fonts: BTreeMap::new(),
            highlight_style: None,
            hide_nonlinear: None,
            hidden_flows: Default::default(),
            highlight_color: None,
            id,
            path: entry.path.clone(),
            title: entry.title.clone(),
            author: entry.author.clone(),
            size: entry.size,
            position: None,
            pinned_position: None,
            pinned_fixed_view: None,
            fixed_page_positions: BTreeMap::new(),
            rating: None,
            review: None,
            imported_document_properties: Default::default(),
            custom_cover_path: None,
            reading_percent: None,
            fixed_page_count: None,
            reflow_page_count: None,
            file_deleted: false,
            reading_status: None,
            favorite: false,
            publisher_page_footer: false,
            publisher_page_margins: false,
            character_page_stride: None,
            top_status_header: None,
            reading_identity: BookIdentity::default(),
            page_browser_grid: None,
            page_browser_numbers: None,
            page_browser_toc_depth: None,
            page_browser_custom_toc_depth: None,
            book_map_toc_depth: None,
            book_map_custom_toc_depth: None,
            book_map_overview_toc_depth: None,
            book_map_overview_custom_toc_depth: None,
            book_map_flat: None,
            book_map_pages_per_row: None,
            #[cfg(feature = "kindle")]
            document_turns: Default::default(),
            screen_orientation: None,
            preferences: BookPreferences::default(),
            fixed_preferences: FixedPreferences::default(),
            page_flipping: PageFlippingPreferences::default(),
            pdf_crop_seeds: Default::default(),
            preferred_dictionaries: Vec::new(),
            excluded_dictionaries: Vec::new(),
            dictionary_word_forms: None,
            wikipedia_language: None,
            dictionary_fuzzy_search: DictionaryFuzzySearch::Legacy,
            ocr_language: None,
            menus: Default::default(),
            bookmarks: Vec::new(),
            custom_contents: Default::default(),
            alternative_toc: false,
            contents_depths: Default::default(),
            highlights: Vec::new(),
            pdf_highlights: Vec::new(),
            write_pdf_highlights: false,
            annotation_exchange_digest: None,
        }
    }

    pub fn status(&self) -> ReadingStatus {
        self.reading_status.unwrap_or_else(|| {
            if self.position.is_some() {
                ReadingStatus::Reading
            } else {
                ReadingStatus::Unread
            }
        })
    }

    pub(crate) fn explicit_status(&self) -> Option<ReadingStatus> {
        self.reading_status
    }

    pub fn set_status(&mut self, status: ReadingStatus) {
        if self.reading_status != Some(status) {
            self.status_changed_at = crate::mark_time::now();
        }
        self.reading_status = Some(status);
    }

    pub fn add_pdf_highlight(&mut self, highlight: PdfHighlight) -> io::Result<()> {
        if self.pdf_highlights.len() >= MAX_PDF_HIGHLIGHTS {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "This PDF reached its highlight limit",
            ));
        }
        if !highlight.is_valid() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "The PDF highlight is empty or too large",
            ));
        }
        self.pdf_highlights.push(highlight);
        Ok(())
    }
}

fn is_implicit_gray(color: &Option<crate::highlight_style::HighlightColor>) -> bool {
    color.is_some_and(|color| color == crate::highlight_style::HighlightColor::Gray)
}

fn legacy_highlight_color() -> Option<crate::highlight_style::HighlightColor> {
    Some(crate::highlight_style::HighlightColor::Gray)
}

fn is_false(value: &bool) -> bool {
    !*value
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Collection {
    pub name: String,
    #[serde(default)]
    book_ids: Vec<u64>,
    /// KOReader's collection sort; the saved order is the manual order.
    #[serde(default, skip_serializing_if = "CollectionSort::is_manual")]
    pub(crate) sort: CollectionSort,
    /// KOReader's connected folders: books found there join the collection.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) folders: Vec<PathBuf>,
    /// KOReader's default collection: "Open collections" goes straight to it.
    #[serde(default, skip_serializing_if = "is_false")]
    pub(crate) default: bool,
    /// KOReader's collection filters: hidden statuses (one bit per status in
    /// `ReadingStatus::ALL`) and one author.
    #[serde(default, skip_serializing_if = "is_zero_u8")]
    pub(crate) hidden_statuses: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) author: Option<String>,
    /// KOReader's series, language and keyword filters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) series: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) language: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) keyword: Option<String>,
    /// KOReader's connected folders can add only one file type (extension).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) folder_type: Option<String>,
}

fn is_zero_u8(value: &u8) -> bool {
    *value == 0
}

/// A book's saved keywords, one per line or comma.
pub(crate) fn book_keywords(book: &BookState) -> impl Iterator<Item = &str> {
    book.imported_document_properties
        .keywords
        .as_deref()
        .unwrap_or_default()
        .split(['\n', ','])
        .map(str::trim)
        .filter(|keyword| !keyword.is_empty())
}

/// How a collection lists its books (`filemanagercollection.lua` sort).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum CollectionSort {
    #[default]
    Manual,
    Title,
    Author,
    RecentlyRead,
    /// KOReader's percent order: most read first, unopened last.
    Progress,
    /// KOReader's series order: by series name, then number.
    Series,
    /// KOReader's rating order: highest rated first.
    Rating,
    /// KOReader's keywords order: by the first keyword.
    Keywords,
}

impl CollectionSort {
    pub(crate) const ALL: [Self; 8] = [
        Self::Manual,
        Self::Title,
        Self::Author,
        Self::RecentlyRead,
        Self::Progress,
        Self::Series,
        Self::Rating,
        Self::Keywords,
    ];

    fn is_manual(&self) -> bool {
        *self == Self::Manual
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Manual => "Manual order",
            Self::Title => "Title",
            Self::Author => "Author",
            Self::RecentlyRead => "Recently read",
            Self::Progress => "Reading progress",
            Self::Series => "Series",
            Self::Rating => "Rating",
            Self::Keywords => "Keywords",
        }
    }
}

impl Collection {
    pub fn book_ids(&self) -> &[u64] {
        &self.book_ids
    }

    pub fn contains(&self, id: u64) -> bool {
        self.book_ids.contains(&id)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BackupSummary {
    pub new_books: usize,
    pub existing_books: usize,
    pub bookmarks_added: usize,
    pub custom_chapters_added: usize,
    pub custom_flow_points_added: usize,
    pub highlights_added: usize,
    pub pdf_highlights_added: usize,
    pub notes_added: usize,
    pub timestamps_added: usize,
    pub duplicates: usize,
    pub skipped: usize,
    pub note_conflicts: usize,
    pub collections_added: usize,
    pub memberships_added: usize,
}

pub struct BackupImport {
    books: Vec<BookState>,
    collections: Vec<Collection>,
    page_browser_grid: Option<PageBrowserGrid>,
    requires_v2: bool,
    summary: BackupSummary,
}

impl BackupImport {
    pub fn summary(&self) -> BackupSummary {
        self.summary
    }
}

#[derive(Deserialize)]
struct SavedLibrary {
    version: u32,
    books: Vec<BookState>,
    #[serde(default)]
    collections: Vec<Collection>,
    #[serde(default)]
    page_browser_grid: Option<PageBrowserGrid>,
}

#[derive(Serialize)]
struct SavedLibraryRef<'a> {
    version: u32,
    books: &'a [BookState],
    collections: &'a [Collection],
    #[serde(skip_serializing_if = "Option::is_none")]
    page_browser_grid: Option<PageBrowserGrid>,
}

pub struct Library {
    /// KOReader's "Freeze last read date of finished books": reopening a
    /// finished book keeps its place in Recently read.
    pub(crate) freeze_finished: bool,
    root: PathBuf,
    original_root: PathBuf,
    state_path: PathBuf,
    state_version: std::cell::Cell<u32>,
    /// Exact bytes last loaded or successfully saved, used to prevent v2
    /// promotion and journal saves from overwriting a changed file.
    state_digest: std::cell::Cell<Option<[u8; 32]>>,
    #[cfg(feature = "kindle")]
    checked_v1_save: std::cell::Cell<bool>,
    books: Vec<LibraryBook>,
    recent: Vec<BookState>,
    collections: Vec<Collection>,
    page_browser_grid: Option<PageBrowserGrid>,
    truncated: bool,
    #[cfg(feature = "kindle")]
    live_metadata: live_metadata::Store,
}

#[cfg(feature = "kindle")]
pub(crate) enum V2RestoreBaseline {
    Existing { backup: PathBuf, digest: [u8; 32] },
    Absent,
}

impl Library {
    #[cfg(feature = "kindle")]
    pub(crate) fn v2_disk_baseline(&self) -> io::Result<Option<[u8; 32]>> {
        if self.state_version.get() == 2 {
            self.state_digest
                .get()
                .map(Some)
                .ok_or_else(|| invalid_state("The reader state has no verified disk baseline"))
        } else {
            Ok(None)
        }
    }
    /// Prepare an independently retained v1 backup before a v2 restore.
    /// Caller must hold the storage guard until the restore transaction ends.
    #[cfg(feature = "kindle")]
    pub(crate) fn prepare_v2_restore(
        &self,
        candidate: &[u8],
    ) -> io::Result<Option<V2RestoreBaseline>> {
        let header: serde_json::Value =
            serde_json::from_slice(candidate).map_err(io::Error::other)?;
        if self.state_version.get() != 1
            || header.get("version").and_then(serde_json::Value::as_u64) != Some(2)
        {
            return Ok(None);
        }
        raw_v2::decode(candidate)?;
        crate::reading_backup::require_no_pending(&self.state_path)?;
        let Some(expected) = self.state_digest.get() else {
            return match fs::symlink_metadata(&self.state_path) {
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    Ok(Some(V2RestoreBaseline::Absent))
                }
                Ok(_) => Err(invalid_state(
                    "A reader state appeared since the library was opened",
                )),
                Err(error) => Err(error),
            };
        };
        let prior = crate::reading_backup::read_state_strict(&self.state_path)?;
        if state_hash(&prior) != expected {
            return Err(invalid_state(
                "The reader state changed since it was loaded",
            ));
        }
        let backup = crate::reading_backup::retain_v1_state_backup(
            &self.state_path,
            &prior,
            validate_v1_state_bytes,
        )?;
        Ok(Some(V2RestoreBaseline::Existing {
            backup,
            digest: expected,
        }))
    }

    #[cfg(feature = "kindle")]
    pub(crate) fn require_checked_v1_save(&self, enabled: bool) {
        self.checked_v1_save.set(enabled);
    }

    fn v2_snapshot(&self) -> SavedLibrary {
        SavedLibrary {
            version: 2,
            books: self.recent.clone(),
            collections: self.collections.clone(),
            page_browser_grid: self.page_browser_grid,
        }
    }

    fn merge_v2_import(&self, import: &BackupImport) -> io::Result<(SavedLibrary, BackupSummary)> {
        raw_v2::merge_libraries(
            &self.v2_snapshot(),
            &SavedLibrary {
                version: 2,
                books: import.books.clone(),
                collections: import.collections.clone(),
                page_browser_grid: import.page_browser_grid,
            },
        )
    }

    pub(crate) fn has_raw_whitespace_state(&self, id: u64) -> bool {
        self.state(id).is_some_and(raw_v2::book_has_raw)
    }

    pub(crate) fn state_path(&self) -> &Path {
        &self.state_path
    }
    pub(crate) fn documents_path(&self) -> &Path {
        &self.original_root
    }

    pub(crate) fn canonical_documents_path(&self) -> &Path {
        &self.root
    }

    pub fn open(root: &Path, state_path: &Path) -> io::Result<Self> {
        let original_root = if root.is_absolute() {
            root.to_owned()
        } else {
            std::env::current_dir()?.join(root)
        };
        if !fs::symlink_metadata(&original_root)?.is_dir() {
            return Err(denied());
        }
        let (saved, state_digest) = load_library_state(state_path)?;
        #[cfg(feature = "kindle")]
        let live_metadata = live_metadata::Store::open(state_path, &saved.books);
        Ok(Self {
            root: original_root.canonicalize()?,
            original_root,
            state_path: state_path.to_owned(),
            state_version: std::cell::Cell::new(saved.version),
            state_digest: std::cell::Cell::new(state_digest),
            #[cfg(feature = "kindle")]
            checked_v1_save: std::cell::Cell::new(false),
            recent: saved.books,
            collections: saved.collections,
            page_browser_grid: saved.page_browser_grid,
            books: Vec::new(),
            truncated: false,
            freeze_finished: false,
            #[cfg(feature = "kindle")]
            live_metadata,
        })
    }

    pub fn scan(&mut self) -> io::Result<()> {
        if !fs::symlink_metadata(&self.root)?.is_dir() {
            return Err(denied());
        }
        let root_entries = fs::read_dir(&self.root)?;
        let mut dirs = vec![(PathBuf::new(), root_entries)];
        let mut seen = 0;
        let mut books = Vec::new();
        let mut truncated = false;
        let known_metadata = self.known_metadata();
        while let Some((relative, entries)) = dirs.last_mut() {
            let Some(entry) = entries.next() else {
                dirs.pop();
                continue;
            };
            if seen == MAX_SCAN_ENTRIES || books.len() == MAX_BOOKS {
                truncated = true;
                break;
            }
            seen += 1;
            let Ok(entry) = entry else { continue };
            if relative.as_os_str().is_empty()
                && entry.file_name().to_str().is_some_and(|name| {
                    matches!(name, ARCHIVE_CACHE_NAMESPACE | ARCHIVE_PREVIEW_NAMESPACE)
                })
            {
                continue;
            }
            let path = relative.join(entry.file_name());
            if !safe_path(&path) {
                continue;
            }
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                if has_extension(&path, "sdr") {
                    continue;
                }
                if path.components().count() < MAX_PATH_DEPTH {
                    if let Ok(entries) = fs::read_dir(entry.path()) {
                        dirs.push((path, entries));
                    }
                } else {
                    truncated = true;
                }
            } else if kind.is_file()
                && let Some(format) = DocumentFormat::for_path(&path)
            {
                let Ok(metadata) = entry.metadata() else {
                    continue;
                };
                if metadata.len() <= format.max_bytes() {
                    let size = metadata.len();
                    let saved = known_metadata
                        .get(path.as_path())
                        .filter(|state| state.size == size);
                    books.push(library_book(path, size, format, saved.copied()));
                }
            }
        }
        books.sort_by_cached_key(|book| (book.title.to_lowercase(), book.path.clone()));
        self.books = books;
        self.truncated = truncated;
        Ok(())
    }

    /// List one folder at a time. An empty Documents-relative path selects the library root.
    pub fn browse(&self, folder: &Path) -> io::Result<BrowseList> {
        self.browse_with_order(folder, FolderOrder::default())
    }

    pub(crate) fn browse_with_order(
        &self,
        folder: &Path,
        order: FolderOrder,
    ) -> io::Result<BrowseList> {
        let directory = fs::read_dir(self.browse_folder(folder)?)?;
        let known_metadata = self.known_metadata();
        let mut entries = Vec::new();
        let mut truncated = false;
        for (index, entry) in directory.enumerate() {
            if index == MAX_SCAN_ENTRIES {
                truncated = true;
                break;
            }
            let Ok(entry) = entry else { continue };
            let filename = entry.file_name();
            let Some(name) = filename.to_str() else {
                continue;
            };
            if folder.as_os_str().is_empty()
                && matches!(name, ARCHIVE_CACHE_NAMESPACE | ARCHIVE_PREVIEW_NAMESPACE)
            {
                continue;
            }
            let path = folder.join(&filename);
            if !safe_path(&path) {
                continue;
            }
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            let mut modified = None;
            let kind = if file_type.is_dir() && !has_extension(&path, "sdr") {
                if path.components().count() == MAX_PATH_DEPTH {
                    truncated = true;
                    continue;
                }
                BrowseKind::Folder
            } else if file_type.is_file() && !has_extension(&path, "sh") {
                let Ok(metadata) = entry.metadata() else {
                    continue;
                };
                if !metadata.is_file() {
                    continue;
                }
                let size = metadata.len();
                modified = metadata
                    .modified()
                    .ok()
                    .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                    .and_then(|time| i64::try_from(time.as_secs()).ok());
                match DocumentFormat::for_path(&path) {
                    Some(DocumentFormat::Mobi)
                        if has_extension(&path, "azw")
                            && crate::mobi::protected_kindle_header(&entry.path())
                                .unwrap_or(false) =>
                    {
                        BrowseKind::KindleProtected { size }
                    }
                    // Archive extensions must have a matching family signature.
                    Some(format) if !format.has_supported_signature(&path) => {
                        BrowseKind::Unavailable {
                            size,
                            too_large: false,
                        }
                    }
                    Some(format) if size <= format.max_bytes() => {
                        let saved = known_metadata
                            .get(path.as_path())
                            .filter(|state| state.size == size);
                        BrowseKind::Readable(library_book(
                            path.clone(),
                            size,
                            format,
                            saved.copied(),
                        ))
                    }
                    format => BrowseKind::Unavailable {
                        size,
                        too_large: format.is_some(),
                    },
                }
            } else {
                continue;
            };
            if entries.len() == MAX_BROWSE_ENTRIES {
                truncated = true;
                break;
            }
            entries.push(BrowseEntry {
                path,
                name: display_filename(name),
                kind,
                reading: FolderReading {
                    modified,
                    ..FolderReading::default()
                },
            });
        }
        let mut list = BrowseList { entries, truncated };
        list.sort(order, &self.recent);
        Ok(list)
    }

    pub(crate) fn browse_folder(&self, relative: &Path) -> io::Result<PathBuf> {
        let denied = || {
            io::Error::new(
                io::ErrorKind::PermissionDenied,
                "Choose a folder from the library",
            )
        };
        if (!relative.as_os_str().is_empty()
            && (!safe_path(relative)
                || relative.components().count() >= MAX_PATH_DEPTH
                || is_archive_cache_path(relative)
                || is_archive_preview_path(relative)))
            || !fs::symlink_metadata(&self.root)?.is_dir()
        {
            return Err(denied());
        }
        let mut absolute = self.root.clone();
        for component in relative.components() {
            let part = Path::new(component.as_os_str());
            if has_extension(part, "sdr") || part.to_string_lossy().chars().any(char::is_control) {
                return Err(denied());
            }
            absolute.push(part);
            if !fs::symlink_metadata(&absolute)?.is_dir() {
                return Err(denied());
            }
        }
        let verified = absolute.canonicalize()?;
        if !verified.starts_with(&self.root) {
            return Err(denied());
        }
        Ok(verified)
    }

    fn known_metadata(&self) -> HashMap<&Path, &BookState> {
        self.recent
            .iter()
            .rev()
            .map(|state| (state.path.as_path(), state))
            .collect()
    }

    pub fn entries(&self) -> &[LibraryBook] {
        &self.books
    }

    /// Use the same order and document availability as the folder picker.
    pub(crate) fn next_book_in_folder(
        &self,
        current: &LibraryBook,
        order: FolderOrder,
    ) -> io::Result<Option<LibraryBook>> {
        self.folder_book(current, FolderDirection::Next, order, false)
    }

    pub(crate) fn adjacent_book_in_folder(
        &self,
        current: &LibraryBook,
        direction: FolderDirection,
        order: FolderOrder,
    ) -> io::Result<Option<LibraryBook>> {
        self.folder_book(current, direction, order, true)
    }

    fn folder_book(
        &self,
        current: &LibraryBook,
        direction: FolderDirection,
        order: FolderOrder,
        skip_finished: bool,
    ) -> io::Result<Option<LibraryBook>> {
        if !order.supports_adjacent_files() {
            return Err(io::Error::other(
                "Choose a folder order other than Last read to move between files",
            ));
        }
        let path = current.library_path();
        let folder = path.parent().unwrap_or_else(|| Path::new(""));
        let mut entries = self.browse_with_order(folder, order)?.entries;
        if direction == FolderDirection::Previous {
            entries.reverse();
        }
        let possibly_finished: HashSet<_> = if skip_finished {
            self.recent
                .iter()
                .filter(|state| state.status() == ReadingStatus::Finished)
                .map(|state| (state.path.as_path(), state.size))
                .collect()
        } else {
            HashSet::new()
        };
        let next = entries
            .into_iter()
            .skip_while(|entry| entry.path != path)
            .skip(1)
            .filter_map(|entry| match entry.kind {
                BrowseKind::Readable(book) => Some(book),
                BrowseKind::Folder => {
                    let marker = entry.path.join("mimetype");
                    if crate::epub_members::is_folder_book(&marker) {
                        self.resolve(&marker).ok()
                    } else {
                        None
                    }
                }
                _ => None,
            })
            .find(|book| {
                // A different edition at a finished file's path is still readable.
                !possibly_finished.contains(&(book.path.as_path(), book.size))
                    || self
                        .identify(book)
                        .ok()
                        .and_then(|id| self.state(id))
                        .is_none_or(|state| state.status() != ReadingStatus::Finished)
            });
        Ok(next)
    }

    pub(crate) fn delete_book_file(&mut self, current: &LibraryBook, id: u64) -> io::Result<()> {
        if !current.can_delete_file() {
            return Err(io::Error::other(
                "This book is a folder. Manage it in Files.",
            ));
        }
        let path = self.absolute_path(&current.path)?;
        if self.identify(current)? != id {
            return Err(io::Error::other(
                "The file changed. Reopen it before deleting.",
            ));
        }
        fs::remove_file(path)?;
        self.books.retain(|entry| entry.path != current.path);
        if let Some(state) = self.recent.iter_mut().find(|state| state.id == id) {
            state.file_deleted = true;
        }
        Ok(())
    }

    /// Find the next numbered or named comic in the current folder's scanned entries.
    pub fn next_comic_in_folder(&self, current: &LibraryBook) -> Option<&LibraryBook> {
        if !current.format.is_comic() {
            return None;
        }
        let folder = current.path.parent()?;
        let current_name = current.path.file_name()?.to_str()?;
        self.books
            .iter()
            .filter(|book| book.format.is_comic() && book.path.parent() == Some(folder))
            .filter_map(|book| {
                let name = book.path.file_name()?.to_str()?;
                natural_cmp(name, current_name)
                    .is_gt()
                    .then_some((book, name))
            })
            .min_by(|(_, left), (_, right)| natural_cmp(left, right))
            .map(|(book, _)| book)
    }

    /// Case-folded substring filtering across titles, known authors, and file paths.
    pub fn matching<'a>(&'a self, query: &str) -> impl Iterator<Item = &'a LibraryBook> + use<'a> {
        let query = fold_search(query);
        self.books.iter().filter(move |book| {
            query
                .split_whitespace()
                .all(|word| book.searchable.contains(word))
        })
    }

    /// Parse metadata for one selected reflow document, leaving no book or storage handle open.
    pub fn metadata(&self, entry: &LibraryBook) -> io::Result<BookMetadata> {
        if !matches!(
            entry.format,
            DocumentFormat::Epub
                | DocumentFormat::Text
                | DocumentFormat::Html
                | DocumentFormat::Htmlz
                | DocumentFormat::Archive
                | DocumentFormat::Doc
                | DocumentFormat::Docx
                | DocumentFormat::Pptx
                | DocumentFormat::Xlsx
                | DocumentFormat::Xps
                | DocumentFormat::Odt
                | DocumentFormat::Chm
                | DocumentFormat::Markdown
                | DocumentFormat::Fb2
                | DocumentFormat::Fb3
                | DocumentFormat::Mobi
                | DocumentFormat::Rtf
                | DocumentFormat::Tcr
        ) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Choose a supported reflow document",
            ));
        }
        let path = self.absolute_path(&entry.path)?;
        let book = Book::open(&path).map_err(io::Error::other)?;
        Ok(BookMetadata {
            title: clean_metadata(&book.title),
            author: book
                .author
                .as_deref()
                .map(clean_metadata)
                .filter(|author| !author.is_empty()),
            series: book.series().to_vec(),
            has_cover: book.cover().is_some(),
            language: book.language.as_ref().map(ToString::to_string),
            supports_alternate_reflow_engine: !book.is_fixed_layout()
                && (entry.format.supports_alternate_reflow_engine()
                    || (entry.format == DocumentFormat::Epub && book.is_reflowable_epub())),
        })
    }

    pub fn scan_truncated(&self) -> bool {
        self.truncated
    }

    pub fn resolve(&self, path: &Path) -> io::Result<LibraryBook> {
        let relative = if path.is_absolute() {
            path.strip_prefix(&self.root)
                .or_else(|_| path.strip_prefix(&self.original_root))
                .map_err(|_| denied())?
        } else {
            path
        };
        let absolute = self.absolute_path(path)?;
        if is_archive_cache_path(relative) {
            let format = DocumentFormat::for_path(relative).ok_or_else(denied)?;
            let size = fs::metadata(&absolute)?.len();
            if size > format.max_bytes() {
                return Err(denied());
            }
            return Ok(library_book(relative.to_owned(), size, format, None));
        }
        let relative = absolute.strip_prefix(&self.root).map_err(|_| denied())?;
        let format = DocumentFormat::for_path(relative).ok_or_else(denied)?;
        let size = fs::metadata(&absolute)?.len();
        Ok(library_book(relative.to_owned(), size, format, None))
    }

    /// Return selectable supported documents in a ZIP or RAR. Preview paths are
    /// Reader-private keys and are never resolved as filesystem paths.
    pub(crate) fn archive_documents(
        &self,
        source: &LibraryBook,
    ) -> io::Result<Vec<ArchiveDocumentEntry>> {
        self.archive_documents_with_nested_zip(source, !is_archive_cache_path(&source.path))
    }

    pub(crate) fn archive_documents_with_nested_zip(
        &self,
        source: &LibraryBook,
        include_nested_zip: bool,
    ) -> io::Result<Vec<ArchiveDocumentEntry>> {
        if !matches!(
            source.format,
            DocumentFormat::Archive | DocumentFormat::RarArchive
        ) {
            return Err(denied());
        }
        let path = self.absolute_path(&source.path)?;
        let archive_id = self.identify(source)?;
        let entries = if source.format == DocumentFormat::RarArchive {
            crate::cbr::document_entries(&path, source.size)
                .map_err(io::Error::other)?
                .into_iter()
                .map(|entry| crate::loose::generic_zip::DocumentEntry {
                    index: entry.index,
                    name: entry.name,
                    format: entry.format,
                    size: entry.size,
                    too_large: entry.too_large,
                })
                .collect()
        } else {
            crate::loose::generic_zip::document_entries(
                File::open(&path)?,
                source.size,
                include_nested_zip,
            )
            .map_err(io::Error::other)?
        };
        let archive_root = Path::new(ARCHIVE_PREVIEW_NAMESPACE).join(format!("{archive_id:016x}"));
        Ok(entries
            .into_iter()
            .map(|mut entry| {
                entry.too_large |= entry.size > MAX_ARCHIVE_CACHE_BYTES;
                let path = archive_root.join(&entry.name);
                ArchiveDocumentEntry {
                    index: entry.index,
                    name: entry.name,
                    format: entry.format,
                    size: entry.size,
                    too_large: entry.too_large,
                    archive_root: archive_root.clone(),
                    preview: library_book(path, entry.size, entry.format, None),
                }
            })
            .collect())
    }

    /// Generic text ZIPs with one recognized document retain their established
    /// direct-open path. Mixed archives and every other supported format use
    /// the explicit member picker.
    pub(crate) fn archive_needs_document_picker(entries: &[ArchiveDocumentEntry]) -> bool {
        !entries.is_empty()
            && !(entries.len() == 1
                && matches!(
                    entries[0].format,
                    DocumentFormat::Text
                        | DocumentFormat::Html
                        | DocumentFormat::Markdown
                        | DocumentFormat::Fb2
                        | DocumentFormat::Rtf
                ))
    }

    /// Extract the explicitly selected archive member into Reader's private
    /// bounded cache. The logical path stays relative to Documents for normal
    /// progress identity, while the bytes never enter the Documents tree.
    pub(crate) fn extract_archive_document(
        &self,
        source: &LibraryBook,
        selected: &ArchiveDocumentEntry,
    ) -> io::Result<LibraryBook> {
        self.extract_archive_document_with_nested_zip(
            source,
            selected,
            !is_archive_cache_path(&source.path),
            &[],
        )
    }

    pub(crate) fn extract_archive_document_with_nested_zip(
        &self,
        source: &LibraryBook,
        selected: &ArchiveDocumentEntry,
        include_nested_zip: bool,
        active_archive_paths: &[PathBuf],
    ) -> io::Result<LibraryBook> {
        if !matches!(
            source.format,
            DocumentFormat::Archive | DocumentFormat::RarArchive
        ) || selected.too_large
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "The selected archive document is unsupported or too large",
            ));
        }
        let source_path = self.absolute_path(&source.path)?;
        let archive_id = self.identify(source)?;
        let preview_path = Path::new(ARCHIVE_PREVIEW_NAMESPACE)
            .join(format!("{archive_id:016x}"))
            .join(&selected.name);
        if selected.preview.path != preview_path
            || selected.preview.format != selected.format
            || selected.preview.size != selected.size
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "The selected archive entry no longer matches this archive",
            ));
        }
        let current = if source.format == DocumentFormat::RarArchive {
            crate::cbr::document_entries(&source_path, source.size)
                .map_err(io::Error::other)?
                .into_iter()
                .map(|entry| crate::loose::generic_zip::DocumentEntry {
                    index: entry.index,
                    name: entry.name,
                    format: entry.format,
                    size: entry.size,
                    too_large: entry.too_large,
                })
                .collect()
        } else {
            crate::loose::generic_zip::document_entries(
                File::open(&source_path)?,
                source.size,
                include_nested_zip,
            )
            .map_err(io::Error::other)?
        }
        .into_iter()
        .find(|entry| {
            entry.index == selected.index
                && entry.name == selected.name
                && entry.format == selected.format
                && entry.size == selected.size
                && !entry.too_large
        })
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "The selected archive entry changed while opening",
            )
        })?;

        let suffix = archive_cache_suffix(&selected.name, selected.format).ok_or_else(denied)?;
        let cache_dir = self.archive_cache_directory(archive_id, true)?;
        let relative = Path::new(ARCHIVE_CACHE_NAMESPACE)
            .join(format!("{archive_id:016x}"))
            .join(format!("entry-{:05}{suffix}", selected.index));
        let target = cache_dir.join(format!("entry-{:05}{suffix}", selected.index));
        // A nested archive is itself stored inside the parent archive's cache
        // directory. Keep that source alive until the selected child has been
        // copied, even if no recent-book row references it yet.
        let mut protected_cache_ids = HashSet::new();
        protected_cache_ids.extend(archive_cache_id(&source.path));
        protected_cache_ids.extend(
            active_archive_paths
                .iter()
                .filter_map(|path| archive_cache_id(path)),
        );
        self.prune_archive_cache(&target, selected.size, &protected_cache_ids)?;

        let mut temporary = None;
        let mut output = None;
        for attempt in 0..16_u8 {
            let path = cache_dir.join(format!(
                ".extract-{}-{:05}-{attempt}.tmp",
                std::process::id(),
                selected.index
            ));
            match File::options().write(true).create_new(true).open(&path) {
                Ok(file) => {
                    temporary = Some(path);
                    output = Some(file);
                    break;
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error),
            }
        }
        let temporary = temporary.ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::AlreadyExists,
                "Reader could not reserve a temporary archive-cache file",
            )
        })?;
        let mut output = Some(output.expect("a reserved archive-cache path has an open file"));
        let result = (|| {
            let copied = if source.format == DocumentFormat::RarArchive {
                let rar_entry = crate::cbr::RarDocumentEntry {
                    index: current.index,
                    name: current.name.clone(),
                    format: current.format,
                    size: current.size,
                    too_large: current.too_large,
                };
                crate::cbr::copy_document_entry(
                    &source_path,
                    source.size,
                    &rar_entry,
                    output
                        .take()
                        .expect("RAR extraction owns its temporary file"),
                )
                .map_err(io::Error::other)?
            } else {
                let output = output
                    .as_mut()
                    .expect("ZIP extraction retains its temporary file");
                let copied = crate::loose::generic_zip::copy_document_entry(
                    File::open(&source_path)?,
                    source.size,
                    &current,
                    output,
                )
                .map_err(io::Error::other)?;
                output.sync_all()?;
                copied
            };
            if copied != selected.size || self.identify(source)? != archive_id {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "The source archive changed while Reader copied its document",
                ));
            }
            fs::rename(&temporary, &target)
        })();
        drop(output);
        if let Err(error) = result {
            let _ = fs::remove_file(&temporary);
            return Err(error);
        }
        let metadata = fs::symlink_metadata(&target)?;
        if !metadata.is_file()
            || metadata.file_type().is_symlink()
            || metadata.len() != selected.size
        {
            let _ = fs::remove_file(&target);
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "The private archive cache entry failed verification",
            ));
        }
        let mut book = library_book(relative, selected.size, selected.format, None);
        book.title = Path::new(&selected.name).file_stem().map_or_else(
            || "Untitled book".to_owned(),
            |name| display_filename(&name.to_string_lossy()),
        );
        book.searchable = search_key(&book.title, None, &book.path);
        Ok(book)
    }

    fn archive_cache_directory(&self, archive_id: u64, create: bool) -> io::Result<PathBuf> {
        let data = self.state_path.parent().unwrap_or(&self.original_root);
        let root = data.join("reader-archive-cache");
        if create {
            match fs::symlink_metadata(&root) {
                Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => {}
                Ok(_) => return Err(denied()),
                Err(error) if error.kind() == io::ErrorKind::NotFound => fs::create_dir(&root)?,
                Err(error) => return Err(error),
            }
        }
        let root_metadata = fs::symlink_metadata(&root)?;
        if !root_metadata.is_dir() || root_metadata.file_type().is_symlink() {
            return Err(denied());
        }
        let directory = root.join(format!("{archive_id:016x}"));
        if create {
            match fs::symlink_metadata(&directory) {
                Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => {}
                Ok(_) => return Err(denied()),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    fs::create_dir(&directory)?
                }
                Err(error) => return Err(error),
            }
        }
        let directory_metadata = fs::symlink_metadata(&directory)?;
        if !directory_metadata.is_dir() || directory_metadata.file_type().is_symlink() {
            return Err(denied());
        }
        Ok(directory)
    }

    fn prune_archive_cache(
        &self,
        replacing: &Path,
        incoming: u64,
        protected_cache_ids: &HashSet<u64>,
    ) -> io::Result<()> {
        let data = self.state_path.parent().unwrap_or(&self.original_root);
        let root = data.join("reader-archive-cache");
        match fs::symlink_metadata(&root) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error),
            Ok(metadata) if !metadata.is_dir() || metadata.file_type().is_symlink() => {
                return Err(denied());
            }
            Ok(_) => {}
        }
        let referenced = self
            .recent
            .iter()
            .filter_map(|state| archive_cache_id(&state.path))
            .collect::<HashSet<_>>();
        let replacing_id = archive_cache_id_from_path(replacing);
        let mut total = 0_u64;
        for entry in fs::read_dir(&root)? {
            let entry = entry?;
            let metadata = entry.file_type()?;
            if metadata.is_symlink() || !metadata.is_dir() {
                continue;
            }
            let name = entry.file_name();
            let Some(id) = name
                .to_str()
                .and_then(|name| u64::from_str_radix(name, 16).ok())
            else {
                continue;
            };
            if !referenced.contains(&id)
                && Some(id) != replacing_id
                && !protected_cache_ids.contains(&id)
            {
                fs::remove_dir_all(entry.path())?;
                continue;
            }
            let files = fs::read_dir(entry.path())?;
            for file in files {
                let file = file?;
                let file_type = file.file_type()?;
                if file_type.is_file() && !file_type.is_symlink() {
                    let size = file.metadata()?.len();
                    if Some(id) == replacing_id {
                        if file.path() != replacing {
                            if referenced.contains(&id) {
                                total = total.saturating_add(size);
                            } else {
                                fs::remove_file(file.path())?;
                            }
                        }
                    } else if referenced.contains(&id) || protected_cache_ids.contains(&id) {
                        total = total.saturating_add(size);
                    }
                }
            }
        }
        let used = total.saturating_add(incoming);
        if used > MAX_ARCHIVE_CACHE_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::OutOfMemory,
                format!(
                    "The private archive cache is limited to {} MiB; remove old reading data before opening this entry",
                    MAX_ARCHIVE_CACHE_BYTES / (1024 * 1024)
                ),
            ));
        }
        Ok(())
    }

    /// A chapter selected inside an extracted publication shares the full book's
    /// illustrations, links, bookmarks and position. Unlisted HTML stays standalone.
    pub fn publication_for_chapter(
        &self,
        entry: &LibraryBook,
    ) -> Option<(LibraryBook, usize, String)> {
        if entry.format != DocumentFormat::Html {
            return None;
        }
        let folder = entry
            .path
            .ancestors()
            .skip(1)
            .find(|p| crate::epub_members::is_epub_path(p))?;
        let name = entry.path.strip_prefix(folder).ok()?.to_str()?;
        let marker = self.resolve(&folder.join("mimetype")).ok()?;
        let book = Book::open(&self.absolute_path(&marker.path).ok()?).ok()?;
        let chapter = book.chapter_index(name)?;
        Some((marker, chapter, name.to_owned()))
    }

    /// Canonical Documents root for descriptor-relative, read-only verification.
    #[cfg(feature = "kindle")]
    pub(crate) fn verification_root(&self) -> &Path {
        &self.root
    }

    pub fn absolute_path(&self, path: &Path) -> io::Result<PathBuf> {
        let relative = if path.is_absolute() {
            path.strip_prefix(&self.root)
                .or_else(|_| path.strip_prefix(&self.original_root))
                .map_err(|_| denied())?
        } else {
            path
        };
        if !safe_path(relative) {
            return Err(denied());
        }
        if is_archive_cache_path(relative) {
            return self.archive_cache_absolute_path(relative);
        }
        if is_archive_preview_path(relative) {
            return Err(denied());
        }
        let format = DocumentFormat::for_path(relative).ok_or_else(|| {
            if has_extension(relative, "kfx") {
                io::Error::new(
                    io::ErrorKind::Unsupported,
                    "Kindle KFX files open in the Kindle Library.",
                )
            } else {
                denied()
            }
        })?;
        let mut absolute = self.root.clone();
        let mut components = relative.components().peekable();
        while let Some(component) = components.next() {
            absolute.push(component.as_os_str());
            let metadata = fs::symlink_metadata(&absolute)?;
            if components.peek().is_some() {
                if !metadata.is_dir() {
                    return Err(denied());
                }
            } else if !metadata.is_file() {
                return Err(denied());
            } else if metadata.len() > format.max_bytes() {
                if format == DocumentFormat::Mobi
                    && crate::mobi::protected_kindle_header(&absolute).unwrap_or(false)
                {
                    return Err(io::Error::other(crate::mobi::MobiError::Protected));
                }
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!(
                        "This document exceeds the {} MiB limit for its format",
                        format.max_bytes() / (1024 * 1024)
                    ),
                ));
            }
        }
        let verified = absolute.canonicalize()?;
        if !verified.starts_with(&self.root) {
            return Err(denied());
        }
        Ok(verified)
    }

    fn archive_cache_absolute_path(&self, relative: &Path) -> io::Result<PathBuf> {
        let suffix = relative
            .strip_prefix(ARCHIVE_CACHE_NAMESPACE)
            .map_err(|_| denied())?;
        if !safe_path(suffix) {
            return Err(denied());
        }
        let data = self.state_path.parent().unwrap_or(&self.original_root);
        let root = data.join("reader-archive-cache");
        let root_metadata = fs::symlink_metadata(&root)?;
        if !root_metadata.is_dir() || root_metadata.file_type().is_symlink() {
            return Err(denied());
        }
        let canonical_root = root.canonicalize()?;
        let mut absolute = root;
        let mut components = suffix.components().peekable();
        while let Some(component) = components.next() {
            absolute.push(component.as_os_str());
            let metadata = fs::symlink_metadata(&absolute)?;
            if metadata.file_type().is_symlink()
                || (components.peek().is_some() && !metadata.is_dir())
                || (components.peek().is_none() && !metadata.is_file())
            {
                return Err(denied());
            }
        }
        let verified = absolute.canonicalize()?;
        if !verified.starts_with(&canonical_root) {
            return Err(denied());
        }
        let format = DocumentFormat::for_path(relative).ok_or_else(denied)?;
        if fs::metadata(&verified)?.len() > format.max_bytes() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "The cached archive document exceeds Reader's size limit",
            ));
        }
        Ok(verified)
    }

    /// KOReader keeps metadata for books sharing a stem in one directory, with one file per format.
    pub(crate) fn nearby_koreader_metadata(&self, path: &Path) -> io::Result<Option<PathBuf>> {
        let book = self.absolute_path(path)?;
        let Some(extension) = book.extension().and_then(|ext| ext.to_str()) else {
            return Ok(None);
        };
        let directory = book.with_extension("sdr");
        match fs::symlink_metadata(&directory) {
            Ok(dir) if dir.is_dir() => {}
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(err) => return Err(err),
            Ok(_) => return Err(denied()),
        }
        let metadata = directory.join(format!("metadata.{extension}.lua"));
        match fs::symlink_metadata(&metadata) {
            Ok(file) if file.is_file() => Ok(Some(metadata)),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(err) => Err(err),
            Ok(_) => Err(denied()),
        }
    }

    /// Fingerprint a file or a validated archive index, independent of its library path.
    pub fn identify(&self, entry: &LibraryBook) -> io::Result<u64> {
        let path = self.absolute_path(&entry.path)?;
        let file = File::open(&path)?;
        let size = file.metadata()?.len();
        let format = DocumentFormat::for_path(&entry.path)
            .filter(|format| *format == entry.format)
            .ok_or_else(denied)?;
        if size != entry.size || size > format.max_bytes() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "The document changed while opening",
            ));
        }
        if format == DocumentFormat::Pdf && size <= crate::pdf_annotations::MAX_OUTPUT_BYTES as u64
        {
            let mut input = file;
            let tail_size = size.min(64 * 1024);
            input.seek(SeekFrom::End(-(tail_size as i64)))?;
            let mut tail = Vec::with_capacity(tail_size as usize);
            input.read_to_end(&mut tail)?;
            if let Some(identity) = crate::pdf_annotations::identity_marker_in_tail(&tail) {
                return Ok(identity);
            }
            input.seek(SeekFrom::Start(0))?;
            return fingerprint(input, size, format.tag(), size);
        }
        if format == DocumentFormat::Cbr {
            return crate::cbr::Cbr::open(&path)
                .map(|comic| comic.identity())
                .map_err(io::Error::other);
        }
        if format == DocumentFormat::RarArchive {
            return crate::cbr::archive_identity(&path).map_err(io::Error::other);
        }
        if crate::epub_members::is_folder_book(&entry.path) {
            return crate::epub_members::folder_identity(&path);
        }
        if format == DocumentFormat::Epub {
            let archive = crate::epub_zip::open(file, size).map_err(io::Error::other)?;
            let (input, offset) = archive.zip.into_inner().original_directory()?;
            return fingerprint(input, size, format.tag(), size - offset);
        }
        if format != DocumentFormat::Cbz {
            return fingerprint(file, size, format.tag(), size);
        }
        let mut input = BufReader::new(file);
        let entries = check_zip_directory(&mut input, size).map_err(io::Error::other)?;
        let archive = ZipArchive::new(input).map_err(io::Error::other)?;
        if archive.len() != entries {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "The EPUB archive has duplicate entries",
            ));
        }
        let directory = archive.central_directory_start();
        let bytes_to_hash = size.checked_sub(directory).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "The EPUB ZIP directory moved while opening",
            )
        })?;
        let mut input = archive.into_inner();
        input.seek(SeekFrom::Start(directory))?;
        fingerprint(input, size, format.tag(), bytes_to_hash)
    }

    pub fn state(&self, id: u64) -> Option<&BookState> {
        self.recent.iter().find(|state| state.id == id)
    }

    pub(crate) fn state_for_path(&self, path: &Path, size: u64) -> Option<&BookState> {
        self.recent
            .iter()
            .find(|state| state.path == path && state.size == size && !state.file_deleted)
    }

    /// Return a fully translated clone; the caller commits only after a safe open.
    #[cfg(feature = "kindle")]
    pub(crate) fn migrated_odt_state(
        &self,
        id: u64,
        book: &Book,
    ) -> crate::Result<Option<BookState>> {
        let Some(state) = self.state(id).filter(|_| book.has_split_odt()) else {
            return Ok(None);
        };
        odt_migration::translate(state, book)
    }

    #[cfg(feature = "kindle")]
    pub(crate) fn state_mut(&mut self, id: u64) -> Option<&mut BookState> {
        self.recent.iter_mut().find(|state| state.id == id)
    }

    /// Refresh the cached size after an explicitly enabled in-place PDF annotation update.
    pub(crate) fn update_pdf_size(&mut self, entry: &mut LibraryBook, id: u64) -> io::Result<()> {
        let path = self.absolute_path(&entry.path)?;
        let size = fs::metadata(path)?.len();
        let state = self
            .recent
            .iter_mut()
            .find(|state| state.id == id && state.path == entry.path)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "Book is not tracked"))?;
        state.size = size;
        state.file_deleted = false;
        for book in &mut self.books {
            if book.path == entry.path {
                book.size = size;
            }
        }
        entry.size = size;
        Ok(())
    }

    /// Save explicitly imported KOReader document properties and refresh any
    /// currently cached library row for the same book.
    pub(crate) fn apply_imported_document_properties(
        &mut self,
        id: u64,
        incoming: &crate::koreader_sidecar::SidecarDocumentProperties,
    ) -> io::Result<()> {
        if !incoming.is_valid() || incoming.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "KOReader document properties are empty or invalid",
            ));
        }
        let state = self
            .recent
            .iter_mut()
            .find(|state| state.id == id)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "Book is not tracked"))?;
        if !state.imported_document_properties.is_valid() {
            state.imported_document_properties = Default::default();
        }
        state.imported_document_properties.merge_present(incoming);
        let path = state.path.clone();
        let title = state
            .imported_document_properties
            .title
            .as_deref()
            .filter(|title| !title.trim().is_empty())
            .map(clean_metadata)
            .unwrap_or_else(|| state.title.clone());
        let author = state
            .imported_document_properties
            .authors
            .as_deref()
            .filter(|author| !author.trim().is_empty())
            .map(clean_metadata)
            .or_else(|| state.author.clone());
        for book in self.books.iter_mut().filter(|book| book.path == path) {
            book.title.clone_from(&title);
            book.author.clone_from(&author);
            book.searchable = search_key(&book.title, book.author.as_deref(), &book.path);
        }
        Ok(())
    }

    /// KOReader's per-book Reset: forget the chosen parts of the saved state.
    /// Collections and favourites live outside the book's settings and stay.
    pub(crate) fn reset_book(
        &mut self,
        entry: &LibraryBook,
        id: u64,
        parts: ResetParts,
    ) -> io::Result<()> {
        let index = self
            .recent
            .iter()
            .position(|state| state.id == id)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "Book is not tracked"))?;
        if parts.settings {
            let old = &self.recent[index];
            let mut fresh = BookState::new(entry, id);
            fresh.custom_cover_path = old.custom_cover_path.clone();
            fresh.imported_document_properties = old.imported_document_properties.clone();
            fresh.favorite = old.favorite;
            self.recent[index] = fresh;
        }
        if parts.cover {
            self.recent[index].custom_cover_path = None;
        }
        if parts.metadata {
            self.set_document_properties(id, Default::default())?;
        }
        Ok(())
    }

    /// Replace Reader's per-book descriptive metadata without writing to the
    /// publication or its KOReader sidecar. Empty fields are valid and remove
    /// the corresponding Reader override.
    pub(crate) fn set_document_properties(
        &mut self,
        id: u64,
        properties: crate::koreader_sidecar::SidecarDocumentProperties,
    ) -> io::Result<()> {
        if !properties.is_valid() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Book information contains an invalid or oversized field",
            ));
        }
        let state = self
            .recent
            .iter_mut()
            .find(|state| state.id == id)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "Book is not tracked"))?;
        state.imported_document_properties = properties;
        let path = state.path.clone();
        let title = state
            .imported_document_properties
            .title
            .as_deref()
            .filter(|title| !title.trim().is_empty())
            .map(clean_metadata)
            .unwrap_or_else(|| state.title.clone());
        let author = state
            .imported_document_properties
            .authors
            .as_deref()
            .filter(|author| !author.trim().is_empty())
            .map(clean_metadata)
            .or_else(|| state.author.clone());
        for book in self.books.iter_mut().filter(|book| book.path == path) {
            book.title.clone_from(&title);
            book.author.clone_from(&author);
            book.searchable = search_key(&book.title, book.author.as_deref(), &book.path);
        }
        Ok(())
    }

    /// Save an optional per-book cover chosen from a bounded image in Documents.
    /// Paths are stored relative to the canonical Documents root.
    pub(crate) fn set_custom_cover(&mut self, id: u64, path: Option<PathBuf>) -> io::Result<()> {
        let path = path
            .map(|path| {
                let absolute = self.absolute_path(&path)?;
                let relative = absolute
                    .strip_prefix(&self.root)
                    .map_err(|_| denied())?
                    .to_owned();
                let format = DocumentFormat::for_path(&relative).ok_or_else(denied)?;
                if !format.is_image() {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "Choose an image file for the book cover",
                    ));
                }
                Ok(relative)
            })
            .transpose()?;
        let state = self
            .recent
            .iter_mut()
            .find(|state| state.id == id)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "Book is not tracked"))?;
        state.custom_cover_path = path;
        Ok(())
    }

    pub(crate) fn custom_cover_path(&self, id: u64) -> Option<&Path> {
        self.state(id)?.custom_cover_path.as_deref()
    }

    pub(crate) fn custom_cover_id_for(&self, entry: &LibraryBook) -> Option<u64> {
        self.recent
            .iter()
            .find(|state| {
                state.path == entry.path
                    && state.size == entry.size
                    && !state.file_deleted
                    && state.custom_cover_path.is_some()
            })
            .map(|state| state.id)
    }

    pub fn recents(&self) -> &[BookState] {
        &self.recent
    }

    /// Filter out organization-only records that have never recorded a reading position.
    pub fn recently_read(&self) -> impl Iterator<Item = &BookState> {
        self.recent
            .iter()
            .filter(|book| book.position.is_some() && !book.file_deleted && !book.history_hidden)
    }

    /// KOReader's History: every book with a reading position that was not removed from history, deleted files
    /// included (KOReader dims them).
    pub(crate) fn history(&self) -> impl Iterator<Item = &BookState> {
        self.recent
            .iter()
            .filter(|book| book.position.is_some() && !book.history_hidden)
    }

    /// The book's file was deleted in Reader or is no longer where Reader last saw it.
    pub(crate) fn history_file_missing(&self, book: &BookState) -> bool {
        book.file_deleted
            || self
                .absolute_path(&book.path)
                .map_or(true, |path| !path.exists())
    }

    /// KOReader's `clearMissing`: remove the books whose files are gone from History; their reading data stays.
    pub(crate) fn clear_missing_history(&mut self) -> usize {
        let missing = self
            .history()
            .filter(|book| self.history_file_missing(book))
            .map(|book| book.id)
            .collect::<Vec<_>>();
        for id in &missing {
            if let Some(state) = self.state_mut(*id) {
                state.history_hidden = true;
            }
        }
        missing.len()
    }

    pub fn favorites(&self) -> impl Iterator<Item = &BookState> {
        self.recent.iter().filter(|book| book.favorite)
    }

    /// Create or relocate metadata for a book without changing the reading order in Recents.
    pub fn track(&mut self, entry: &LibraryBook, id: u64) -> &mut BookState {
        if let Some(index) = self.recent.iter().position(|book| book.id == id) {
            let book = &mut self.recent[index];
            book.path.clone_from(&entry.path);
            book.size = entry.size;
            book.file_deleted = false;
            return book;
        }
        self.recent.push(BookState::new(entry, id));
        self.recent.last_mut().unwrap()
    }

    pub fn remember(&mut self, entry: &LibraryBook, id: u64, title: &str) -> &mut BookState {
        let title = clean_metadata(title);
        let title = if title.is_empty() {
            entry.title.clone()
        } else {
            title
        };
        let prior = self.recent.iter().position(|item| item.id == id);
        let frozen = self.freeze_finished
            && prior.is_some_and(|index| self.recent[index].status() == ReadingStatus::Finished);
        let mut state = prior
            .map(|index| self.recent.remove(index))
            .unwrap_or_else(|| BookState::new(entry, id));
        let display_title = state
            .imported_document_properties
            .title
            .as_deref()
            .filter(|title| !title.trim().is_empty())
            .map(clean_metadata)
            .unwrap_or_else(|| title.clone());
        let display_author = state
            .imported_document_properties
            .authors
            .as_deref()
            .filter(|author| !author.trim().is_empty())
            .map(clean_metadata)
            .or_else(|| state.author.clone());
        if (prior.is_none() || state.path != entry.path || state.title != title)
            && let Some(book) = self.books.iter_mut().find(|book| book.path == entry.path)
        {
            book.title.clone_from(&display_title);
            book.author.clone_from(&display_author);
            book.searchable = search_key(&book.title, book.author.as_deref(), &book.path);
        }
        state.path.clone_from(&entry.path);
        state.title = title;
        state.size = entry.size;
        state.file_deleted = false;
        state.history_hidden = false;
        if frozen {
            let index = prior.unwrap_or(0).min(self.recent.len());
            self.recent.insert(index, state);
            return &mut self.recent[index];
        }
        state.last_read_at = crate::mark_time::now().or(state.last_read_at);
        self.recent.insert(0, state);
        &mut self.recent[0]
    }

    #[cfg(feature = "kindle")]
    pub(crate) fn cache_author(&mut self, id: u64, author: Option<&str>) {
        let Some(state) = self.recent.iter_mut().find(|book| book.id == id) else {
            return;
        };
        let author = author.map(clean_metadata).filter(|value| !value.is_empty());
        if state.author != author {
            state.author.clone_from(&author);
        }
        let display_author = state
            .imported_document_properties
            .authors
            .as_deref()
            .filter(|author| !author.trim().is_empty())
            .map(clean_metadata)
            .or_else(|| author.clone());
        if let Some(entry) = self.books.iter_mut().find(|entry| entry.path == state.path)
            && entry.author != display_author
        {
            entry.author = display_author;
            entry.searchable = search_key(&entry.title, entry.author.as_deref(), &entry.path);
        }
    }

    pub fn collections(&self) -> &[Collection] {
        &self.collections
    }

    pub fn collection(&self, name: &str) -> Option<&Collection> {
        collection_index(&self.collections, name).map(|index| &self.collections[index])
    }

    pub fn create_collection(&mut self, name: &str) -> io::Result<()> {
        let name = collection_name(name)?;
        if self.collection(name).is_some() {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "A collection already uses that name",
            ));
        }
        if self.collections.len() >= MAX_COLLECTIONS {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Reader reached its collection limit",
            ));
        }
        self.collections.push(Collection {
            name: name.to_owned(),
            book_ids: Vec::new(),
            sort: CollectionSort::Manual,
            folders: Vec::new(),
            default: false,
            hidden_statuses: 0,
            author: None,
            series: None,
            language: None,
            keyword: None,
            folder_type: None,
        });
        Ok(())
    }

    pub fn rename_collection(&mut self, old: &str, new: &str) -> io::Result<bool> {
        let name = collection_name(new)?;
        let index = collection_index(&self.collections, old).ok_or_else(collection_missing)?;
        if collection_index(&self.collections, name).is_some_and(|existing| existing != index) {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "A collection already uses that name",
            ));
        }
        let collection = &mut self.collections[index];
        if collection.name == name {
            return Ok(false);
        }
        collection.name = name.to_owned();
        Ok(true)
    }

    /// The collection's books in its chosen order.
    pub(crate) fn collection_books(&self, name: &str) -> Vec<&BookState> {
        let Some(collection) = self.collection(name) else {
            return Vec::new();
        };
        let mut books: Vec<&BookState> = collection
            .book_ids
            .iter()
            .filter_map(|id| self.state(*id))
            .filter(|book| {
                let bit = ReadingStatus::ALL
                    .iter()
                    .position(|status| *status == book.status())
                    .map_or(0, |index| 1u8 << index);
                let properties = &book.imported_document_properties;
                collection.hidden_statuses & bit == 0
                    && collection
                        .author
                        .as_ref()
                        .is_none_or(|author| book.author.as_ref() == Some(author))
                    && collection
                        .series
                        .as_ref()
                        .is_none_or(|series| properties.series.as_ref() == Some(series))
                    && collection
                        .language
                        .as_ref()
                        .is_none_or(|language| properties.language.as_ref() == Some(language))
                    && collection.keyword.as_ref().is_none_or(|keyword| {
                        book_keywords(book).any(|candidate| candidate == keyword)
                    })
            })
            .collect();
        match collection.sort {
            CollectionSort::Manual => {}
            CollectionSort::Title => books.sort_by_cached_key(|book| fold_search(&book.title)),
            CollectionSort::Author => books.sort_by_cached_key(|book| {
                (
                    book.author.as_deref().map(fold_search).unwrap_or_default(),
                    fold_search(&book.title),
                )
            }),
            CollectionSort::Series => books.sort_by_cached_key(|book| {
                let properties = &book.imported_document_properties;
                (
                    properties.series.is_none(),
                    properties
                        .series
                        .as_deref()
                        .map(fold_search)
                        .unwrap_or_default(),
                    properties
                        .series_index
                        .as_deref()
                        .and_then(|index| index.trim().parse::<f64>().ok())
                        .map_or(i64::MAX, |index| (index * 1000.0) as i64),
                    fold_search(&book.title),
                )
            }),
            CollectionSort::Keywords => books.sort_by_cached_key(|book| {
                let first = book_keywords(book).next().map(fold_search);
                (
                    first.is_none(),
                    first.unwrap_or_default(),
                    fold_search(&book.title),
                )
            }),
            CollectionSort::Rating => books.sort_by_key(|book| {
                (
                    std::cmp::Reverse(book.rating.unwrap_or(0)),
                    book.title.to_lowercase(),
                )
            }),
            CollectionSort::Progress => books.sort_by_key(|book| {
                (
                    book.status() == ReadingStatus::Unread,
                    std::cmp::Reverse(book.reading_percent.unwrap_or(0)),
                )
            }),
            CollectionSort::RecentlyRead => {
                let latest =
                    |book: &BookState| std::cmp::Reverse(book.last_read_at.unwrap_or(i64::MIN));
                books.sort_by_key(|book| latest(book));
            }
        }
        books
    }

    fn collection_mut(&mut self, name: &str) -> io::Result<&mut Collection> {
        let index = collection_index(&self.collections, name).ok_or_else(collection_missing)?;
        Ok(&mut self.collections[index])
    }

    pub(crate) fn set_collection_filters(
        &mut self,
        name: &str,
        hidden_statuses: u8,
        author: Option<String>,
    ) -> io::Result<()> {
        let collection = self.collection_mut(name)?;
        collection.hidden_statuses = hidden_statuses;
        collection.author = author;
        Ok(())
    }

    pub(crate) fn set_collection_folder_type(
        &mut self,
        name: &str,
        extension: Option<String>,
    ) -> io::Result<()> {
        self.collection_mut(name)?.folder_type = extension;
        Ok(())
    }

    /// Set one of the series (0), language (1) or keyword (2) filters.
    pub(crate) fn set_collection_property_filter(
        &mut self,
        name: &str,
        which: u8,
        value: Option<String>,
    ) -> io::Result<()> {
        let collection = self.collection_mut(name)?;
        match which {
            0 => collection.series = value,
            1 => collection.language = value,
            _ => collection.keyword = value,
        }
        Ok(())
    }

    pub(crate) fn set_collection_sort(
        &mut self,
        name: &str,
        sort: CollectionSort,
    ) -> io::Result<()> {
        self.collection_mut(name)?.sort = sort;
        Ok(())
    }

    /// Manual order: put book `id` where book `to` is.
    pub(crate) fn move_collection_book(&mut self, name: &str, id: u64, to: u64) -> io::Result<()> {
        let collection = self.collection_mut(name)?;
        let from = collection.book_ids.iter().position(|member| *member == id);
        let target = collection.book_ids.iter().position(|member| *member == to);
        let (Some(from), Some(target)) = (from, target) else {
            return Err(collection_missing());
        };
        let book = collection.book_ids.remove(from);
        collection.book_ids.insert(target, book);
        collection.sort = CollectionSort::Manual;
        Ok(())
    }

    /// KOReader's collection list arrangement: put a collection where another is.
    pub(crate) fn move_collection(&mut self, name: &str, before: &str) -> io::Result<()> {
        let from = collection_index(&self.collections, name).ok_or_else(collection_missing)?;
        let target = collection_index(&self.collections, before).ok_or_else(collection_missing)?;
        let collection = self.collections.remove(from);
        self.collections.insert(target, collection);
        Ok(())
    }

    pub(crate) fn default_collection(&self) -> Option<&str> {
        self.collections
            .iter()
            .find(|collection| collection.default)
            .map(|collection| collection.name.as_str())
    }

    /// Make `name` the default collection, or clear it; only one is default.
    pub(crate) fn set_default_collection(&mut self, name: &str, on: bool) -> io::Result<()> {
        collection_index(&self.collections, name).ok_or_else(collection_missing)?;
        for collection in &mut self.collections {
            collection.default = on && collection.name == name;
        }
        Ok(())
    }

    pub(crate) fn set_collection_folder(
        &mut self,
        name: &str,
        folder: &Path,
        connected: bool,
    ) -> io::Result<()> {
        let collection = self.collection_mut(name)?;
        collection.folders.retain(|existing| existing != folder);
        if connected {
            if collection.folders.len() >= 16 {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "A collection connects at most 16 folders",
                ));
            }
            collection.folders.push(folder.to_owned());
        }
        Ok(())
    }

    pub fn remove_collection(&mut self, name: &str) -> bool {
        let Some(index) = collection_index(&self.collections, name) else {
            return false;
        };
        self.collections.remove(index);
        true
    }

    pub fn set_collection_membership(
        &mut self,
        name: &str,
        id: u64,
        included: bool,
    ) -> io::Result<bool> {
        let index = collection_index(&self.collections, name).ok_or_else(collection_missing)?;
        if included && self.state(id).is_none() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "That book is absent from Reader's tracked library",
            ));
        }
        let collection = &mut self.collections[index];
        match (
            collection.book_ids.iter().position(|&member| member == id),
            included,
        ) {
            (Some(member), false) => {
                collection.book_ids.remove(member);
                Ok(true)
            }
            (None, true) if collection.book_ids.len() >= MAX_COLLECTION_MEMBERS => {
                Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "This collection reached its book limit",
                ))
            }
            (None, true) => {
                collection.book_ids.push(id);
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    pub fn locate(&self, state: &BookState) -> io::Result<LibraryBook> {
        let matches = |book: &LibraryBook| self.identify(book).is_ok_and(|id| id == state.id);
        if let Ok(book) = self.resolve(&state.path)
            && matches(&book)
        {
            return Ok(book);
        }
        let format = DocumentFormat::for_path(&state.path);
        let mut bytes_left = MAX_RELOCATION_READ_BYTES;
        for book in self
            .books
            .iter()
            .filter(|book| {
                Some(book.format) == format && book.size == state.size && book.path != state.path
            })
            .take(MAX_RELOCATION_CHECKS)
        {
            let cost = match book.format {
                DocumentFormat::Epub | DocumentFormat::Cbz => book.size.min(9 * 1024 * 1024),
                DocumentFormat::Cbr => book.size.min(4 * 1024 * 1024),
                _ => book.size,
            };
            let Some(remaining) = bytes_left.checked_sub(cost) else {
                break;
            };
            bytes_left = remaining;
            if matches(book) {
                return Ok(book.clone());
            }
        }
        Err(io::Error::new(
            io::ErrorKind::NotFound,
            "This book is missing. Rescan the library or open it in its new folder.",
        ))
    }

    pub fn bytes(&self) -> io::Result<Vec<u8>> {
        if self.state_version.get() == 2 {
            return raw_v2::encode(&self.v2_snapshot());
        }
        encode_library(
            &self.recent,
            &self.collections,
            self.page_browser_grid,
            MAX_STATE_BYTES,
        )
    }

    /// Export Reader metadata as a versioned JSON document.
    pub fn backup_bytes(&self) -> io::Result<Vec<u8>> {
        if self.state_version.get() == 2 {
            return self.bytes();
        }
        encode_library(
            &self.recent,
            &self.collections,
            self.page_browser_grid,
            MAX_BACKUP_BYTES,
        )
    }

    /// Validate and project the existing additive restore without mutating live state.
    pub(crate) fn merged_backup_bytes(&self, bytes: &[u8]) -> io::Result<(Vec<u8>, BackupSummary)> {
        let import = self.preview_backup(bytes)?;
        if self.state_version.get() == 2 || import.requires_v2 {
            let (merged, summary) = self.merge_v2_import(&import)?;
            return Ok((raw_v2::encode(&merged)?, summary));
        }
        let (merged, mut summary) = merge_states(&self.recent, &import.books);
        let collections = merge_collections(
            &self.collections,
            &import.collections,
            &merged,
            &mut summary,
        );
        Ok((
            encode_library(
                &merged,
                &collections,
                self.page_browser_grid.or(import.page_browser_grid),
                MAX_STATE_BYTES,
            )?,
            summary,
        ))
    }

    /// Calculate the effect of an import without touching the library, books, or state file.
    pub fn preview_backup(&self, bytes: &[u8]) -> io::Result<BackupImport> {
        if bytes.len() as u64 > MAX_BACKUP_BYTES {
            return Err(invalid_state("Reader backup exceeds its size limit"));
        }
        let header: serde_json::Value = serde_json::from_slice(bytes).map_err(io::Error::other)?;
        let is_v2 = header.get("version").and_then(serde_json::Value::as_u64) == Some(2);
        if self.state_version.get() == 2 || is_v2 {
            let backup = raw_v2::decode_backup(bytes)?;
            let import = BackupImport {
                books: backup.books,
                collections: backup.collections,
                page_browser_grid: backup.page_browser_grid,
                requires_v2: is_v2,
                summary: BackupSummary::default(),
            };
            let (_, summary) = self.merge_v2_import(&import)?;
            return Ok(BackupImport { summary, ..import });
        }
        let backup: SavedLibrary = serde_json::from_slice(bytes).map_err(io::Error::other)?;
        if backup.version != BACKUP_VERSION || backup.books.len() > MAX_BACKUP_BOOKS {
            return Err(invalid_state(
                "Reader backup version or book count is unsupported",
            ));
        }
        let (merged, mut summary) = merge_states(&self.recent, &backup.books);
        let collections = merge_collections(
            &self.collections,
            &backup.collections,
            &merged,
            &mut summary,
        );
        encode_library(
            &merged,
            &collections,
            self.page_browser_grid.or(backup.page_browser_grid),
            MAX_STATE_BYTES,
        )?;
        Ok(BackupImport {
            books: backup.books,
            collections: backup.collections,
            page_browser_grid: backup.page_browser_grid,
            requires_v2: false,
            summary,
        })
    }

    /// Revalidate the proposed merge against current state, then apply it in memory.
    pub fn merge_backup(&mut self, import: BackupImport) -> io::Result<BackupSummary> {
        if self.state_version.get() == 2 || import.requires_v2 {
            let (merged, summary) = self.merge_v2_import(&import)?;
            self.recent = merged.books;
            self.collections = merged.collections;
            self.page_browser_grid = merged.page_browser_grid;
            return Ok(summary);
        }
        let (merged, mut summary) = merge_states(&self.recent, &import.books);
        let collections = merge_collections(
            &self.collections,
            &import.collections,
            &merged,
            &mut summary,
        );
        let grid = self.page_browser_grid.or(import.page_browser_grid);
        encode_library(&merged, &collections, grid, MAX_STATE_BYTES)?;
        self.recent = merged;
        self.collections = collections;
        self.page_browser_grid = grid;
        Ok(summary)
    }

    #[cfg(feature = "kindle")]
    pub(crate) fn commit_recovered_layout(
        &mut self,
        entry: &LibraryBook,
        id: u64,
        preferences: BookPreferences,
        position: ReadingPosition,
        top_status_header: bool,
    ) -> io::Result<()> {
        let index = self.recent.iter().position(|state| state.id == id);
        let mut candidate = index
            .map(|index| self.recent[index].clone())
            .unwrap_or_else(|| BookState::new(entry, id));
        candidate.preferences = preferences;
        candidate.top_status_header = Some(top_status_header);
        candidate.position = Some(position);
        if let Some(index) = index {
            let prior = std::mem::replace(&mut self.recent[index], candidate);
            if let Err(error) = self.persist() {
                self.recent[index] = prior;
                return Err(error);
            }
        } else {
            self.recent.insert(0, candidate);
            if let Err(error) = self.persist() {
                self.recent.remove(0);
                return Err(error);
            }
        }
        Ok(())
    }

    #[cfg(feature = "kindle")]
    pub(crate) fn set_alternative_contents(&mut self, id: u64, enabled: bool) -> io::Result<()> {
        let index = self
            .recent
            .iter()
            .position(|state| state.id == id && !state.custom_contents.enabled)
            .ok_or_else(|| invalid_state("Disable custom contents before switching"))?;
        let state = &mut self.recent[index];
        let previous = (state.alternative_toc, state.contents_depths.clone());
        state.alternative_toc = enabled;
        state.contents_depths.clear_ignored();
        if let Err(error) = self.persist() {
            let state = &mut self.recent[index];
            (state.alternative_toc, state.contents_depths) = previous;
            return Err(error);
        }
        Ok(())
    }

    #[cfg(feature = "kindle")]
    pub(crate) fn page_browser_grid(&self, id: u64) -> Option<PageBrowserGrid> {
        self.state(id)
            .and_then(|book| book.page_browser_grid)
            .or(self.page_browser_grid)
    }

    #[cfg(feature = "kindle")]
    pub(crate) fn save_page_browser_grid(
        &mut self,
        id: u64,
        grid: PageBrowserGrid,
    ) -> io::Result<()> {
        let index = self
            .recent
            .iter()
            .position(|state| state.id == id)
            .ok_or_else(|| invalid_state("Open a book before changing its page browser"))?;
        let previous_book = self.recent[index].page_browser_grid.replace(grid);
        let previous_default = self.page_browser_grid.replace(grid);
        if let Err(error) = self.persist() {
            self.recent[index].page_browser_grid = previous_book;
            self.page_browser_grid = previous_default;
            return Err(error);
        }
        Ok(())
    }

    #[cfg(feature = "kindle")]
    pub(crate) fn save_page_browser_numbers(
        &mut self,
        id: u64,
        numbers: Option<PageBrowserNumbers>,
    ) -> io::Result<()> {
        let index = self
            .recent
            .iter()
            .position(|state| state.id == id)
            .ok_or_else(|| invalid_state("Open a book before changing its page browser"))?;
        let previous = std::mem::replace(&mut self.recent[index].page_browser_numbers, numbers);
        if let Err(error) = self.persist() {
            self.recent[index].page_browser_numbers = previous;
            return Err(error);
        }
        Ok(())
    }

    #[cfg(feature = "kindle")]
    pub(crate) fn save_page_browser_toc_depth(
        &mut self,
        id: u64,
        custom: bool,
        depth: u8,
    ) -> io::Result<()> {
        let index = self
            .recent
            .iter()
            .position(|state| state.id == id)
            .ok_or_else(|| invalid_state("Open a book before changing its page browser"))?;
        let field = if custom {
            &mut self.recent[index].page_browser_custom_toc_depth
        } else {
            &mut self.recent[index].page_browser_toc_depth
        };
        let previous = field.replace(depth.min(16));
        if let Err(error) = self.persist() {
            let state = &mut self.recent[index];
            if custom {
                state.page_browser_custom_toc_depth = previous;
            } else {
                state.page_browser_toc_depth = previous;
            }
            return Err(error);
        }
        Ok(())
    }

    #[cfg(feature = "kindle")]
    pub(crate) fn save_book_map_toc_depth(
        &mut self,
        id: u64,
        custom: bool,
        overview: bool,
        depth: u8,
    ) -> io::Result<()> {
        self.save_book_map_preferences(id, custom, overview, depth, None, None)
    }

    #[cfg(feature = "kindle")]
    pub(crate) fn save_book_map_preferences(
        &mut self,
        id: u64,
        custom: bool,
        overview: bool,
        depth: u8,
        flat: Option<bool>,
        pages_per_row: Option<u8>,
    ) -> io::Result<()> {
        let index = self
            .recent
            .iter()
            .position(|state| state.id == id)
            .ok_or_else(|| invalid_state("Open a book before changing its Book Map"))?;
        let previous_depth = {
            let state = &mut self.recent[index];
            let field = match (overview, custom) {
                (false, false) => &mut state.book_map_toc_depth,
                (false, true) => &mut state.book_map_custom_toc_depth,
                (true, false) => &mut state.book_map_overview_toc_depth,
                (true, true) => &mut state.book_map_overview_custom_toc_depth,
            };
            field.replace(depth.min(16))
        };
        let previous_flat = flat.and_then(|flat| {
            if overview {
                None
            } else {
                Some(std::mem::replace(
                    &mut self.recent[index].book_map_flat,
                    Some(flat),
                ))
            }
        });
        let previous_pages_per_row = pages_per_row.map(|pages_per_row| {
            std::mem::replace(
                &mut self.recent[index].book_map_pages_per_row,
                Some(pages_per_row.clamp(10, 72)),
            )
        });
        if let Err(error) = self.persist() {
            let state = &mut self.recent[index];
            let field = match (overview, custom) {
                (false, false) => &mut state.book_map_toc_depth,
                (false, true) => &mut state.book_map_custom_toc_depth,
                (true, false) => &mut state.book_map_overview_toc_depth,
                (true, true) => &mut state.book_map_overview_custom_toc_depth,
            };
            *field = previous_depth;
            if let Some(previous_flat) = previous_flat {
                state.book_map_flat = previous_flat;
            }
            if let Some(previous_pages_per_row) = previous_pages_per_row {
                state.book_map_pages_per_row = previous_pages_per_row;
            }
            return Err(error);
        }
        Ok(())
    }

    pub fn save_with(&self, write: impl FnOnce(&Path, &[u8]) -> io::Result<()>) -> io::Result<()> {
        if self.state_version.get() == 2 {
            return Err(invalid_state(
                "This operation cannot yet save a v2 reader library safely",
            ));
        }
        let bytes = self.bytes()?;
        write(&self.state_path, &bytes)?;
        self.state_digest.set(Some(state_hash(&bytes)));
        Ok(())
    }

    #[cfg(feature = "kindle")]
    pub fn persist(&self) -> io::Result<()> {
        primitive_app::with_storage(|| {
            if self.state_version.get() == 1 && self.recent.iter().any(raw_v2::book_has_raw) {
                self.promote_raw_state()?;
            } else if self.state_version.get() == 2 {
                crate::reading_backup::require_no_pending(&self.state_path)?;
                let bytes = self.bytes()?;
                let expected = self.state_digest.get().ok_or_else(|| {
                    invalid_state("The reader state has no verified disk baseline")
                })?;
                crate::reading_backup::transaction(
                    &self.state_path,
                    &[(crate::reading_backup::Key::Library, bytes.clone())],
                    || {
                        crate::reading_backup::verify_captured_state(&self.state_path, &expected)?;
                        let written = crate::reading_backup::read(
                            &self.state_path,
                            crate::reading_backup::Key::Library,
                        )?;
                        if written != bytes {
                            return Err(invalid_state("Reader state changed during publication"));
                        }
                        raw_v2::decode(&written)?;
                        Ok(())
                    },
                )?;
                self.state_digest.set(Some(state_hash(&bytes)));
            } else if self.checked_v1_save.get() {
                crate::reading_backup::require_no_pending(&self.state_path)?;
                let expected = self.state_digest.get();
                let bytes = self.bytes()?;
                validate_v1_state_bytes(&bytes)?;
                crate::reading_backup::transaction(
                    &self.state_path,
                    &[(crate::reading_backup::Key::Library, bytes.clone())],
                    || {
                        if let Some(expected) = expected {
                            crate::reading_backup::verify_captured_state(
                                &self.state_path,
                                &expected,
                            )?;
                        } else {
                            crate::reading_backup::verify_no_captured_state(&self.state_path)?;
                        }
                        if crate::reading_backup::read_state_strict(&self.state_path)? != bytes {
                            return Err(invalid_state("Reader state changed during publication"));
                        }
                        Ok(())
                    },
                )?;
                self.state_digest.set(Some(state_hash(&bytes)));
            } else {
                self.save_with(primitive_app::save)?;
            }
            self.live_metadata.checkpoint(self);
            Ok(())
        })
    }

    #[cfg(feature = "kindle")]
    fn promote_raw_state(&self) -> io::Result<()> {
        crate::reading_backup::require_no_pending(&self.state_path)?;
        let next = raw_v2::encode(&self.v2_snapshot())?;
        let Some(expected) = self.state_digest.get() else {
            // The library was opened with no state file. The journal must
            // prove it was still absent when captured; otherwise roll back.
            crate::reading_backup::transaction(
                &self.state_path,
                &[(crate::reading_backup::Key::Library, next.clone())],
                || {
                    crate::reading_backup::verify_no_captured_state(&self.state_path)?;
                    let written = crate::reading_backup::read_state_strict(&self.state_path)?;
                    if written != next {
                        return Err(invalid_state("Reader state changed during creation"));
                    }
                    raw_v2::decode(&written)?;
                    Ok(())
                },
            )?;
            self.state_version.set(2);
            self.state_digest.set(Some(state_hash(&next)));
            return Ok(());
        };
        let prior = crate::reading_backup::read_state_strict(&self.state_path)?;
        if state_hash(&prior) != expected {
            return Err(invalid_state(
                "The reader state changed since it was loaded",
            ));
        }
        crate::reading_backup::publish_raw_anchor_v2(
            &self.state_path,
            &prior,
            &next,
            validate_v1_state_bytes,
            |bytes| raw_v2::decode(bytes).map(|_| ()),
        )?;
        self.state_version.set(2);
        self.state_digest.set(Some(state_hash(&next)));
        Ok(())
    }

    #[cfg(feature = "kindle")]
    pub(crate) fn commit_annotation_exchange(
        &mut self,
        mut replacement: BookState,
    ) -> io::Result<()> {
        let index = self
            .recent
            .iter()
            .position(|book| book.id == replacement.id)
            .ok_or_else(|| invalid_state("Open the same book before importing annotations"))?;
        if replacement.bookmarks.len() > MAX_IMPORTED_MARKS
            || replacement.highlights.len() > MAX_IMPORTED_MARKS
            || replacement.pdf_highlights.len() > MAX_PDF_HIGHLIGHTS
            || !replacement.bookmarks.iter().all(|mark| {
                valid_position(&mark.position)
                    && mark
                        .note
                        .as_ref()
                        .is_none_or(|note| note.len() <= MAX_NOTE_BYTES)
            })
            || !replacement.highlights.iter().all(valid_highlight)
            || !replacement
                .pdf_highlights
                .iter()
                .all(PdfHighlight::is_valid)
        {
            return Err(invalid_state(
                "The imported annotations exceed the saved mark limits",
            ));
        }
        std::mem::swap(&mut self.recent[index], &mut replacement);
        if let Err(error) = self.persist() {
            self.recent[index] = replacement;
            return Err(error);
        }
        Ok(())
    }
}

pub(crate) fn collection_name(value: &str) -> io::Result<&str> {
    let name = value.trim();
    if name.is_empty()
        || name.chars().any(char::is_control)
        || name.chars().count() > MAX_COLLECTION_NAME_CHARS
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Enter a collection name of 1 to 64 characters",
        ));
    }
    Ok(name)
}

fn collection_index(collections: &[Collection], name: &str) -> Option<usize> {
    let key = fold_search(name.trim());
    collections
        .iter()
        .position(|collection| fold_search(&collection.name) == key)
}

fn collection_missing() -> io::Error {
    io::Error::new(
        io::ErrorKind::NotFound,
        "That collection is absent from Reader",
    )
}

fn merge_collections(
    existing: &[Collection],
    imported: &[Collection],
    books: &[BookState],
    summary: &mut BackupSummary,
) -> Vec<Collection> {
    let valid_ids: HashSet<_> = books.iter().map(|book| book.id).collect();
    let mut collections = existing.to_vec();
    let mut names: HashMap<_, _> = collections
        .iter()
        .enumerate()
        .map(|(index, collection)| (fold_search(&collection.name), index))
        .collect();
    let mut members = HashMap::<usize, HashSet<u64>>::new();
    for source in imported {
        let Ok(name) = collection_name(&source.name) else {
            summary.skipped += 1;
            continue;
        };
        let key = fold_search(name);
        let index = if let Some(index) = names.get(&key) {
            *index
        } else if collections.len() < MAX_COLLECTIONS {
            let index = collections.len();
            collections.push(Collection {
                name: name.to_owned(),
                book_ids: Vec::new(),
                sort: CollectionSort::Manual,
                folders: Vec::new(),
                default: false,
                hidden_statuses: 0,
                author: None,
                series: None,
                language: None,
                keyword: None,
                folder_type: None,
            });
            names.insert(key, index);
            summary.collections_added += 1;
            index
        } else {
            summary.skipped += 1;
            continue;
        };
        let ids = &mut collections[index].book_ids;
        let seen = members
            .entry(index)
            .or_insert_with(|| ids.iter().copied().collect());
        for &id in &source.book_ids {
            if seen.contains(&id) {
                continue;
            }
            if ids.len() == MAX_COLLECTION_MEMBERS || !valid_ids.contains(&id) {
                summary.skipped += 1;
                continue;
            }
            seen.insert(id);
            ids.push(id);
            summary.memberships_added += 1;
        }
    }
    collections
}

fn encode_library(
    books: &[BookState],
    collections: &[Collection],
    page_browser_grid: Option<PageBrowserGrid>,
    limit: u64,
) -> io::Result<Vec<u8>> {
    validate_state(books)?;
    state_json(
        &SavedLibraryRef {
            version: BACKUP_VERSION,
            books,
            collections,
            page_browser_grid,
        },
        limit,
    )
}

fn validate_state(states: &[BookState]) -> io::Result<()> {
    if states.iter().any(|state| {
        state
            .rating
            .is_some_and(|rating| !(1..=5).contains(&rating))
            || state
                .review
                .as_ref()
                .is_some_and(|review| review.len() > MAX_NOTE_BYTES)
    }) {
        return Err(invalid_state(
            "Reader state contains an invalid book rating or review",
        ));
    }
    if states
        .iter()
        .any(|state| !state.fixed_preferences.is_valid())
    {
        return Err(invalid_state(
            "Reader state contains an invalid fixed-page view",
        ));
    }
    if states
        .iter()
        .any(|state| !state.fixed_page_positions_are_valid())
    {
        return Err(invalid_state(
            "Reader state contains invalid fixed-page position memory",
        ));
    }
    if states.iter().any(|state| {
        !state.imported_document_properties.is_valid()
            || state
                .wikipedia_language
                .as_ref()
                .is_some_and(|language| !crate::online_lookup::language(language))
    }) {
        return Err(invalid_state(
            "Reader state contains invalid imported document properties or Wikipedia language",
        ));
    }
    if states.iter().any(|state| {
        state.custom_cover_path.as_deref().is_some_and(|path| {
            !safe_path(path)
                || !DocumentFormat::for_path(path).is_some_and(DocumentFormat::is_image)
        })
    }) {
        return Err(invalid_state(
            "Reader state contains an invalid custom cover path",
        ));
    }
    if states.iter().any(|state| {
        state.pdf_highlights.len() > MAX_PDF_HIGHLIGHTS
            || state
                .pdf_highlights
                .iter()
                .any(|highlight| !highlight.is_valid())
    }) {
        return Err(invalid_state(
            "Reader state contains an invalid PDF highlight",
        ));
    }
    if states.iter().any(|state| {
        state
            .preferences
            .logical_font_size
            .is_some_and(|n| !crate::logical_font::valid(n))
    }) {
        return Err(invalid_state(
            "Reader state contains an invalid logical font size",
        ));
    }
    Ok(())
}

fn state_json(value: &impl Serialize, limit: u64) -> io::Result<Vec<u8>> {
    let bytes = serde_json::to_vec(value).map_err(io::Error::other)?;
    if bytes.len() as u64 > limit {
        return Err(invalid_state("Reader state reached its size limit"));
    }
    Ok(bytes)
}

fn invalid_state(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.to_owned())
}

fn merge_states(current: &[BookState], backup: &[BookState]) -> (Vec<BookState>, BackupSummary) {
    let mut merged = current.to_vec();
    let mut indices: HashMap<u64, usize> = current
        .iter()
        .enumerate()
        .map(|(index, book)| (book.id, index))
        .collect();
    let mut summary = BackupSummary::default();
    for source in backup {
        let Some(format) = DocumentFormat::for_path(&source.path)
            .filter(|format| safe_path(&source.path) && source.size <= format.max_bytes())
        else {
            summary.skipped += 1;
            continue;
        };
        let target = if let Some(&index) = indices.get(&source.id) {
            if DocumentFormat::for_path(&merged[index].path) != Some(format) {
                summary.skipped += 1;
                continue;
            }
            summary.existing_books += 1;
            &mut merged[index]
        } else if merged.len() < MAX_BACKUP_BOOKS {
            let mut added = source.clone();
            added.bookmarks = Vec::new();
            added.custom_contents = custom_contents::CustomContents::default();
            added.custom_contents.enabled = source.custom_contents.enabled;
            added.custom_contents.editing = source.custom_contents.editing;
            added.hidden_flows = hidden_flows::HiddenFlows::default();
            added.hidden_flows.enabled = source.hidden_flows.enabled;
            added.hidden_flows.editing = source.hidden_flows.editing;
            added.highlights = Vec::new();
            added.pdf_highlights = Vec::new();
            added.title = clean_metadata(&added.title);
            added.author = added
                .author
                .as_deref()
                .map(clean_metadata)
                .filter(|author| !author.is_empty());
            if added
                .position
                .as_ref()
                .is_some_and(|position| !valid_position(position))
            {
                added.position = None;
                added.reading_percent = None;
                summary.skipped += 1;
            }
            let index = merged.len();
            indices.insert(added.id, index);
            merged.push(added);
            summary.new_books += 1;
            &mut merged[index]
        } else {
            summary.skipped += 1;
            continue;
        };
        for entry in source.custom_contents.entries() {
            if target.custom_contents.find(&entry.position).is_some() {
                summary.duplicates += 1;
            } else if target
                .custom_contents
                .save(entry.position.clone(), &entry.label)
                .is_ok()
            {
                summary.custom_chapters_added += 1;
            } else {
                summary.skipped += 1;
            }
        }
        for point in source.hidden_flows.points() {
            match target.hidden_flows.insert(point.clone()) {
                Ok(true) => summary.custom_flow_points_added += 1,
                Ok(false) => summary.duplicates += 1,
                Err(_) => summary.skipped += 1,
            }
        }
        for (&page, &point) in &source.fixed_page_positions {
            if !target.fixed_page_positions.contains_key(&page) {
                target.remember_fixed_page_position(page, point);
            }
        }
        if target.hide_nonlinear.is_none() {
            target.hide_nonlinear = source.hide_nonlinear;
        }
        if target.top_status_header.is_none() {
            target.top_status_header = source.top_status_header;
        }
        #[cfg(feature = "kindle")]
        target.document_turns.fill_missing(source.document_turns);
        if target.page_browser_grid.is_none() {
            target.page_browser_grid = source.page_browser_grid;
        }
        if target.page_browser_numbers.is_none() {
            target.page_browser_numbers = source.page_browser_numbers;
        }
        if target.page_browser_toc_depth.is_none() {
            target.page_browser_toc_depth = source.page_browser_toc_depth;
        }
        if target.page_browser_custom_toc_depth.is_none() {
            target.page_browser_custom_toc_depth = source.page_browser_custom_toc_depth;
        }
        if target.book_map_toc_depth.is_none() {
            target.book_map_toc_depth = source.book_map_toc_depth;
        }
        if target.book_map_custom_toc_depth.is_none() {
            target.book_map_custom_toc_depth = source.book_map_custom_toc_depth;
        }
        if target.book_map_overview_toc_depth.is_none() {
            target.book_map_overview_toc_depth = source.book_map_overview_toc_depth;
        }
        if target.book_map_overview_custom_toc_depth.is_none() {
            target.book_map_overview_custom_toc_depth = source.book_map_overview_custom_toc_depth;
        }
        if target.book_map_flat.is_none() {
            target.book_map_flat = source.book_map_flat;
        }
        if target.book_map_pages_per_row.is_none() {
            target.book_map_pages_per_row = source.book_map_pages_per_row;
        }
        if target.font_size_rendering.is_none() {
            target.font_size_rendering = source.font_size_rendering;
        }
        if target.screen_orientation.is_none() {
            target.screen_orientation = source.screen_orientation;
        }
        if target.wikipedia_language.is_none() {
            target
                .wikipedia_language
                .clone_from(&source.wikipedia_language);
        } else if source.wikipedia_language.is_some()
            && target.wikipedia_language != source.wikipedia_language
        {
            summary.skipped += 1;
        }
        if target.dictionary_fuzzy_search == DictionaryFuzzySearch::Legacy {
            target.dictionary_fuzzy_search = source.dictionary_fuzzy_search;
        } else if source.dictionary_fuzzy_search != DictionaryFuzzySearch::Legacy
            && target.dictionary_fuzzy_search != source.dictionary_fuzzy_search
        {
            summary.skipped += 1;
        }
        if target.rating.is_none() {
            target.rating = source.rating;
        }
        if target.review.is_none() {
            target.review.clone_from(&source.review);
        } else if source.review.is_some() && target.review != source.review {
            summary.note_conflicts += 1;
        }
        if target.custom_cover_path.is_none() {
            target
                .custom_cover_path
                .clone_from(&source.custom_cover_path);
        } else if source.custom_cover_path.is_some()
            && target.custom_cover_path != source.custom_cover_path
        {
            summary.skipped += 1;
        }
        if source.imported_document_properties.is_valid() {
            summary.skipped += target
                .imported_document_properties
                .fill_missing(&source.imported_document_properties);
        } else {
            summary.skipped += 1;
        }
        merge_text_marks(target, &source.bookmarks, &source.highlights, &mut summary);
        for mark in &source.pdf_highlights {
            if !mark.is_valid() {
                summary.skipped += 1;
            } else if let Some(existing) = target.pdf_highlights.iter_mut().find(|existing| {
                existing.page == mark.page
                    && existing.bounds == mark.bounds
                    && existing.continuation == mark.continuation
            }) {
                merge_created_at(&mut existing.created_at, mark.created_at, &mut summary);
                merge_chapter_title(&mut existing.chapter_title, mark.chapter_title.as_deref());
                merge_note(&mut existing.note, &mark.note, &mut summary);
            } else if target.pdf_highlights.len() < MAX_PDF_HIGHLIGHTS {
                target.pdf_highlights.push(mark.clone());
                summary.pdf_highlights_added += 1;
                summary.notes_added += usize::from(mark.note.is_some());
            } else {
                summary.skipped += 1;
            }
        }
        target.write_pdf_highlights |= source.write_pdf_highlights;
    }
    (merged, summary)
}

pub(crate) fn merge_text_marks(
    target: &mut BookState,
    bookmarks: &[Bookmark],
    highlights: &[Highlight],
    summary: &mut BackupSummary,
) {
    for bookmark in bookmarks {
        let label = clean_metadata(&bookmark.label);
        if !valid_position(&bookmark.position)
            || label.is_empty()
            || bookmark
                .note
                .as_ref()
                .is_some_and(|note| note.len() > MAX_NOTE_BYTES)
        {
            summary.skipped += 1;
        } else if let Some(existing) = target
            .bookmarks
            .iter_mut()
            .find(|existing| same_position(&existing.position, &bookmark.position))
        {
            merge_created_at(&mut existing.created_at, bookmark.created_at, summary);
            merge_note(&mut existing.note, &bookmark.note, summary);
            merge_chapter_title(
                &mut existing.chapter_title,
                bookmark.chapter_title.as_deref(),
            );
        } else if target.bookmarks.len() < MAX_IMPORTED_MARKS {
            target.bookmarks.push(Bookmark {
                note: bookmark.note.clone(),
                updated_at: bookmark.updated_at,
                chapter_title: bookmark
                    .chapter_title
                    .as_deref()
                    .and_then(clean_mark_chapter_title),
                created_at: bookmark.created_at,
                label,
                position: bookmark.position.clone(),
            });
            summary.bookmarks_added += 1;
            summary.notes_added += usize::from(bookmark.note.is_some());
        } else {
            summary.skipped += 1;
        }
    }
    for mark in highlights {
        if !valid_highlight(mark) {
            summary.skipped += 1;
        } else if let Some(existing) = target
            .highlights
            .iter_mut()
            .find(|existing| raw_positions::same_selection(&existing.selection, &mark.selection))
        {
            merge_created_at(&mut existing.created_at, mark.created_at, summary);
            merge_chapter_title(&mut existing.chapter_title, mark.chapter_title.as_deref());
            merge_note(&mut existing.note, &mark.note, summary);
        } else if target.highlights.len() < MAX_IMPORTED_MARKS {
            target.highlights.push(mark.clone());
            summary.highlights_added += 1;
            summary.notes_added += usize::from(mark.note.is_some());
        } else {
            summary.skipped += 1;
        }
    }
}

fn merge_chapter_title(current: &mut Option<String>, imported: Option<&str>) {
    if current.is_none() {
        *current = imported.and_then(clean_mark_chapter_title);
    }
}

fn merge_created_at(current: &mut Option<i64>, imported: Option<i64>, summary: &mut BackupSummary) {
    if current.is_none() && imported.is_some() {
        *current = imported;
        summary.timestamps_added += 1;
    }
}

fn merge_note(
    current: &mut Option<String>,
    imported: &Option<String>,
    summary: &mut BackupSummary,
) {
    summary.duplicates += 1;
    if let Some(note) = imported.as_ref().filter(|note| !note.trim().is_empty()) {
        match current {
            Some(current) if current == note => {}
            Some(current) if !current.trim().is_empty() => summary.note_conflicts += 1,
            _ => {
                *current = Some(note.clone());
                summary.notes_added += 1;
            }
        }
    }
}

fn valid_position(position: &ReadingPosition) -> bool {
    position.anchor.as_ref().is_none_or(valid_anchor)
}

fn valid_anchor(anchor: &Anchor) -> bool {
    anchor.raw_caret.as_ref().is_none_or(|caret| {
        crate::parley_layout::RAW_LAYOUT_ENABLED && raw_v2::check(anchor, caret).is_ok()
    }) && !anchor.chapter.is_empty()
        && anchor.chapter.len() <= MAX_ANCHOR_PATH_BYTES
        && !anchor.chapter.chars().any(char::is_control)
}

fn same_position(left: &ReadingPosition, right: &ReadingPosition) -> bool {
    raw_positions::same(left, right)
}

fn valid_highlight(mark: &Highlight) -> bool {
    let selection = &mark.selection;
    let raw_order = match (&selection.start.raw_caret, &selection.end.raw_caret) {
        (None, None) => None,
        (Some(start), Some(end)) => Some(
            selection.start.chapter != selection.end.chapter
                || (selection.start.revision == selection.end.revision
                    && (selection.start.block < selection.end.block
                        || (selection.start.block == selection.end.block
                            && start.raw_sha256 == end.raw_sha256
                            && start.raw_offset < end.raw_offset))),
        ),
        _ => Some(
            selection.start.chapter != selection.end.chapter
                || (selection.start.revision == selection.end.revision
                    && selection.start.block < selection.end.block),
        ),
    };
    valid_anchor(&selection.start)
        && valid_anchor(&selection.end)
        && selection.start.book == selection.end.book
        && raw_order.unwrap_or_else(|| {
            selection.start.chapter != selection.end.chapter
                || (selection.start.revision == selection.end.revision
                    && (selection.start.block, selection.start.offset)
                        < (selection.end.block, selection.end.offset))
        })
        && !selection.text.trim().is_empty()
        && selection.text.len() <= MAX_HIGHLIGHT_TEXT_BYTES
        && mark
            .edited_text
            .as_ref()
            .is_none_or(|text| !text.trim().is_empty() && text.len() <= MAX_HIGHLIGHT_TEXT_BYTES)
        && mark
            .note
            .as_ref()
            .is_none_or(|note| note.len() <= MAX_NOTE_BYTES)
}

fn state_hash(bytes: &[u8]) -> [u8; 32] {
    let digest = ring::digest::digest(&ring::digest::SHA256, bytes);
    let mut result = [0; 32];
    result.copy_from_slice(digest.as_ref());
    result
}

#[cfg(feature = "kindle")]
fn validate_v1_state_bytes(bytes: &[u8]) -> io::Result<()> {
    raw_v2::validate_v1_for_promotion(bytes)
}

fn load_library_state(path: &Path) -> io::Result<(SavedLibrary, Option<[u8; 32]>)> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_file() && metadata.len() <= MAX_STATE_BYTES => {}
        Ok(_) => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Reader state is unavailable or too large",
            ));
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok((
                SavedLibrary {
                    version: BACKUP_VERSION,
                    books: Vec::new(),
                    collections: Vec::new(),
                    page_browser_grid: None,
                },
                None,
            ));
        }
        Err(error) => return Err(error),
    }
    let mut bytes = Vec::new();
    File::open(path)?
        .take(MAX_STATE_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_STATE_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Reader state exceeds its size limit",
        ));
    }
    if bytes.iter().find(|byte| !byte.is_ascii_whitespace()) != Some(&b'[') {
        let envelope: serde_json::Value =
            serde_json::from_slice(&bytes).map_err(io::Error::other)?;
        if envelope.get("version").and_then(serde_json::Value::as_u64) == Some(2) {
            return Ok((raw_v2::decode(&bytes)?, Some(state_hash(&bytes))));
        }
    }
    let mut saved = if bytes.iter().find(|byte| !byte.is_ascii_whitespace()) == Some(&b'[') {
        SavedLibrary {
            version: BACKUP_VERSION,
            books: serde_json::from_slice(&bytes).map_err(io::Error::other)?,
            collections: Vec::new(),
            page_browser_grid: None,
        }
    } else {
        let saved: SavedLibrary = serde_json::from_slice(&bytes).map_err(io::Error::other)?;
        if saved.version != BACKUP_VERSION {
            return Err(invalid_state("Reader state version is unsupported"));
        }
        saved
    };
    let mut ids = HashSet::new();
    saved.books.retain(|state| {
        safe_path(&state.path)
            && DocumentFormat::for_path(&state.path).is_some()
            && ids.insert(state.id)
    });
    for state in &mut saved.books {
        state.custom_contents.sanitize();
        state.hidden_flows.sanitize();
        state.wikipedia_language = state
            .wikipedia_language
            .take()
            .map(|language| language.trim().to_ascii_lowercase())
            .filter(|language| crate::online_lookup::language(language));
        state.pdf_highlights.retain(PdfHighlight::is_valid);
        state.pdf_highlights.truncate(MAX_PDF_HIGHLIGHTS);
    }
    saved.collections = merge_collections(
        &[],
        &saved.collections,
        &saved.books,
        &mut BackupSummary::default(),
    );
    Ok((saved, Some(state_hash(&bytes))))
}

pub(crate) fn fingerprint_update(hash: u64, bytes: &[u8]) -> u64 {
    bytes.iter().fold(hash, |hash, &byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
    })
}

pub(crate) fn fingerprint_prefix(size: u64, tag: &[u8]) -> u64 {
    fingerprint_update(
        fingerprint_update(0xcbf29ce484222325, &size.to_le_bytes()),
        tag,
    )
}

#[cfg(feature = "kindle")]
pub(crate) fn fingerprint_bytes(bytes: &[u8], tag: &[u8]) -> u64 {
    fingerprint_update(fingerprint_prefix(bytes.len() as u64, tag), bytes)
}

pub(crate) fn fingerprint(
    mut input: impl Read,
    size: u64,
    tag: &[u8],
    mut length: u64,
) -> io::Result<u64> {
    let mut hash = fingerprint_prefix(size, tag);
    let mut buffer = [0; 32 * 1024];
    while length > 0 {
        let count = length.min(buffer.len() as u64) as usize;
        input.read_exact(&mut buffer[..count])?;
        hash = fingerprint_update(hash, &buffer[..count]);
        length -= count as u64;
    }
    if input.read(&mut buffer[..1])? != 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "The document changed while opening",
        ));
    }
    Ok(hash)
}

fn library_book(
    path: PathBuf,
    size: u64,
    format: DocumentFormat,
    known: Option<&BookState>,
) -> LibraryBook {
    let imported = known
        .map(|state| &state.imported_document_properties)
        .filter(|properties| properties.is_valid());
    let title = imported
        .and_then(|properties| properties.title.as_deref())
        .filter(|title| !title.trim().is_empty())
        .map(clean_metadata)
        .or_else(|| known.map(|state| state.title.clone()))
        .unwrap_or_else(|| {
            let source = if crate::epub_members::is_folder_book(&path) {
                path.parent().unwrap_or(&path)
            } else {
                &path
            };
            source.file_stem().map_or_else(
                || "Untitled book".to_owned(),
                |name| display_filename(&name.to_string_lossy()),
            )
        });
    let author = imported
        .and_then(|properties| properties.authors.as_deref())
        .filter(|author| !author.trim().is_empty())
        .or_else(|| known.and_then(|state| state.author.as_deref()))
        .map(clean_metadata)
        .filter(|author| !author.is_empty());
    let searchable = search_key(&title, author.as_deref(), &path);
    LibraryBook {
        path,
        title,
        author,
        size,
        format,
        searchable,
    }
}

fn search_key(title: &str, author: Option<&str>, path: &Path) -> String {
    fold_search(&format!(
        "{title}\n{}\n{}",
        author.unwrap_or_default(),
        path.to_string_lossy()
    ))
}

/// A library entry for tests that check search matching.
#[cfg(test)]
pub(crate) fn test_library_book(path: &str, title: &str, author: Option<&str>) -> LibraryBook {
    let path = PathBuf::from(path);
    LibraryBook {
        searchable: search_key(title, author, &path),
        title: title.into(),
        author: author.map(str::to_owned),
        size: 1,
        format: DocumentFormat::Epub,
        path,
    }
}

pub(crate) fn fold_search(text: &str) -> String {
    if text.is_ascii() {
        return text.to_ascii_lowercase();
    }
    let decomposed = DecomposingNormalizer::new_nfd().normalize(text);
    let folded = CaseMapper::new().fold_string(&decomposed);
    ComposingNormalizer::new_nfc()
        .normalize(&folded)
        .into_owned()
}

/// Keep the file's actual path for opening and persistence. Some Kindle downloads
/// have C1 controls in their filename that should never enter a visible label.
pub(crate) fn display_filename(value: &str) -> String {
    value
        .chars()
        .map(|ch| if ch.is_control() { '�' } else { ch })
        .collect()
}

pub(crate) fn clean_mark_chapter_title(title: &str) -> Option<String> {
    let title = title
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .filter(|character| !character.is_control() && *character != '\u{ad}')
        .take(256)
        .collect::<String>();
    (!title.is_empty()).then_some(title)
}

fn read_mark_chapter_title<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<String>, D::Error> {
    let value = Option::<String>::deserialize(deserializer)?;
    Ok(value.as_deref().and_then(clean_mark_chapter_title))
}

fn clean_metadata(value: &str) -> String {
    value
        .trim()
        .chars()
        .filter(|char| !char.is_control())
        .take(256)
        .collect()
}

pub(crate) fn safe_path(path: &Path) -> bool {
    !path.as_os_str().is_empty()
        && path.components().count() <= MAX_PATH_DEPTH
        && path.components().all(|component| matches!(component, Component::Normal(name) if name.to_str().is_some_and(|name| !name.starts_with('.'))))
}

fn archive_cache_suffix(name: &str, format: DocumentFormat) -> Option<String> {
    if format == DocumentFormat::RarArchive {
        return None;
    }
    let path = Path::new(name);
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    if matches!(extension.as_str(), "zip" | "gz") {
        let stem = Path::new(path.file_stem()?);
        if let Some(inner) = stem.extension().and_then(|value| value.to_str()) {
            let suffix = format!(".{}.{extension}", inner.to_ascii_lowercase());
            let candidate = PathBuf::from(format!("entry{suffix}"));
            if DocumentFormat::for_path(&candidate) == Some(format) {
                return Some(suffix);
            }
        }
    }
    let suffix = format!(".{extension}");
    let candidate = PathBuf::from(format!("entry{suffix}"));
    (DocumentFormat::for_path(&candidate) == Some(format)).then_some(suffix)
}

fn is_archive_cache_path(path: &Path) -> bool {
    path.components().next().is_some_and(|component| {
        component
            .as_os_str()
            .to_str()
            .is_some_and(|name| name == ARCHIVE_CACHE_NAMESPACE)
    })
}

fn is_archive_preview_path(path: &Path) -> bool {
    path.components().next().is_some_and(|component| {
        component
            .as_os_str()
            .to_str()
            .is_some_and(|name| name == ARCHIVE_PREVIEW_NAMESPACE)
    })
}

fn archive_cache_id(path: &Path) -> Option<u64> {
    let mut components = path.components();
    if components.next()?.as_os_str().to_str()? != ARCHIVE_CACHE_NAMESPACE {
        return None;
    }
    u64::from_str_radix(components.next()?.as_os_str().to_str()?, 16).ok()
}

fn archive_cache_id_from_path(path: &Path) -> Option<u64> {
    u64::from_str_radix(path.parent()?.file_name()?.to_str()?, 16).ok()
}

/// Whether a file opens as a ZIP archive. Only the end-of-central-directory is read.
fn is_zip_archive(path: &Path) -> bool {
    fs::File::open(path)
        .ok()
        .and_then(|file| ZipArchive::new(BufReader::new(file)).ok())
        .is_some()
}

/// Whether a file has a RAR4 or RAR5 archive signature.
fn is_rar_archive(path: &Path) -> bool {
    let Ok(mut file) = File::open(path) else {
        return false;
    };
    let mut signature = [0; 8];
    file.read_exact(&mut signature).is_ok()
        && (signature.starts_with(b"Rar!\x1a\x07\x00")
            || signature.starts_with(b"Rar!\x1a\x07\x01\x00"))
}

fn has_extension(path: &Path, extension: &str) -> bool {
    path.extension()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.eq_ignore_ascii_case(extension))
}

fn denied() -> io::Error {
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        "Choose a supported document from the library",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archive_picker_lists_reader_formats_and_keeps_direct_single_text_archives() {
        use zip::write::SimpleFileOptions;

        let scratch = Scratch::new();
        let root = scratch.0.join("documents");
        fs::create_dir(&root).unwrap();

        let inner_zip = {
            let mut bytes = io::Cursor::new(Vec::new());
            let mut zip = zip::ZipWriter::new(&mut bytes);
            zip.start_file("story.fb2", SimpleFileOptions::default())
                .unwrap();
            zip.write_all(b"<FictionBook/>").unwrap();
            zip.finish().unwrap();
            bytes.into_inner()
        };
        let too_deep_zip = {
            let mut bytes = io::Cursor::new(Vec::new());
            let mut zip = zip::ZipWriter::new(&mut bytes);
            zip.start_file("third-level.txt", SimpleFileOptions::default())
                .unwrap();
            zip.write_all(b"This archive is below the supported nesting limit.")
                .unwrap();
            zip.finish().unwrap();
            bytes.into_inner()
        };
        let nested_zip = {
            let mut bytes = io::Cursor::new(Vec::new());
            let mut zip = zip::ZipWriter::new(&mut bytes);
            zip.start_file("Reading/Inside.epub", SimpleFileOptions::default())
                .unwrap();
            zip.write_all(EPUB3).unwrap();
            zip.start_file("Deep/Third.zip", SimpleFileOptions::default())
                .unwrap();
            zip.write_all(&too_deep_zip).unwrap();
            zip.finish().unwrap();
            bytes.into_inner()
        };
        let mixed_path = root.join("Mixed.zip");
        let mut mixed = zip::ZipWriter::new(File::create(&mixed_path).unwrap());
        for (name, contents) in [
            ("Reading/Field Notes.epub", EPUB3),
            ("Reading/Chapter.pdf", b"pdf bytes".as_slice()),
            ("Notes/Outline.fb2.zip", inner_zip.as_slice()),
            ("Notes/Study.txt", b"plain text".as_slice()),
            ("Notes/Legacy.pml", b"PML text".as_slice()),
            ("Comics/Issue 1.cbz", b"comic bytes".as_slice()),
            ("Artwork/cover.png", b"image bytes".as_slice()),
            ("Nested/another.zip", nested_zip.as_slice()),
        ] {
            mixed
                .start_file(name, SimpleFileOptions::default())
                .unwrap();
            mixed.write_all(contents).unwrap();
        }
        mixed.finish().unwrap();

        let text_path = root.join("Single.txt.zip");
        let mut text_zip = zip::ZipWriter::new(File::create(&text_path).unwrap());
        text_zip
            .start_file("only.txt", SimpleFileOptions::default())
            .unwrap();
        text_zip.write_all(b"A single plain document.").unwrap();
        text_zip.finish().unwrap();

        let mut library = Library::open(&root, &scratch.0.join("reader.json")).unwrap();
        library.scan().unwrap();
        let mixed = library.resolve(Path::new("Mixed.zip")).unwrap();
        let documents = library.archive_documents(&mixed).unwrap();
        assert_eq!(documents.len(), 8);
        assert!(Library::archive_needs_document_picker(&documents));
        assert!(
            documents
                .iter()
                .any(|entry| entry.format == DocumentFormat::Cbz)
        );
        assert!(documents.iter().any(|entry| {
            entry.name == "Notes/Legacy.pml" && entry.format == DocumentFormat::Text
        }));
        let fictionbook = documents
            .iter()
            .find(|entry| entry.name == "Notes/Outline.fb2.zip")
            .unwrap();
        assert_eq!(fictionbook.format, DocumentFormat::Fb2);
        let extracted = library
            .extract_archive_document(&mixed, fictionbook)
            .unwrap();
        assert!(extracted.path.ends_with("entry-00002.fb2.zip"));
        assert_eq!(extracted.format, DocumentFormat::Fb2);
        assert_eq!(
            fs::read(library.absolute_path(&extracted.path).unwrap()).unwrap(),
            inner_zip
        );

        let nested = documents
            .iter()
            .find(|entry| {
                entry.name == "Nested/another.zip" && entry.format == DocumentFormat::Archive
            })
            .unwrap();
        let nested_book = library.extract_archive_document(&mixed, nested).unwrap();
        assert_eq!(nested_book.format, DocumentFormat::Archive);
        let nested_documents = library.archive_documents(&nested_book).unwrap();
        assert_eq!(nested_documents.len(), 1);
        assert_eq!(nested_documents[0].name, "Reading/Inside.epub");
        assert_eq!(nested_documents[0].format, DocumentFormat::Epub);
        let epub = library
            .extract_archive_document(&nested_book, &nested_documents[0])
            .unwrap();
        assert_eq!(epub.format, DocumentFormat::Epub);
        assert_eq!(
            fs::read(library.absolute_path(&epub.path).unwrap()).unwrap(),
            EPUB3
        );
        assert_eq!(
            fs::read(library.absolute_path(&nested_book.path).unwrap()).unwrap(),
            nested_zip,
            "extracting a nested member must retain the active nested archive source"
        );

        // A .txt.zip opens directly as text (docs/text-zip-reading.md), so the reader gets
        // the single document without an archive picker.
        let single_text = library.resolve(Path::new("Single.txt.zip")).unwrap();
        assert_eq!(single_text.format, DocumentFormat::Text);
    }

    #[test]
    fn saved_reading_percent_accepts_older_records_and_discards_invalid_values() {
        let decode = |percent: Option<serde_json::Value>| {
            let mut value = serde_json::json!({"id": 7, "path": "atlas.pdf", "title": "Atlas"});
            if let Some(percent) = percent {
                value["reading_percent"] = percent;
            }
            serde_json::from_value::<BookState>(value)
                .unwrap()
                .reading_percent
        };
        assert_eq!(decode(None), None);
        for invalid in [
            serde_json::json!(101),
            serde_json::json!(-1),
            serde_json::json!("73"),
        ] {
            assert_eq!(decode(Some(invalid)), None);
        }
        for percent in [0, 73, 100] {
            assert_eq!(decode(Some(serde_json::json!(percent))), Some(percent));
        }
    }

    #[test]
    fn fixed_page_total_migrates_and_rejects_unbounded_values() {
        let decode = |count: Option<serde_json::Value>| {
            let mut value = serde_json::json!({"id": 7, "path": "atlas.pdf", "title": "Atlas"});
            if let Some(count) = count {
                value["fixed_page_count"] = count;
            }
            serde_json::from_value::<BookState>(value)
                .unwrap()
                .fixed_page_count
        };
        assert_eq!(decode(None), None);
        assert_eq!(decode(Some(serde_json::json!(0))), None);
        assert_eq!(decode(Some(serde_json::json!(10_001))), None);
        assert_eq!(decode(Some(serde_json::json!("100"))), None);
        assert_eq!(decode(Some(serde_json::json!(842))), Some(842));
    }

    #[test]
    fn backup_merge_preserves_book_map_flat_mode_and_density() {
        let mut current: BookState = serde_json::from_value(serde_json::json!({
            "id": 7,
            "path": "atlas.pdf",
            "title": "Atlas",
            "size": 100
        }))
        .unwrap();
        let source: BookState = serde_json::from_value(serde_json::json!({
            "id": 7,
            "path": "atlas.pdf",
            "title": "Atlas",
            "size": 100,
            "book_map_flat": true,
            "book_map_pages_per_row": 72
        }))
        .unwrap();
        current.book_map_flat = None;
        current.book_map_pages_per_row = None;

        let (merged, _) = merge_states(&[current], &[source]);
        let bytes = serde_json::to_vec(&merged[0]).unwrap();
        let reopened: BookState = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(reopened.book_map_flat, Some(true));
        assert_eq!(reopened.book_map_pages_per_row, Some(72));
    }
    use std::io::Write;
    use std::sync::atomic::{AtomicUsize, Ordering};

    const EPUB2: &[u8] = include_bytes!("../tests/fixtures/field-notes-epub2.epub");
    const EPUB3: &[u8] = include_bytes!("../tests/fixtures/field-notes-epub3.epub");

    #[cfg(feature = "kindle")]
    #[test]
    fn single_read_pdf_preserves_known_book_identity_and_detects_a_size_change() {
        let scratch = Scratch::new();
        let path = scratch.0.join("single-read.pdf");
        let expected = (0..=255u8).cycle().take(102_400).collect::<Vec<_>>();
        fs::write(&path, &expected).unwrap();
        let library = Library::open(&scratch.0, &scratch.0.join("state.json")).unwrap();
        let entry = library.resolve(&path).unwrap();
        let bytes = crate::fixed_session::pdf_bytes(&path, Some(entry.size)).unwrap();
        let memory_id = fingerprint_bytes(&bytes, DocumentFormat::Pdf.tag());
        assert_eq!(bytes, expected);
        assert_eq!(memory_id, 0x12fc66d5b554deac);
        assert_eq!(library.identify(&entry).unwrap(), memory_id);

        fs::write(&path, &expected[..1000]).unwrap();
        assert!(crate::fixed_session::pdf_bytes(&path, Some(entry.size)).is_err());
        assert!(library.identify(&entry).is_err());
    }

    struct Scratch(PathBuf);

    impl Scratch {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let path = std::env::temp_dir().join(format!(
                "primitive-reader-test-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed),
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn epub3_alias_uses_the_existing_book_provider() {
        let scratch = Scratch::new();
        let path = scratch.0.join("Novel.EPUB3");
        fs::write(&path, EPUB3).unwrap();
        assert_eq!(DocumentFormat::for_path(&path), Some(DocumentFormat::Epub));
        let book = Book::open(&path).unwrap();
        assert!(!book.chapters.is_empty());
        assert!(crate::epub_members::is_folder_book(Path::new(
            "Novel.epub3/mimetype"
        )));
    }

    #[test]
    fn xlsx_is_indexed_as_a_bounded_read_only_document_format() {
        let format = DocumentFormat::for_path(Path::new("Budget.XLSX")).unwrap();
        assert_eq!(format, DocumentFormat::Xlsx);
        assert_eq!(format.max_bytes(), crate::xlsx::MAX_INPUT as u64);
        assert_eq!(format.tag(), b"reader-xlsx\0");
    }

    #[test]
    fn generic_rar_archives_have_a_separate_bounded_library_identity() {
        let format = DocumentFormat::for_path(Path::new("Library.rar")).unwrap();
        assert_eq!(format, DocumentFormat::RarArchive);
        assert_eq!(format.max_bytes(), crate::cbr::MAX_CBR_BYTES);
        assert_eq!(format.tag(), b"reader-generic-rar-v1\0");
    }

    #[test]
    fn reads_and_identifies_an_extracted_epub_as_a_complete_book() {
        let scratch = Scratch::new();
        let root = scratch.0.join("documents");
        let extracted = root.join("Field notes.epub");
        fs::create_dir_all(&extracted).unwrap();
        let mut zip = ZipArchive::new(io::Cursor::new(EPUB3)).unwrap();
        zip.extract(&extracted).unwrap();
        let library = Library::open(&root, &scratch.0.join("state.json")).unwrap();
        let root_rows = library.browse(Path::new("")).unwrap();
        assert!(matches!(root_rows.entries[0].kind, BrowseKind::Folder));
        let inside = library.browse(&root_rows.entries[0].path).unwrap();
        let marker = inside
            .entries
            .iter()
            .find(|entry| crate::epub_members::is_folder_book(&entry.path))
            .unwrap();
        let BrowseKind::Readable(book) = &marker.kind else {
            panic!("Missing extracted book")
        };
        assert_eq!(book.title, "Field notes");
        let identity = library.identify(book).unwrap();
        let mut reading = Book::open(&extracted.join("mimetype")).unwrap();
        assert!(reading.chapters.len() >= 2);
        assert!(reading.chapter(1).unwrap().contains("<body"));
        let chapter = extracted.join(&reading.chapters[1].href);
        let chapter_entry = library.resolve(&chapter).unwrap();
        let (publication, index, href) = library.publication_for_chapter(&chapter_entry).unwrap();
        assert_eq!(publication.path, book.path);
        assert_eq!(index, 1);
        assert_eq!(href, reading.chapters[1].href);
        File::options()
            .append(true)
            .open(&chapter)
            .unwrap()
            .write_all(b" ")
            .unwrap();
        assert_ne!(identity, library.identify(book).unwrap());
        #[cfg(unix)]
        {
            let outside = scratch.0.join("private.txt");
            fs::write(&outside, b"outside publication").unwrap();
            std::os::unix::fs::symlink(&outside, extracted.join("escape.txt")).unwrap();
            assert!(reading.resource("escape.txt").is_err());
            assert!(reading.resource("../private.txt").is_err());
        }
    }

    #[test]
    fn picker_labels_an_encrypted_kindle_book_even_when_it_is_large() {
        let scratch = Scratch::new();
        let path = scratch.0.join("Dictionary.azw");
        let mut header = vec![0; 108];
        header[60..68].copy_from_slice(b"BOOKMOBI");
        header[77] = 1;
        header[81] = 88;
        header[101] = 2;
        header[104..108].copy_from_slice(b"MOBI");
        let mut book = File::create(&path).unwrap();
        book.write_all(&header).unwrap();
        book.set_len(DocumentFormat::Mobi.max_bytes() + 1).unwrap();
        let library = Library::open(&scratch.0, &scratch.0.join("reading.json")).unwrap();
        let items = library.browse(Path::new("")).unwrap();
        assert!(matches!(
            items.entries[0].kind,
            BrowseKind::KindleProtected { .. }
        ));
        assert!(
            library
                .resolve(&path)
                .unwrap_err()
                .to_string()
                .contains("encrypted")
        );
    }

    #[test]
    fn picker_can_open_a_filename_with_an_invisible_character() {
        let scratch = Scratch::new();
        let root = scratch.0.join("documents");
        fs::create_dir(&root).unwrap();
        let actual = Path::new("Field\u{0080}notes.epub");
        fs::write(root.join(actual), EPUB3).unwrap();
        let library = Library::open(&root, &scratch.0.join("state.json")).unwrap();
        let rows = library.browse(Path::new("")).unwrap();
        assert_eq!(rows.entries.len(), 1);
        assert_eq!(rows.entries[0].name, "Field�notes.epub");
        assert_eq!(rows.entries[0].path, actual);
        let book = library.resolve(&rows.entries[0].path).unwrap();
        assert_eq!(book.title, "Field�notes");
        assert!(library.identify(&book).is_ok());
    }

    #[test]
    fn old_margin_values_and_new_overrides_decode_independently() {
        let original: BookPreferences = serde_json::from_str(r#"{"margin":40}"#).unwrap();
        let legacy = original.apply_to(Settings::default());
        assert_eq!(
            (
                legacy.side_margin(),
                legacy.top_margin(),
                legacy.bottom_margin()
            ),
            (40, 40, 40)
        );
        let separate = BookPreferences {
            margin_sides: Some(100),
            margin_top: Some(12),
            margin_bottom: Some(75),
            ..original
        };
        let bytes = serde_json::to_vec(&separate).unwrap();
        let restored: BookPreferences = serde_json::from_slice(&bytes).unwrap();
        let settings = restored.apply_to(Settings::default());
        assert_eq!(
            (
                settings.side_margin(),
                settings.top_margin(),
                settings.bottom_margin()
            ),
            (100, 12, 75)
        );
    }

    #[test]
    fn browses_one_folder_with_known_metadata_and_unavailable_files() {
        let scratch = Scratch::new();
        let root = scratch.0.join("documents");
        for folder in ["Zines", "Books/Series", "Field Notes.epub.SDR", ".hidden"] {
            fs::create_dir_all(root.join(folder)).unwrap();
        }
        fs::write(root.join("Books/Series/Volume 10.txt"), b"ten").unwrap();
        fs::write(root.join("Books/Series/volume 2.txt"), b"two").unwrap();
        // A format Reader does not read. (XPS, used here before, became readable.)
        fs::write(root.join("A document.pages"), b"doc").unwrap();
        fs::write(root.join("Notes.txt"), b"notes").unwrap();
        fs::write(root.join("Launcher.SH"), b"scriptlet").unwrap();
        fs::write(root.join(".private.txt"), b"hidden").unwrap();
        File::create(root.join("Too big.TXT"))
            .unwrap()
            .set_len(crate::loose::MAX_TEXT_INPUT as u64 + 1)
            .unwrap();

        let mut library = Library::open(&root, &scratch.0.join("reader.json")).unwrap();
        let book = library.resolve(Path::new("Notes.txt")).unwrap();
        let saved = library.remember(&book, 1, "Field notes");
        saved.author = Some("Author".into());

        let browse = library.browse(Path::new("")).unwrap();
        assert!(!browse.truncated);
        assert_eq!(
            browse
                .entries
                .iter()
                .map(|entry| entry.name.as_str())
                .collect::<Vec<_>>(),
            [
                "Books",
                "Zines",
                "A document.pages",
                "Notes.txt",
                "Too big.TXT"
            ],
        );
        assert_eq!(browse.entries[0].path, Path::new("Books"));
        assert!(matches!(browse.entries[0].kind, BrowseKind::Folder));
        assert!(matches!(
            browse.entries[2].kind,
            BrowseKind::Unavailable {
                size: 3,
                too_large: false
            },
        ));
        let BrowseKind::Readable(book) = &browse.entries[3].kind else {
            panic!("Text file is missing from the picker");
        };
        assert_eq!(book.title, "Field notes");
        assert_eq!(book.author.as_deref(), Some("Author"));
        assert!(matches!(
            browse.entries[4].kind,
            BrowseKind::Unavailable { size, too_large: true } if size == crate::loose::MAX_TEXT_INPUT as u64 + 1
        ));

        let books = library.browse(Path::new("Books")).unwrap();
        assert_eq!(books.entries.len(), 1);
        assert_eq!(books.entries[0].path, Path::new("Books/Series"));
        let series = library.browse(&books.entries[0].path).unwrap();
        assert_eq!(series.entries.len(), 2);
        assert_eq!(series.entries[0].name, "volume 2.txt");
        assert_eq!(series.entries[1].name, "Volume 10.txt");
        assert!(library.entries().is_empty());
        library.scan().unwrap();
        assert_eq!(library.matching("volume").count(), 2);
    }

    #[test]
    fn rejects_hidden_and_escaping_browse_folders() {
        let scratch = Scratch::new();
        let root = scratch.0.join("documents");
        let outside = scratch.0.join("outside");
        fs::create_dir(&outside).unwrap();
        fs::create_dir_all(root.join("Books")).unwrap();
        fs::create_dir(root.join(".private")).unwrap();
        fs::create_dir(root.join("Notes.epub.sdr")).unwrap();
        fs::write(root.join("Notes.txt"), b"notes").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            symlink(&outside, root.join("outside")).unwrap();
            symlink(root.join("Books"), root.join("alias")).unwrap();
            symlink(root.join("Notes.txt"), root.join("alias.txt")).unwrap();
        }
        let library = Library::open(&root, &scratch.0.join("reader.json")).unwrap();
        let browse = library.browse(Path::new("")).unwrap();
        assert_eq!(browse.entries.len(), 2);
        for path in [
            ".private",
            "../outside",
            "Notes.epub.sdr",
            "Notes.txt",
            "Books/../Books",
        ] {
            let error = library.browse(Path::new(path)).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::PermissionDenied, "{path}");
        }
        assert!(library.browse(&outside).is_err());
        #[cfg(unix)]
        for path in ["outside", "alias", "alias.txt"] {
            let error = library.browse(Path::new(path)).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::PermissionDenied, "{path}");
        }
    }

    #[test]
    fn folder_browse_reports_truncation_at_the_depth_limit() {
        let scratch = Scratch::new();
        let root = scratch.0.join("documents");
        let folder = PathBuf::from_iter(std::iter::repeat_n("folder", MAX_PATH_DEPTH - 1));
        fs::create_dir_all(root.join(&folder).join("deeper")).unwrap();
        fs::write(root.join(&folder).join("Notes.txt"), b"notes").unwrap();
        let library = Library::open(&root, &scratch.0.join("reader.json")).unwrap();
        let browse = library.browse(&folder).unwrap();
        assert!(browse.truncated);
        assert_eq!(browse.entries.len(), 1);
        assert_eq!(browse.entries[0].name, "Notes.txt");
        assert!(library.browse(&folder.join("deeper")).is_err());
    }

    #[test]
    fn next_comic_uses_natural_filename_order_within_the_same_folder() {
        let scratch = Scratch::new();
        let root = scratch.0.join("documents");
        fs::create_dir_all(root.join("Manga/Other")).unwrap();
        for path in [
            "Manga/Volume 10.cbz",
            "Manga/Volume 2.cbt",
            "Manga/Volume 02.cbt",
            "Manga/Volume 1.cbz",
            "Manga/Volume 3.pdf",
            "Manga/Other/Volume 4.cbt",
            "Volume 8.cbz",
            "Volume 11.cbt",
        ] {
            fs::write(root.join(path), b"fixture").unwrap();
        }
        let mut library = Library::open(&root, &scratch.0.join("state.json")).unwrap();
        library.scan().unwrap();
        let entry = |path: &str| {
            library
                .entries()
                .iter()
                .find(|book| book.path == Path::new(path))
                .unwrap()
        };
        let next = |path| {
            library
                .next_comic_in_folder(entry(path))
                .map(|book| book.path.as_path())
        };

        assert_eq!(
            next("Manga/Volume 1.cbz"),
            Some(Path::new("Manga/Volume 02.cbt"))
        );
        assert_eq!(
            next("Manga/Volume 02.cbt"),
            Some(Path::new("Manga/Volume 2.cbt"))
        );
        assert_eq!(
            next("Manga/Volume 2.cbt"),
            Some(Path::new("Manga/Volume 10.cbz"))
        );
        assert_eq!(next("Volume 8.cbz"), Some(Path::new("Volume 11.cbt")));
        assert_eq!(next("Manga/Volume 10.cbz"), None);
        assert_eq!(next("Manga/Volume 3.pdf"), None);
        assert_eq!(next("Manga/Other/Volume 4.cbt"), None);
    }

    #[test]
    fn same_title_books_keep_separate_state_after_rename() {
        let scratch = Scratch::new();
        let root = scratch.0.join("documents");
        let state_path = scratch.0.join("reader.json");
        fs::create_dir_all(root.join("other")).unwrap();
        fs::write(root.join("Field Notes.epub"), EPUB3).unwrap();
        fs::write(root.join("other/Field Notes.EPUB"), EPUB2).unwrap();

        let mut library = Library::open(&root, &state_path).unwrap();
        library.scan().unwrap();
        assert_eq!(library.entries().len(), 2);
        let first = library.resolve(&root.join("Field Notes.epub")).unwrap();
        let second = library
            .resolve(Path::new("other/Field Notes.EPUB"))
            .unwrap();
        let id = library.identify(&first).unwrap();
        let other_id = library.identify(&second).unwrap();
        assert_eq!(id, 0xfb0c855bfa08f86a);
        assert_ne!(id, other_id);

        let anchor = Anchor {
            raw_caret: None,
            illustration: None,
            side_bias: None,
            book: 1,
            chapter: "chapter.xhtml".into(),
            revision: 2,
            block: 3,
            offset: 4,
        };
        let position = ReadingPosition {
            chapter: 1,
            page: 3,
            anchor: Some(anchor.clone()),
        };
        let first_state = library.remember(&first, id, "Field Notes");
        first_state.position = Some(position.clone());
        first_state.preferences.font_size = Some(54.0);
        first_state.bookmarks.push(Bookmark {
            note: None,
            updated_at: None,
            chapter_title: None,
            created_at: None,
            label: "Beginning".into(),
            position: position.clone(),
        });
        first_state.highlights.push(Highlight {
            edited_text: None,
            updated_at: None,
            chapter_title: None,
            color: Default::default(),
            created_at: None,
            style: Default::default(),
            selection: TextSelection {
                start: anchor.clone(),
                end: Anchor {
                    raw_caret: None,
                    offset: 8,
                    ..anchor
                },
                text: "tide".into(),
            },
            note: Some("A passage to revisit".into()),
        });
        library
            .remember(&second, other_id, "Field Notes")
            .preferences
            .margin = Some(48);
        library
            .save_with(|path, bytes| {
                let temporary = path.with_extension("tmp");
                fs::write(&temporary, bytes)?;
                fs::rename(temporary, path)
            })
            .unwrap();

        fs::rename(root.join(&first.path), root.join("other/Renamed.epub")).unwrap();
        let mut library = Library::open(&root, &state_path).unwrap();
        library.scan().unwrap();
        assert_eq!(library.recents()[0].id, other_id);
        let saved = library.state(id).unwrap();
        let relocated = library.locate(saved).unwrap();
        assert_eq!(relocated.path, Path::new("other/Renamed.epub"));
        assert_eq!(library.identify(&relocated).unwrap(), id);
        assert_eq!(saved.position.as_ref(), Some(&position));
        assert_eq!(
            saved.preferences.apply_to(Settings::default()).font_size,
            54.0
        );
        assert_eq!(saved.bookmarks[0].position, position);
        assert_eq!(saved.highlights[0].selection.text, "tide");
        assert_eq!(
            saved.highlights[0].note.as_deref(),
            Some("A passage to revisit")
        );
        assert_eq!(
            library.state(other_id).unwrap().preferences.margin,
            Some(48)
        );
        assert!(library.state(other_id).unwrap().position.is_none());
        assert_eq!(
            library.remember(&relocated, id, "Field Notes").path,
            relocated.path
        );
        assert_eq!(library.recents()[0].id, id);
    }

    #[test]
    fn custom_book_cover_path_is_document_scoped_and_persists_with_library_state() {
        let scratch = Scratch::new();
        let root = scratch.0.join("documents");
        fs::create_dir(&root).unwrap();
        fs::write(root.join("cover.png"), b"bounded image fixture").unwrap();
        fs::write(root.join("notes.txt"), b"not an image").unwrap();
        let state_path = scratch.0.join("reader.json");
        let mut library = Library::open(&root, &state_path).unwrap();
        let book = LibraryBook {
            path: PathBuf::from("Field Notes.epub"),
            title: "Field Notes".into(),
            author: None,
            size: 1,
            format: DocumentFormat::Epub,
            searchable: String::new(),
        };
        library.remember(&book, 42, "Field Notes");

        library
            .set_custom_cover(42, Some(PathBuf::from("cover.png")))
            .unwrap();
        assert_eq!(library.custom_cover_path(42), Some(Path::new("cover.png")));
        assert!(
            library
                .set_custom_cover(42, Some(PathBuf::from("../cover.png")))
                .is_err()
        );
        assert!(
            library
                .set_custom_cover(42, Some(PathBuf::from("notes.txt")))
                .is_err()
        );
        library
            .save_with(|path, bytes| fs::write(path, bytes))
            .unwrap();

        let mut reopened = Library::open(&root, &state_path).unwrap();
        assert_eq!(reopened.custom_cover_path(42), Some(Path::new("cover.png")));
        reopened.set_custom_cover(42, None).unwrap();
        assert_eq!(reopened.custom_cover_path(42), None);
    }

    #[test]
    fn scans_and_identifies_loose_formats_with_the_reader_limits() {
        let scratch = Scratch::new();
        let root = scratch.0.join("documents");
        fs::create_dir(&root).unwrap();
        let text = b"<html><body><p>A tide.</p></body></html>";
        fs::write(root.join("Notes.TXT"), text).unwrap();
        fs::write(root.join("Notes.XHTML"), text).unwrap();
        fs::write(
            root.join("Notes.FB2"),
            b"<FictionBook><body><section><p>A tide.</p></section></body></FictionBook>",
        )
        .unwrap();
        File::create(root.join("large.txt"))
            .unwrap()
            .set_len(crate::loose::MAX_TEXT_INPUT as u64 + 1)
            .unwrap();
        fs::write(root.join("other.dat"), text).unwrap();
        let mut library = Library::open(&root, &scratch.0.join("reader.json")).unwrap();
        library.scan().unwrap();
        assert_eq!(library.entries().len(), 3);
        let plain = library.resolve(Path::new("Notes.TXT")).unwrap();
        let xhtml = library.resolve(Path::new("Notes.XHTML")).unwrap();
        assert!(library.resolve(Path::new("large.txt")).is_err());
        let id = library.identify(&xhtml).unwrap();
        assert_ne!(id, library.identify(&plain).unwrap());
        let fb2 = library.resolve(Path::new("Notes.FB2")).unwrap();
        assert_ne!(id, library.identify(&fb2).unwrap());
        library.remember(&xhtml, id, "Story");

        fs::rename(root.join("Notes.XHTML"), root.join("Renamed.HTML")).unwrap();
        library.scan().unwrap();
        let moved = library.locate(library.state(id).unwrap()).unwrap();
        assert_eq!(moved.path, Path::new("Renamed.HTML"));
        assert_eq!(library.identify(&moved).unwrap(), id);
    }

    #[test]
    fn scans_fixed_formats_and_identifies_their_content_across_renames() {
        let scratch = Scratch::new();
        let root = scratch.0.join("documents");
        fs::create_dir(&root).unwrap();
        let input = b"fixed-page test data";
        for name in [
            "sample.PDF",
            "sample.JPG",
            "sample.JXR",
            "sample.ICO",
            "sample.QOI",
            "sample.FF",
            "sample.TGA",
            "sample.PNG",
            "sample.DJV",
            "sample.GIF",
            "sample.BMP",
            "sample.PPM",
        ] {
            fs::write(root.join(name), input).unwrap();
        }
        fs::write(root.join("archive.CBZ"), EPUB3).unwrap();
        File::create(root.join("oversized.pdf"))
            .unwrap()
            .set_len(DocumentFormat::Pdf.max_bytes() + 1)
            .unwrap();

        let mut library = Library::open(&root, &scratch.0.join("reader.json")).unwrap();
        library.scan().unwrap();
        assert_eq!(library.entries().len(), 13);
        let mut ids = HashSet::new();
        for (name, format) in [
            ("sample.PDF", DocumentFormat::Pdf),
            ("sample.DJV", DocumentFormat::Djvu),
            ("sample.JPG", DocumentFormat::Jpeg),
            ("sample.JXR", DocumentFormat::JpegXr),
            ("sample.ICO", DocumentFormat::Ico),
            ("sample.QOI", DocumentFormat::Qoi),
            ("sample.FF", DocumentFormat::Farbfeld),
            ("sample.TGA", DocumentFormat::Tga),
            ("sample.PNG", DocumentFormat::Png),
            ("sample.GIF", DocumentFormat::Gif),
            ("sample.BMP", DocumentFormat::Bmp),
            ("sample.PPM", DocumentFormat::Pnm),
            ("archive.CBZ", DocumentFormat::Cbz),
        ] {
            let book = library.resolve(Path::new(name)).unwrap();
            assert_eq!(book.format, format);
            assert!(ids.insert(library.identify(&book).unwrap()));
        }
        for ext in ["PNM", "PBM", "PGM", "PPM", "PAM"] {
            let name = format!("image.{ext}");
            let format = DocumentFormat::for_path(Path::new(&name)).unwrap();
            assert_eq!(format, DocumentFormat::Pnm);
            assert!(format.is_still_image());
            assert_eq!(format.max_bytes(), MAX_IMAGE_BYTES);
        }
        for ext in ["JXR", "WDP", "HDP"] {
            let format = DocumentFormat::for_path(Path::new(&format!("image.{ext}"))).unwrap();
            assert_eq!(format, DocumentFormat::JpegXr);
            assert!(format.is_still_image());
            assert!(format.is_image());
            assert_eq!(format.max_bytes(), MAX_IMAGE_BYTES);
        }
        for (extension, expected) in [
            ("ICO", DocumentFormat::Ico),
            ("QOI", DocumentFormat::Qoi),
            ("FF", DocumentFormat::Farbfeld),
        ] {
            let path = PathBuf::from(format!("image.{extension}"));
            let format = DocumentFormat::for_path(&path).unwrap();
            assert_eq!(format, expected);
            assert!(format.is_still_image());
            assert!(format.is_image());
            assert_eq!(format.max_bytes(), MAX_IMAGE_BYTES);
        }
        let tga = DocumentFormat::for_path(Path::new("image.TGA")).unwrap();
        assert_eq!(tga, DocumentFormat::Tga);
        assert!(tga.is_still_image());
        assert!(tga.is_image());
        assert_eq!(tga.max_bytes(), MAX_IMAGE_BYTES);
        let jpeg = library.resolve(Path::new("sample.JPG")).unwrap();
        let id = library.identify(&jpeg).unwrap();
        library.remember(&jpeg, id, "A photograph");
        fs::rename(root.join("sample.JPG"), root.join("renamed.jpeg")).unwrap();
        library.scan().unwrap();
        let moved = library.locate(library.state(id).unwrap()).unwrap();
        assert_eq!(moved.path, Path::new("renamed.jpeg"));
        assert_eq!(library.identify(&moved).unwrap(), id);
        let djvu = library.resolve(Path::new("sample.DJV")).unwrap();
        let djvu_id = library.identify(&djvu).unwrap();
        library.remember(&djvu, djvu_id, "A scan");
        fs::rename(root.join("sample.DJV"), root.join("renamed.djvu")).unwrap();
        library.scan().unwrap();
        let moved = library.locate(library.state(djvu_id).unwrap()).unwrap();
        assert_eq!(moved.path, Path::new("renamed.djvu"));
        assert_eq!(library.identify(&moved).unwrap(), djvu_id);
    }

    #[test]
    fn filtering_folds_titles_and_paths_and_reads_selected_metadata() {
        let scratch = Scratch::new();
        let root = scratch.0.join("docs");
        let state_path = scratch.0.join("reader.json");
        let folder = root.join("Schriften");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("Đe\u{302}m Straße Σ.epub"), EPUB3).unwrap();
        fs::write(root.join("Other.epub"), EPUB2).unwrap();
        let mut library = Library::open(&root, &state_path).unwrap();
        library.scan().unwrap();
        assert_eq!(library.matching("   ").count(), 2);
        assert_eq!(library.matching("other Straße").count(), 0);
        let entry = library
            .matching("SCHRIFTEN ĐÊM STRASSE ς")
            .next()
            .unwrap()
            .clone();
        let meta = library.metadata(&entry).unwrap();
        assert_eq!(meta.title, "Field Notes at Dusk (EPUB 3)");
        assert_eq!(meta.author.as_deref(), Some("PrimitiveOS"));
        assert!(meta.supports_alternate_reflow_engine);

        let id = library.identify(&entry).unwrap();
        library.remember(&entry, id, &meta.title);
        assert_eq!(library.matching("DUSK Schriften").count(), 1);
        library
            .save_with(|path, bytes| fs::write(path, bytes))
            .unwrap();
        let mut reopened = Library::open(&root, &state_path).unwrap();
        reopened.scan().unwrap();
        assert_eq!(reopened.matching("DUSK Schriften").count(), 1);
    }

    #[test]
    fn discovers_packed_fictionbook_and_uses_its_shared_size_limit() {
        let scratch = Scratch::new();
        let root = scratch.0.join("docs");
        fs::create_dir(&root).unwrap();
        let path = root.join("Shore.FB2.ZIP");
        let mut archive = zip::ZipWriter::new(File::create(&path).unwrap());
        archive
            .start_file("story.fb2", zip::write::SimpleFileOptions::default())
            .unwrap();
        archive.write_all(br#"<FictionBook xmlns="http://www.gribuser.ru/xml/fictionbook/2.0"><description><title-info><book-title>Shore Notes</book-title><author><first-name>Linh</first-name><last-name>Tran</last-name></author></title-info></description><body><section><p>A tide.</p></section></body></FictionBook>"#).unwrap();
        archive.finish().unwrap();
        let mut library = Library::open(&root, &scratch.0.join("reader.json")).unwrap();
        library.scan().unwrap();
        let entry = library.entries().first().unwrap();
        assert_eq!(entry.format, DocumentFormat::Fb2);
        assert_eq!(entry.format.max_bytes(), MAX_FB2_INPUT as u64);
        let metadata = library.metadata(entry).unwrap();
        assert_eq!(metadata.title, "Shore Notes");
        assert_eq!(metadata.author.as_deref(), Some("Linh Tran"));
        assert!(metadata.supports_alternate_reflow_engine);
        assert!(library.identify(entry).is_ok());
    }

    #[test]
    fn fb3_is_selectable_and_uses_publisher_metadata_in_the_file_picker() {
        let scratch = Scratch::new();
        let root = scratch.0.join("docs");
        fs::create_dir(&root).unwrap();
        let path = root.join("Field copy.FB3");
        fs::copy(crate::test_fixture("harbor-survey.fb3"), &path).unwrap();
        let mut library = Library::open(&root, &scratch.0.join("reader.json")).unwrap();
        library.scan().unwrap();
        let entry = library.resolve(Path::new("Field copy.FB3")).unwrap();
        assert_eq!(entry.format, DocumentFormat::Fb3);
        assert_eq!(entry.format.max_bytes(), crate::fb3::MAX_INPUT as u64);
        let metadata = library.metadata(&entry).unwrap();
        assert_eq!(metadata.title, "Harbor Survey");
        assert_eq!(metadata.author.as_deref(), Some("Mara Vale"));
        assert!(metadata.supports_alternate_reflow_engine);
        assert!(library.identify(&entry).is_ok());
    }

    #[test]
    fn discovers_markdown_and_checks_kindle_container_contents_when_opened() {
        let scratch = Scratch::new();
        fs::write(scratch.0.join("Notebook.MARKDOWN"), b"# Tides\n\nA note.\n").unwrap();
        fs::write(scratch.0.join("Database.PDB"), b"not a Palm document").unwrap();
        fs::write(scratch.0.join("Invalid.AZW3"), b"invalid Kindle container").unwrap();
        let mut library = Library::open(&scratch.0, &scratch.0.join("reader.json")).unwrap();
        library.scan().unwrap();
        assert_eq!(library.entries().len(), 3);
        let markdown = library.resolve(Path::new("Notebook.MARKDOWN")).unwrap();
        let mobi = library.resolve(Path::new("Database.PDB")).unwrap();
        assert_eq!(markdown.format, DocumentFormat::Markdown);
        assert_eq!(mobi.format, DocumentFormat::Mobi);
        assert_eq!(mobi.format.max_bytes(), MAX_MOBI_BYTES as u64);
        assert!(
            library
                .metadata(&markdown)
                .unwrap()
                .supports_alternate_reflow_engine
        );
        assert!(library.metadata(&mobi).is_err());
        let id = library.identify(&markdown).unwrap();
        library.remember(&markdown, id, "Notebook");
        fs::rename(
            scratch.0.join("Notebook.MARKDOWN"),
            scratch.0.join("Tides.md"),
        )
        .unwrap();
        library.scan().unwrap();
        assert_eq!(
            library.locate(library.state(id).unwrap()).unwrap().path,
            Path::new("Tides.md")
        );
        let kf8 = library.resolve(Path::new("Invalid.AZW3")).unwrap();
        assert_eq!(kf8.format, DocumentFormat::Mobi);
        assert!(library.metadata(&kf8).is_err());
    }

    #[test]
    fn pdf_highlight_round_trips_and_rejects_invalid_or_oversized_marks() {
        let scratch = Scratch::new();
        let root = scratch.0.join("docs");
        let state_path = scratch.0.join("reader.json");
        fs::create_dir(&root).unwrap();
        fs::write(root.join("Book.pdf"), b"PDF fixture").unwrap();
        let mut library = Library::open(&root, &state_path).unwrap();
        let entry = library.resolve(Path::new("Book.pdf")).unwrap();
        let id = library.identify(&entry).unwrap();
        let saved = library.remember(&entry, id, "Book");
        let bounds = PdfTextRect {
            x0: 0.2,
            y0: 0.3,
            x1: 0.5,
            y1: 0.4,
        };
        let mark = PdfHighlight {
            edited_text: None,
            updated_at: None,
            chapter_title: None,
            color: Default::default(),
            created_at: None,
            style: Default::default(),
            continuation: Vec::new(),
            page: 2,
            bounds: vec![bounds],
            text: "a passage".into(),
            note: Some("One note".into()),
        };
        saved.add_pdf_highlight(mark.clone()).unwrap();
        assert!(
            saved
                .add_pdf_highlight(PdfHighlight {
                    edited_text: None,
                    updated_at: None,
                    chapter_title: None,
                    color: Default::default(),
                    bounds: vec![PdfTextRect {
                        x0: f32::NAN,
                        ..bounds
                    }],
                    ..mark.clone()
                })
                .is_err()
        );
        assert!(
            saved
                .add_pdf_highlight(PdfHighlight {
                    edited_text: None,
                    updated_at: None,
                    chapter_title: None,
                    color: Default::default(),
                    bounds: vec![bounds; MAX_PDF_HIGHLIGHT_BOUNDS + 1],
                    ..mark.clone()
                })
                .is_err()
        );
        assert!(
            saved
                .add_pdf_highlight(PdfHighlight {
                    edited_text: None,
                    updated_at: None,
                    chapter_title: None,
                    color: Default::default(),
                    note: Some("x".repeat(MAX_NOTE_BYTES + 1)),
                    ..mark.clone()
                })
                .is_err()
        );
        library
            .save_with(|path, bytes| fs::write(path, bytes))
            .unwrap();
        let reopened = Library::open(&root, &state_path).unwrap();
        assert_eq!(
            reopened.state(id).unwrap().pdf_highlights,
            vec![mark.clone()]
        );

        let saved = library.remember(&entry, id, "Book");
        saved
            .pdf_highlights
            .resize(MAX_PDF_HIGHLIGHTS, mark.clone());
        assert!(saved.add_pdf_highlight(mark).is_err());
        let old: BookState =
            serde_json::from_str(r#"{"id":7,"path":"old.pdf","title":"Old"}"#).unwrap();
        assert!(old.pdf_highlights.is_empty());
    }

    #[test]
    fn continued_pdf_highlights_validate_reading_order_quote_boundaries_and_old_records() {
        let bounds = vec![PdfTextRect {
            x0: 0.1,
            y0: 0.1,
            x1: 0.2,
            y1: 0.2,
        }];
        let mut single = PdfHighlight {
            edited_text: None,
            updated_at: None,
            chapter_title: None,
            color: Default::default(),
            created_at: None,
            style: Default::default(),
            page: 5,
            bounds: bounds.clone(),
            text: "First".into(),
            note: None,
            continuation: vec![],
        };
        let old = serde_json::to_value(&single).unwrap();
        assert!(old.get("continuation").is_none());
        assert_eq!(serde_json::from_value::<PdfHighlight>(old).unwrap(), single);
        single.text.push_str("\nÉcluse");
        single.continuation.push(HighlightPage {
            page: 6,
            bounds: bounds.clone(),
            text_offset: 6,
        });
        assert!(single.is_valid());
        assert_eq!(
            single.parts().map(|(_, _, part)| part).collect::<Vec<_>>(),
            ["First", "Écluse"]
        );
        for (page, offset) in [(5, 6), (7, 6), (6, 0), (6, 7), (6, usize::MAX)] {
            let mut invalid = single.clone();
            invalid.continuation[0].page = page;
            invalid.continuation[0].text_offset = offset;
            assert!(!invalid.is_valid());
        }
        single.continuation[0].bounds[0].x1 = 1.2;
        assert!(!single.is_valid());
    }

    #[test]
    fn fixed_display_options_default_for_old_books_and_validate_independently() {
        let legacy: FixedPreferences = serde_json::from_str(r#"{"width_fit":true}"#).unwrap();
        assert!(legacy.width_fit);
        assert!(!legacy.dither);
        assert_eq!(legacy.continuous_gap, 0);
        assert_eq!(legacy.scan_white_level, None);
        assert_eq!(legacy.zoom_overlap_h(), 40);
        assert_eq!(legacy.zoom_overlap_v(), 40);
        assert!(!legacy.zoom_direction_vertical());
        assert!(!legacy.zoom_bottom_to_top());
        assert_eq!(legacy.djvu_render_mode, None);

        let djvu_mode: FixedPreferences =
            serde_json::from_str(r#"{"djvu_render_mode":"color_background"}"#).unwrap();
        assert_eq!(
            djvu_mode.djvu_render_mode,
            Some(crate::djvu::DjvuRenderMode::ColorBackground)
        );
        assert_eq!(
            serde_json::from_slice::<FixedPreferences>(&serde_json::to_vec(&djvu_mode).unwrap())
                .unwrap(),
            djvu_mode
        );
        assert_eq!(
            serde_json::from_str::<FixedPreferences>(r#"{"djvu_render_mode":"color"}"#)
                .unwrap()
                .djvu_render_mode,
            None
        );

        let options: FixedPreferences = serde_json::from_str(
            r#"{"dither":true,"dewatermark":true,"scan_white_level":900,"continuous_gap":999999,
               "zoom_overlap_h":67,"zoom_overlap_v":0,"zoom_direction_vertical":true,
               "zoom_bottom_to_top":true}"#,
        )
        .unwrap();
        assert!(options.dither);
        assert!(options.dewatermark);
        assert_eq!(options.continuous_gap, MAX_CONTINUOUS_GAP);
        assert_eq!(options.scan_white_level, None);
        assert_eq!(options.zoom_overlap_h(), 67);
        assert_eq!(options.zoom_overlap_v(), 0);
        assert!(options.zoom_direction_vertical());
        assert!(options.zoom_bottom_to_top());
        let saved = FixedPreferences {
            scan_white_level: Some(235),
            ..options
        };
        let reopened: FixedPreferences =
            serde_json::from_slice(&serde_json::to_vec(&saved).unwrap()).unwrap();
        assert_eq!(reopened, saved);
        assert!(reopened.dewatermark);
        assert_eq!(reopened.zoom_overlap_h(), 67);
        assert_eq!(reopened.zoom_overlap_v(), 0);
        assert!(reopened.zoom_direction_vertical());
        assert!(reopened.zoom_bottom_to_top());
        let invalid: FixedPreferences =
            serde_json::from_str(r#"{"zoom_overlap_h":91,"zoom_overlap_v":255}"#).unwrap();
        assert_eq!(invalid.zoom_overlap_h, None);
        assert_eq!(invalid.zoom_overlap_v, None);
        assert_eq!(
            FixedPreferences {
                scan_white_level: Some(120),
                ..saved
            }
            .normalized()
            .scan_white_level,
            Some(120)
        );
        assert_eq!(
            FixedPreferences {
                scan_white_level: Some(u8::MAX),
                ..saved
            }
            .normalized()
            .scan_white_level,
            None
        );
    }

    #[test]
    fn fixed_page_position_memory_is_bounded_and_round_trips() {
        let mut state: BookState =
            serde_json::from_str(r#"{"id":7,"path":"scan.pdf","title":"Scan"}"#).unwrap();
        assert!(state.fixed_page_positions_are_valid());
        assert!(state.remember_fixed_page_position(12, 0.75));
        assert!(state.remember_fixed_page_position(12, 0.0));
        assert!(!state.fixed_page_positions.contains_key(&12));
        assert!(state.remember_fixed_page_position(12, 0.75));
        assert!(!state.remember_fixed_page_position(12, f32::NAN));
        let bytes = serde_json::to_vec(&state).unwrap();
        let restored: BookState = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(restored.fixed_page_positions.get(&12), Some(&0.75));
        assert!(restored.fixed_page_positions_are_valid());

        let mut invalid = restored;
        invalid.fixed_page_positions.insert(13, 1.01);
        assert!(!invalid.fixed_page_positions_are_valid());

        let mut bounded: BookState =
            serde_json::from_str(r#"{"id":8,"path":"large.pdf","title":"Large"}"#).unwrap();
        for page in 0..MAX_FIXED_PAGE_POSITIONS {
            bounded.remember_fixed_page_position(page, 0.5);
        }
        assert_eq!(bounded.fixed_page_positions.len(), MAX_FIXED_PAGE_POSITIONS);
        assert!(bounded.remember_fixed_page_position(10_000, 0.25));
        assert_eq!(bounded.fixed_page_positions.len(), MAX_FIXED_PAGE_POSITIONS);
        assert_eq!(bounded.fixed_page_positions.get(&10_000), Some(&0.25));
        assert!(bounded.fixed_page_positions_are_valid());
    }

    #[test]
    fn fixed_text_reflow_direction_defaults_to_ltr_and_round_trips_vertical_mode() {
        let legacy: FixedPreferences = serde_json::from_str(r#"{"width_fit":true}"#).unwrap();
        assert_eq!(legacy.fixed_text_reflow_direction, None);
        assert_eq!(
            legacy.fixed_text_reflow_direction.unwrap_or_default(),
            FixedTextReflowDirection::LeftToRight
        );

        let saved = FixedPreferences {
            fixed_text_reflow_direction: Some(FixedTextReflowDirection::TopToBottomRightToLeft),
            ..FixedPreferences::default()
        };
        let reopened =
            serde_json::from_slice::<FixedPreferences>(&serde_json::to_vec(&saved).unwrap())
                .unwrap();
        assert_eq!(reopened, saved);
    }

    #[test]
    fn fixed_scan_reflow_direction_defaults_to_ltr_and_round_trips_vertical_mode() {
        let legacy: FixedPreferences = serde_json::from_str(r#"{"width_fit":true}"#).unwrap();
        assert_eq!(legacy.fixed_reflow_direction, None);
        assert_eq!(
            legacy.fixed_reflow_direction.unwrap_or_default(),
            FixedReflowDirection::LeftToRight
        );

        let saved = FixedPreferences {
            fixed_reflow_direction: Some(FixedReflowDirection::TopToBottomRightToLeft),
            ..FixedPreferences::default()
        };
        let reopened =
            serde_json::from_slice::<FixedPreferences>(&serde_json::to_vec(&saved).unwrap())
                .unwrap();
        assert_eq!(reopened, saved);
    }

    #[test]
    fn fixed_scan_reflow_quality_defaults_to_stock_and_round_trips() {
        let legacy: FixedPreferences = serde_json::from_str(r#"{"width_fit":true}"#).unwrap();
        assert_eq!(legacy.fixed_reflow_quality, None);
        assert_eq!(
            legacy.fixed_reflow_quality.unwrap_or_default(),
            FixedReflowQuality::Default
        );

        let saved = FixedPreferences {
            fixed_reflow_quality: Some(FixedReflowQuality::High),
            ..FixedPreferences::default()
        }
        .normalized();
        let reopened =
            serde_json::from_slice::<FixedPreferences>(&serde_json::to_vec(&saved).unwrap())
                .unwrap();
        assert_eq!(reopened, saved);
        assert_eq!(
            reopened.fixed_reflow_quality,
            Some(FixedReflowQuality::High)
        );
    }

    #[test]
    fn fixed_tile_zoom_round_trips_with_continuous_scroll_and_invalid_values_keep_legacy_zoom() {
        let view: FixedPreferences = serde_json::from_str(
            r#"{"zoom":2,"width_fit":true,"continuous":true,"tile_zoom":{"axis":"columns","count_tenths":20,"width_factor":1.6}}"#,
        ).unwrap();
        assert_eq!(view.tile_zoom.unwrap().axis, FixedTileAxis::Columns);
        assert_eq!(view.zoom, 0);
        assert!(!view.width_fit && view.continuous);
        let saved = serde_json::to_vec(&view).unwrap();
        assert_eq!(
            serde_json::from_slice::<FixedPreferences>(&saved).unwrap(),
            view
        );

        let old: FixedPreferences = serde_json::from_str(
            r#"{"zoom":2,"width_fit":true,"tile_zoom":{"axis":"rows","count_tenths":81,"width_factor":0.0}}"#,
        ).unwrap();
        assert!(old.tile_zoom.is_none());
        assert!(old.width_fit);
        assert_eq!(old.zoom, 2);
    }

    #[test]
    fn scan_gamma_keeps_legacy_adaptive_contrast_and_serializes_only_an_active_value() {
        let legacy: FixedPreferences = serde_json::from_str(r#"{"scan_contrast":true}"#).unwrap();
        assert!(legacy.scan_contrast);
        assert_eq!(legacy.scan_gamma_tenths, None);
        for raw in ["7", "501", "65536", r#""dark""#] {
            let malformed = format!(r#"{{"scan_contrast":true,"scan_gamma_tenths":{raw}}}"#);
            assert_eq!(
                serde_json::from_str::<FixedPreferences>(&malformed).unwrap(),
                legacy
            );
        }
        let explicit: FixedPreferences =
            serde_json::from_str(r#"{"scan_contrast":true,"scan_gamma_tenths":23}"#).unwrap();
        assert!(!explicit.scan_contrast);
        assert_eq!(explicit.scan_gamma_tenths, Some(23));
        let stored = serde_json::to_vec(&explicit).unwrap();
        assert_eq!(
            serde_json::from_slice::<FixedPreferences>(&stored).unwrap(),
            explicit
        );
        let neutral: FixedPreferences =
            serde_json::from_str(r#"{"scan_contrast":true,"scan_gamma_tenths":10}"#).unwrap();
        assert_eq!(neutral, FixedPreferences::default());
        assert!(
            !serde_json::to_string(&neutral)
                .unwrap()
                .contains("scan_gamma_tenths")
        );
    }

    #[test]
    fn fixed_view_recovers_unusable_fields_and_preserves_progress() {
        let state: BookState = serde_json::from_str(
            r#"{
            "id":7,"path":"old.cbz","title":"Comic","position":{"chapter":0,"page":3},
            "fixed_preferences":{"zoom":99,"turns":259,"width_fit":true,"offset_x":1e40,
                                 "offset_y":null,"right_to_left":true,"scan_contrast":"higher",
                                 "crop":{"x0":0.1,"y0":0.2,"x1":0.11,"y1":0.8}}
        }"#,
        )
        .unwrap();
        assert_eq!(state.position.unwrap().page, 3);
        assert_eq!(
            state.fixed_preferences,
            FixedPreferences {
                zoom: 4,
                zoom_factor_hundredths: None,
                manual_zoom: false,
                precise_scale: None,
                tile_zoom: None,
                zoom_columns_tenths: None,
                zoom_rows_tenths: None,
                zoom_fit_axis: None,
                turns: 3,
                content_fit: None,
                width_fit: true,
                height_fit: false,
                continuous: false,
                spread: false,
                continuous_return_spread: false,
                djvu_render_mode: None,
                scan_contrast: false,
                scan_gamma_tenths: None,
                dither: false,
                continuous_gap: 0,
                scan_white_level: None,
                dewatermark: false,
                background_cleanup: false,
                straighten_limit: 0,
                force_ocr: false,
                panel_zoom_enabled: None,
                panel_zoom_fallback_to_text_selection: None,
                offset_x: MAX_FIXED_OFFSET,
                offset_y: 0.0,
                right_to_left: true,
                zoom_overlap_h: None,
                zoom_overlap_v: None,
                page_overlap_enabled: false,
                page_overlap_style: None,
                zoom_direction_vertical: None,
                zoom_bottom_to_top: None,
                epub_spread: None,
                epub_right_to_left: None,
                crop: None,
                crop_margin_hundredths: None,
                semi_auto_crop: false,
                continuous_crop: None,
                fixed_reflow_spacing: None,
                fixed_reflow_columns: None,
                fixed_reflow_word_gap: None,
                fixed_reflow_alignment: None,
                fixed_reflow_direction: None,
                fixed_text_reflow_direction: None,
                fixed_text_reflow: false,
                fixed_reflow_text_scale: None,
                fixed_reflow_quality: None,
                fixed_reflow_text_height: None,
            }
        );
        assert!(state.fixed_preferences.is_valid());
        let invalid = FixedPreferences {
            offset_y: f32::NAN,
            height_fit: true,
            ..state.fixed_preferences
        };
        assert!(!invalid.is_valid());
        assert_eq!(invalid.normalized(), state.fixed_preferences);
        let conflicting: FixedPreferences =
            serde_json::from_str(r#"{"width_fit":true,"height_fit":true}"#).unwrap();
        assert!(conflicting.width_fit);
        assert!(!conflicting.height_fit);
        let crop: FixedPreferences =
            serde_json::from_str(r#"{"crop":{"x0":0.1,"y0":0.2,"x1":0.9,"y1":0.8}}"#).unwrap();
        assert_eq!(crop.crop.unwrap().x1, 0.9);
        assert!(crop.is_valid());
        assert_eq!(
            serde_json::from_slice::<FixedPreferences>(&serde_json::to_vec(&crop).unwrap())
                .unwrap(),
            crop
        );
        let old: BookState =
            serde_json::from_str(r#"{"id":7,"path":"old.cbz","title":"Comic"}"#).unwrap();
        assert_eq!(old.fixed_preferences, FixedPreferences::default());
        assert_eq!(old.rating, None);
        assert_eq!(old.review, None);
    }

    #[test]
    fn backup_preview_merge_and_repeat_preserve_current_progress_and_distinct_annotations() {
        let scratch = Scratch::new();
        let current = scratch.0.join("current");
        let imported = scratch.0.join("source");
        fs::create_dir(&current).unwrap();
        fs::create_dir(&imported).unwrap();
        fs::write(current.join("Current.epub"), EPUB3).unwrap();
        fs::write(imported.join("Old.epub"), EPUB3).unwrap();
        fs::write(imported.join("Another.pdf"), b"PDF for identity only").unwrap();
        let current_state = scratch.0.join("current.json");
        let mut target = Library::open(&current, &current_state).unwrap();
        let mut source = Library::open(&imported, &scratch.0.join("source.json")).unwrap();
        let target_entry = target.resolve(Path::new("Current.epub")).unwrap();
        let source_entry = source.resolve(Path::new("Old.epub")).unwrap();
        let id = target.identify(&target_entry).unwrap();
        assert_eq!(id, source.identify(&source_entry).unwrap());
        let anchor = |offset| Anchor {
            raw_caret: None,
            illustration: None,
            side_bias: None,
            book: 1,
            chapter: "chapter.xhtml".into(),
            revision: 1,
            block: 0,
            offset,
        };
        let position = |page, offset| ReadingPosition {
            chapter: 0,
            page,
            anchor: Some(anchor(offset)),
        };
        let bookmark = |page, offset| Bookmark {
            note: None,
            updated_at: None,
            chapter_title: None,
            created_at: None,
            label: "A bookmark".into(),
            position: position(page, offset),
        };
        let mark = |offset, note: Option<&str>| Highlight {
            edited_text: None,
            updated_at: None,
            chapter_title: None,
            color: Default::default(),
            created_at: None,
            style: Default::default(),
            selection: TextSelection {
                start: anchor(offset),
                end: anchor(offset + 1),
                text: "x".into(),
            },
            note: note.map(str::to_owned),
        };

        let saved = target.remember(&target_entry, id, "Current title");
        saved.position = Some(position(4, 40));
        saved.preferences.font_size = Some(54.0);
        saved.rating = Some(5);
        saved.review = Some("Current review".into());
        saved.imported_document_properties.title = Some("Current curated title".into());
        saved.bookmarks.push(bookmark(1, 2));
        saved.bookmarks[0].created_at = Some(11);
        saved
            .highlights
            .extend([mark(2, Some("Keep this")), mark(4, None)]);

        let old = source.remember(&source_entry, id, "Imported title");
        old.position = Some(position(1, 10));
        old.preferences.font_size = Some(30.0);
        old.rating = Some(2);
        old.review = Some("Backup review".into());
        old.imported_document_properties.title = Some("Current curated title".into());
        old.imported_document_properties.authors = Some("Backup author".into());
        old.imported_document_properties.series = Some("Backup series".into());
        old.bookmarks.extend([bookmark(0, 2), bookmark(2, 8)]);
        old.highlights.extend([
            mark(2, Some("Conflict")),
            mark(4, Some("Fill blank")),
            mark(8, None),
        ]);
        old.bookmarks[0].created_at = Some(12);
        old.bookmarks[1].created_at = Some(13);
        old.highlights[1].created_at = Some(14);
        let another = source.resolve(Path::new("Another.pdf")).unwrap();
        let another_id = source.identify(&another).unwrap();
        let added = source.remember(&another, another_id, "Another document");
        added.rating = Some(3);
        added.review = Some("Review for another document".into());
        added.position = Some(ReadingPosition {
            chapter: 0,
            page: 2,
            anchor: None,
        });
        added.fixed_preferences.width_fit = true;
        added
            .add_pdf_highlight(PdfHighlight {
                edited_text: None,
                updated_at: None,
                chapter_title: None,
                color: Default::default(),
                created_at: Some(15),
                style: Default::default(),
                continuation: Vec::new(),
                page: 2,
                bounds: vec![PdfTextRect {
                    x0: 0.1,
                    y0: 0.2,
                    x1: 0.3,
                    y1: 0.4,
                }],
                text: "Another quote".into(),
                note: Some("PDF note".into()),
            })
            .unwrap();

        let backup = source.backup_bytes().unwrap();
        let preview = target.preview_backup(&backup).unwrap();
        assert_eq!(
            preview.summary(),
            BackupSummary {
                new_books: 1,
                existing_books: 1,
                bookmarks_added: 1,
                highlights_added: 1,
                pdf_highlights_added: 1,
                notes_added: 2,
                timestamps_added: 1,
                duplicates: 3,
                skipped: 0,
                note_conflicts: 2,
                ..BackupSummary::default()
            }
        );
        assert_eq!(target.recents().len(), 1);
        assert!(!current_state.exists());
        let expected = preview.summary();
        assert_eq!(target.merge_backup(preview).unwrap(), expected);
        let saved = target.state(id).unwrap();
        assert_eq!(saved.title, "Current title");
        assert_eq!(saved.path, Path::new("Current.epub"));
        assert_eq!(saved.position, Some(position(4, 40)));
        assert_eq!(saved.preferences.font_size, Some(54.0));
        assert_eq!(saved.rating, Some(5));
        assert_eq!(saved.review.as_deref(), Some("Current review"));
        assert_eq!(
            saved.imported_document_properties.title.as_deref(),
            Some("Current curated title")
        );
        assert_eq!(
            saved.imported_document_properties.authors.as_deref(),
            Some("Backup author")
        );
        assert_eq!(
            saved.imported_document_properties.series.as_deref(),
            Some("Backup series")
        );
        assert_eq!(saved.bookmarks.len(), 2);
        assert_eq!(
            saved
                .bookmarks
                .iter()
                .map(|m| m.created_at)
                .collect::<Vec<_>>(),
            [Some(11), Some(13)]
        );
        assert_eq!(
            saved
                .highlights
                .iter()
                .map(|m| m.created_at)
                .collect::<Vec<_>>(),
            [None, Some(14), None]
        );
        assert_eq!(
            target.state(another_id).unwrap().pdf_highlights[0].created_at,
            Some(15)
        );
        assert_eq!(saved.highlights[0].note.as_deref(), Some("Keep this"));
        assert_eq!(saved.highlights[1].note.as_deref(), Some("Fill blank"));
        assert!(!current.join("Another.pdf").exists());
        assert_eq!(
            target
                .state(another_id)
                .unwrap()
                .position
                .as_ref()
                .unwrap()
                .page,
            2
        );
        assert_eq!(target.state(another_id).unwrap().rating, Some(3));
        assert_eq!(
            target.state(another_id).unwrap().review.as_deref(),
            Some("Review for another document")
        );

        let before = target.bytes().unwrap();
        let repeated = target.preview_backup(&backup).unwrap();
        assert_eq!(repeated.summary().new_books, 0);
        assert_eq!(repeated.summary().notes_added, 0);
        assert_eq!(repeated.summary().timestamps_added, 0);
        target.merge_backup(repeated).unwrap();
        assert_eq!(target.bytes().unwrap(), before);
        target
            .save_with(|path, bytes| fs::write(path, bytes))
            .unwrap();
        let reopened = Library::open(&current, &current_state).unwrap();
        assert_eq!(reopened.bytes().unwrap(), before);
    }

    #[test]
    fn backup_rejects_bad_versions_and_ignores_paths_outside_the_library() {
        let scratch = Scratch::new();
        let mut library = Library::open(&scratch.0, &scratch.0.join("state.json")).unwrap();
        assert!(
            library
                .preview_backup(br#"{"version":2,"books":[]}"#)
                .is_err()
        );
        assert!(
            library
                .preview_backup(&vec![0; MAX_BACKUP_BYTES as usize + 1])
                .is_err()
        );
        let preview = library
            .preview_backup(
                br#"{"version":1,"books":[{"id":7,"path":"../unsafe.pdf","title":"Unsafe"}]}"#,
            )
            .unwrap();
        assert_eq!(preview.summary().skipped, 1);
        library.merge_backup(preview).unwrap();
        assert!(library.recents().is_empty());
    }

    #[test]
    fn older_state_infers_reading_status_and_initializes_organization() {
        let scratch = Scratch::new();
        let state_path = scratch.0.join("library.json");
        fs::write(&state_path, br#"[
            {"id":1,"path":"Positioned.epub","title":"Positioned","position":{"chapter":2,"page":3}},
            {"id":2,"path":"Unopened.epub","title":"Unopened"},
            {"id":3,"path":"Future.epub","title":"Future","reading_status":"future_status","position":{"chapter":0}}
        ]"#).unwrap();

        let library = Library::open(&scratch.0, &state_path).unwrap();
        assert_eq!(library.state(1).unwrap().status(), ReadingStatus::Reading);
        assert_eq!(library.state(2).unwrap().status(), ReadingStatus::Unread);
        assert_eq!(library.state(3).unwrap().status(), ReadingStatus::Reading);
        assert_eq!(library.recently_read().count(), 2);
        assert_eq!(library.favorites().count(), 0);
        assert!(library.collections().is_empty());
        library
            .save_with(|path, bytes| fs::write(path, bytes))
            .unwrap();

        let reopened = Library::open(&scratch.0, &state_path).unwrap();
        assert_eq!(
            reopened.state(1).unwrap().position.as_ref().unwrap().page,
            3
        );
        assert_eq!(reopened.state(2).unwrap().status(), ReadingStatus::Unread);
    }

    #[test]
    fn tracks_unopened_favorites_and_persists_overlapping_collections_through_rename() {
        let scratch = Scratch::new();
        let state_path = scratch.0.join("library.json");
        fs::write(scratch.0.join("Started.epub"), EPUB2).unwrap();
        fs::write(scratch.0.join("Unopened.epub"), EPUB3).unwrap();
        let mut library = Library::open(&scratch.0, &state_path).unwrap();
        let started = library.resolve(Path::new("Started.epub")).unwrap();
        let unopened = library.resolve(Path::new("Unopened.epub")).unwrap();
        let started_id = library.identify(&started).unwrap();
        let unopened_id = library.identify(&unopened).unwrap();
        let book = library.remember(&started, started_id, "First book");
        book.position = Some(ReadingPosition {
            chapter: 0,
            page: 2,
            anchor: None,
        });
        book.set_status(ReadingStatus::Finished);
        let book = library.track(&unopened, unopened_id);
        book.favorite = true;
        book.set_status(ReadingStatus::OnHold);

        assert_eq!(
            library
                .recently_read()
                .map(|book| book.id)
                .collect::<Vec<_>>(),
            [started_id]
        );
        assert_eq!(
            library.favorites().map(|book| book.id).collect::<Vec<_>>(),
            [unopened_id]
        );
        library.create_collection(" Straße ").unwrap();
        assert_eq!(
            library.create_collection("STRASSE").unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        assert!(library.create_collection(" ").is_err());
        assert!(library.create_collection("An\ninvalid name").is_err());
        assert!(
            library
                .create_collection(&"a".repeat(MAX_COLLECTION_NAME_CHARS + 1))
                .is_err()
        );
        library.create_collection("Weekend").unwrap();
        assert!(
            library
                .set_collection_membership("strasse", unopened_id, true)
                .unwrap()
        );
        assert!(
            !library
                .set_collection_membership("Straße", unopened_id, true)
                .unwrap()
        );
        assert!(
            library
                .set_collection_membership("Weekend", unopened_id, true)
                .unwrap()
        );
        assert!(
            library
                .set_collection_membership("Weekend", started_id, true)
                .unwrap()
        );
        assert!(
            library
                .set_collection_membership("Weekend", 7, true)
                .is_err()
        );
        assert!(library.rename_collection("strasse", "Weekend").is_err());
        assert!(
            library
                .rename_collection("strasse", "Favorites to revisit")
                .unwrap()
        );
        library
            .save_with(|path, bytes| fs::write(path, bytes))
            .unwrap();

        fs::rename(
            scratch.0.join("Unopened.epub"),
            scratch.0.join("Moved.epub"),
        )
        .unwrap();
        let mut reopened = Library::open(&scratch.0, &state_path).unwrap();
        reopened.scan().unwrap();
        let new_path = reopened
            .locate(reopened.state(unopened_id).unwrap())
            .unwrap();
        assert_eq!(new_path.path, Path::new("Moved.epub"));
        assert_eq!(
            reopened.track(&new_path, unopened_id).status(),
            ReadingStatus::OnHold
        );
        assert!(reopened.state(unopened_id).unwrap().favorite);
        assert!(
            reopened
                .collection("Favorites to revisit")
                .unwrap()
                .contains(unopened_id)
        );
        assert_eq!(
            reopened.collection("weekend").unwrap().book_ids(),
            [unopened_id, started_id]
        );
        assert!(reopened.remove_collection("Weekend"));
        assert!(scratch.0.join("Moved.epub").is_file());
        assert!(
            reopened
                .collection("Favorites to revisit")
                .unwrap()
                .contains(unopened_id)
        );
        assert_eq!(
            reopened.state(started_id).unwrap().status(),
            ReadingStatus::Finished
        );
    }

    #[test]
    fn backup_combines_collection_members_without_replacing_current_status() {
        let scratch = Scratch::new();
        let state_path = scratch.0.join("library.json");
        fs::write(
            &state_path,
            br#"{
           "version":1,
           "books":[{"id":1,"path":"First.epub","title":"First","reading_status":"finished"}],
           "collections":[{"name":"Trips","book_ids":[1,1,47]},{"name":"TRIPS","book_ids":[1]},
                          {"name":"  ","book_ids":[1]}]
        }"#,
        )
        .unwrap();
        let mut library = Library::open(&scratch.0, &state_path).unwrap();
        assert_eq!(library.collections().len(), 1);
        assert_eq!(library.collections()[0].book_ids(), [1]);
        let bytes = br#"{
           "version":1,
           "books":[{"id":1,"path":"First.epub","title":"Old","favorite":true,"reading_status":"reading"},
                    {"id":2,"path":"Second.epub","title":"Second","favorite":true,"reading_status":"on_hold"}],
           "collections":[{"name":"TRIPS","book_ids":[2,2,99]},{"name":"Empty","book_ids":[]}]
        }"#;
        let preview = library.preview_backup(bytes).unwrap();
        assert_eq!(preview.summary().collections_added, 1);
        assert_eq!(preview.summary().memberships_added, 1);
        assert_eq!(preview.summary().skipped, 1);
        assert_eq!(library.collections().len(), 1);
        let expected = preview.summary();
        assert_eq!(library.merge_backup(preview).unwrap(), expected);
        assert_eq!(library.collection("Trips").unwrap().name, "Trips");
        assert_eq!(library.collection("Trips").unwrap().book_ids(), [1, 2]);
        assert_eq!(library.state(1).unwrap().status(), ReadingStatus::Finished);
        assert!(!library.state(1).unwrap().favorite);
        assert_eq!(library.state(2).unwrap().status(), ReadingStatus::OnHold);
        assert!(library.state(2).unwrap().favorite);
        let exported = library.backup_bytes().unwrap();
        let repeated = library.preview_backup(&exported).unwrap();
        assert_eq!(repeated.summary().collections_added, 0);
        assert_eq!(repeated.summary().memberships_added, 0);
    }

    #[cfg(unix)]
    #[test]
    fn discovery_and_handoff_reject_hidden_files_and_symlink_escapes() {
        use std::os::unix::fs::symlink;

        let scratch = Scratch::new();
        let root = scratch.0.join("documents");
        let outside = scratch.0.join("private");
        fs::create_dir_all(root.join(".hidden")).unwrap();
        fs::create_dir(&outside).unwrap();
        fs::write(root.join("visible.EPUB"), EPUB3).unwrap();
        fs::write(root.join(".hidden/story.epub"), EPUB3).unwrap();
        fs::write(outside.join("story.epub"), EPUB3).unwrap();
        symlink(&outside, root.join("external")).unwrap();
        symlink(outside.join("story.epub"), root.join("linked.epub")).unwrap();

        let mut library = Library::open(&root, &scratch.0.join("reader.json")).unwrap();
        library.scan().unwrap();
        assert_eq!(library.entries().len(), 1);
        assert_eq!(library.entries()[0].path, Path::new("visible.EPUB"));
        for bad_path in [
            ".hidden/story.epub",
            "external/story.epub",
            "linked.epub",
            "../private/story.epub",
        ] {
            assert!(library.resolve(Path::new(bad_path)).is_err());
        }
        assert!(library.resolve(&outside.join("story.epub")).is_err());
    }
}

#[cfg(test)]
mod kerning_mode_compatibility_tests {
    use super::{BookPreferences, DocumentFormat, ReflowEngineChoice};
    use crate::{Engine, FontKerningMode, PageOverlapStyle, Settings};

    #[test]
    fn alternate_reflow_provider_capability_excludes_fixed_page_and_container_formats() {
        for format in [
            DocumentFormat::Text,
            DocumentFormat::Html,
            DocumentFormat::Htmlz,
            DocumentFormat::Doc,
            DocumentFormat::Docx,
            DocumentFormat::Xlsx,
            DocumentFormat::Odt,
            DocumentFormat::Chm,
            DocumentFormat::Markdown,
            DocumentFormat::Fb2,
            DocumentFormat::Fb3,
            DocumentFormat::Mobi,
            DocumentFormat::Rtf,
            DocumentFormat::Tcr,
        ] {
            assert!(format.supports_alternate_reflow_engine(), "{format:?}");
        }
        for format in [
            DocumentFormat::Epub,
            DocumentFormat::Archive,
            DocumentFormat::Pdf,
            DocumentFormat::Djvu,
            DocumentFormat::Pptx,
            DocumentFormat::Xps,
            DocumentFormat::Cbz,
            DocumentFormat::Jpeg,
        ] {
            assert!(!format.supports_alternate_reflow_engine(), "{format:?}");
        }
    }

    #[test]
    fn per_book_reflow_engine_defaults_and_round_trips_without_changing_legacy_books() {
        let legacy: BookPreferences = serde_json::from_str(r#"{"font_size":42.0}"#).unwrap();
        assert_eq!(legacy.reflow_engine_choice, None);
        assert_eq!(ReflowEngineChoice::default().engine(), Engine::Parley);

        let preferences = BookPreferences {
            reflow_engine_choice: Some(ReflowEngineChoice::Blitz),
            ..BookPreferences::default()
        };
        let bytes = serde_json::to_vec(&preferences).unwrap();
        let restored: BookPreferences = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(
            restored.reflow_engine_choice,
            Some(ReflowEngineChoice::Blitz)
        );
        assert_eq!(
            restored.reflow_engine_choice.unwrap().engine(),
            Engine::Blitz
        );

        let explicit_auto = BookPreferences {
            reflow_engine_choice: Some(ReflowEngineChoice::Auto),
            ..BookPreferences::default()
        };
        assert_eq!(
            serde_json::to_value(explicit_auto).unwrap()["reflow_engine_choice"],
            "auto"
        );
    }

    #[test]
    fn legacy_boolean_profiles_map_to_off_or_best() {
        for (encoded, expected) in [
            (r#"{"font_kerning":false}"#, FontKerningMode::Off),
            (r#"{"font_kerning":true}"#, FontKerningMode::Best),
        ] {
            let preferences: BookPreferences = serde_json::from_str(encoded).unwrap();
            let settings = preferences.apply_to(Settings::default());
            assert_eq!(settings.effective_font_kerning_mode(), expected);
        }
    }

    #[test]
    fn explicit_mode_overrides_legacy_boolean_and_round_trips() {
        let preferences: BookPreferences =
            serde_json::from_str(r#"{"font_kerning":false,"font_kerning_mode":"good"}"#).unwrap();
        let settings = preferences.apply_to(Settings::default());
        assert_eq!(
            settings.effective_font_kerning_mode(),
            FontKerningMode::Good
        );
        assert!(settings.font_kerning);

        let value = serde_json::to_value(preferences).unwrap();
        assert_eq!(value["font_kerning_mode"], "good");
    }

    #[test]
    fn page_overlap_preferences_default_for_legacy_books_and_round_trip() {
        let legacy: BookPreferences = serde_json::from_str(r#"{"font_size":42.0}"#).unwrap();
        let defaults = legacy.apply_to(Settings::default());
        assert!(!defaults.page_overlap_enabled);
        assert_eq!(defaults.page_overlap_lines, 1);
        assert_eq!(defaults.page_overlap_style, PageOverlapStyle::Dim);

        let preferences = BookPreferences {
            page_overlap_enabled: Some(true),
            page_overlap_lines: Some(7),
            page_overlap_style: Some(PageOverlapStyle::DashedLine),
            ..BookPreferences::default()
        };
        let restored: BookPreferences =
            serde_json::from_slice(&serde_json::to_vec(&preferences).unwrap()).unwrap();
        let settings = restored.apply_to(Settings::default());
        assert!(settings.page_overlap_enabled);
        assert_eq!(settings.page_overlap_lines, 7);
        assert_eq!(settings.page_overlap_style, PageOverlapStyle::DashedLine);
    }
}
