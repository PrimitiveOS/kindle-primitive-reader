//! Offline StarDict 2.4.2 and 3.0.0 lookup from a configured directory.
//! Stream StarDict indexes and seek definition slices in plain or dictzip data.

#[cfg(any(feature = "kindle", test))]
mod spelling;
#[cfg(feature = "kindle")]
pub(crate) use spelling::eligible as spelling_eligible;
pub(crate) mod article;
mod cjk_selection;
mod word_forms;
pub(crate) use cjk_selection::{
    DEFAULT_CJK_SCAN_LENGTH, MAX_CJK_SCAN_LENGTH, scan_character_limit,
    word_character as cjk_word_character,
};
pub(crate) use word_forms::{JapaneseTextConversion, JapaneseTextConversions};
use word_forms::{Ranked, WordForms};

use std::cell::{Cell, RefCell};
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use flate2::{Decompress, FlushDecompress, Status, bufread::GzDecoder, read::MultiGzDecoder};
use html5ever::tendril::StrTendril;
use html5ever::tokenizer::{
    BufferQueue, TagKind, Token, TokenSink, TokenSinkResult, Tokenizer, states::RawKind,
};
use icu_casemap::{CaseMapper, CaseMapperBorrowed};

const MAX_DIRECTORIES_DEPTH: usize = 2;
const MAX_SCAN_ENTRIES: usize = 1024;
pub(crate) const MAX_DICTIONARIES: usize = 16;
const MAX_INFO_BYTES: usize = 32 * 1024;
const MAX_INDEX_BYTES: usize = 16 * 1024 * 1024;
const MAX_COMPRESSED_INDEX_BYTES: u64 = 17 * 1024 * 1024;
const MAX_TOTAL_INDEX_BYTES: usize = 32 * 1024 * 1024;
const MAX_WORDS: usize = 1_000_000;
const MAX_WORD_BYTES: usize = 255;
const MAX_FIELDS: usize = 32;
const MAX_ENTRY_BYTES: usize = 64 * 1024;
const MAX_RESULTS: usize = 12;
const MAX_DZ_FILE_BYTES: u64 = 256 * 1024 * 1024;
const MAX_DZ_DATA_BYTES: u64 = 512 * 1024 * 1024;
const MAX_DZ_HEADER_BYTES: u64 = 128 * 1024;
const MAX_DZ_CHUNKS: usize = 16_384;
const MAX_DZ_ENTRY_CHUNKS: usize = 64;
const MAX_DZ_ENTRY_COMPRESSED_BYTES: u64 = 256 * 1024;
const MAX_DZ_LOOKUP_BYTES: u64 = 4 * 1024 * 1024;
const MAX_DICTIONARY_IMAGE_BYTES: usize = 512 * 1024;
const MAX_DICTIONARY_IMAGE_PIXELS: u64 = 1_000_000;
const MAX_DICTIONARY_IMAGE_SIDE: u32 = 2048;
const MAX_DICTIONARY_CSS_BYTES: usize = 64 * 1024;
const MAX_DICTIONARY_CSS_TOTAL_BYTES: usize = 256 * 1024;
const MAX_LINKED_DICTIONARY_STYLESHEETS: usize = 8;
const MAX_STYLESHEET_REFERENCE_BYTES: usize = 1024;

/// Normalize text selected in a document before dictionary or Wikipedia lookup.
/// This follows KOReader's `ReaderDictionary:cleanSelection` rules for an
/// unsanitized selection. The displayed selection remains unchanged; only the
/// query receives these edits.
pub(crate) fn clean_selection(text: &str) -> String {
    let mut cleaned = text
        .replace('\u{00a0}', " ")
        .trim()
        .replace('\u{2019}', "'");

    // KOReader removes its generic punctuation block anywhere, then ASCII
    // punctuation only at the selection edges.
    cleaned.retain(|ch| !(('\u{2000}'..='\u{206f}').contains(&ch)));
    let start = cleaned
        .char_indices()
        .find(|(_, ch)| !ch.is_ascii_punctuation())
        .map_or(cleaned.len(), |(index, _)| index);
    cleaned.drain(..start);
    let end = cleaned
        .char_indices()
        .rev()
        .find(|(_, ch)| !ch.is_ascii_punctuation())
        .map_or(0, |(index, ch)| index + ch.len_utf8());
    cleaned.truncate(end);

    cleaned.retain(|ch| !matches!(ch, '·' | '|' | '↑' | 'ˈ' | 'ˌ'));
    if let Some(word) = cleaned.strip_suffix("'s") {
        cleaned = word.to_owned();
    }
    if cleaned.len() >= 2
        && cleaned.as_bytes()[1] == b'\''
        && matches!(
            cleaned.as_bytes()[0],
            b'L' | b'S' | b'D' | b'M' | b'N' | b'T' | b'l' | b's' | b'd' | b'm' | b'n' | b't'
        )
    {
        cleaned.drain(..2);
    } else if cleaned.len() >= 3
        && matches!(cleaned.as_bytes()[1], b'u' | b'U')
        && cleaned.as_bytes()[2] == b'\''
        && matches!(cleaned.as_bytes()[0], b'Q' | b'q')
    {
        cleaned.drain(..3);
    }
    cleaned.trim().to_owned()
}

struct LookupBudget {
    index_bytes: usize,
    dictzip_bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Definition {
    pub dictionary: String,
    pub word: String,
    /// Canonical searchable text. Article layout never changes these offsets.
    pub text: String,
}

#[derive(Clone, Debug)]
pub(crate) struct LookupEntry {
    pub(crate) definition: Definition,
    pub(crate) article: Option<article::Article>,
    pub(crate) source: PathBuf,
}

impl std::ops::Deref for LookupEntry {
    type Target = Definition;

    fn deref(&self) -> &Definition {
        &self.definition
    }
}

#[cfg(feature = "kindle")]
pub(crate) struct InstalledDictionary {
    pub(crate) path: PathBuf,
    pub(crate) title: String,
}

#[derive(Default)]
pub(crate) struct LookupReport {
    pub(crate) entries: Vec<LookupEntry>,
    pub(crate) searched: bool,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct SourceScope<'a> {
    pub(crate) preferred: &'a [PathBuf],
    pub(crate) excluded: &'a [PathBuf],
    pub(crate) order: &'a [PathBuf],
    pub(crate) disabled: &'a [PathBuf],
    // A temporary preset supplies membership in place of the library default.
    // A book's own preference, exclusion and result order still apply.
    pub(crate) preset: Option<&'a [PathBuf]>,
}

/// Search a Reader installation and the two standard KOReader dictionary directories.
#[derive(Clone)]
pub(crate) struct DictionarySources {
    local: PathBuf,
    shared_storage: Option<PathBuf>,
}

struct DictionaryFile {
    root: PathBuf,
    path: PathBuf,
    // Local preferences retain their original relative paths. External keys are
    // absolute-looking identifiers only; a stored key is never opened as a path.
    key: PathBuf,
}

impl DictionarySources {
    #[cfg(feature = "kindle")]
    pub(crate) fn local_directory(&self) -> PathBuf {
        self.local.clone()
    }

    #[cfg(feature = "kindle")]
    pub(crate) fn for_reader(documents: &Path, data: &Path) -> Self {
        Self {
            local: data.join("dictionaries"),
            shared_storage: documents
                .parent()
                .filter(|_| {
                    documents
                        .file_name()
                        .is_some_and(|name| name == "documents")
                })
                .map(Path::to_owned),
        }
    }

    fn files(&self) -> io::Result<Vec<DictionaryFile>> {
        let mut roots = vec![(self.local.clone(), PathBuf::new())];
        if let Some(storage) = &self.shared_storage {
            let home = storage.join("koreader");
            let data = home.join("data");
            if [&home, &data]
                .into_iter()
                .all(|dir| fs::symlink_metadata(dir).is_ok_and(|info| info.is_dir()))
            {
                for name in ["dict", "dict_ext"] {
                    roots.push((data.join(name), Path::new("/koreader/data").join(name)));
                }
            }
        }
        let mut files = Vec::new();
        let mut entries = 0;
        for (directory, prefix) in roots {
            let found = (|| -> io::Result<()> {
                let Some(root) = dictionary_root(&directory)? else {
                    return Ok(());
                };
                for path in dictionary_files(&root, &mut entries, MAX_DICTIONARIES - files.len())? {
                    let key =
                        prefix.join(path.strip_prefix(&root).expect("discovered beneath root"));
                    files.push(DictionaryFile {
                        root: root.clone(),
                        path,
                        key,
                    });
                }
                Ok(())
            })();
            if prefix.as_os_str().is_empty() {
                found?;
            }
        }
        Ok(files)
    }

    #[cfg(feature = "kindle")]
    pub(crate) fn installed(&self) -> io::Result<Vec<InstalledDictionary>> {
        Ok(self
            .files()?
            .into_iter()
            .filter_map(|file| {
                let title = Info::load(open_dictionary_file(&file.root, &file.path).ok()?)
                    .ok()?
                    .title;
                Some(InstalledDictionary {
                    path: file.key,
                    title,
                })
            })
            .collect())
    }

    pub(crate) fn lookup(
        &self,
        word: &str,
        preferred: Option<&Path>,
    ) -> io::Result<Vec<LookupEntry>> {
        let first: Vec<_> = preferred.iter().map(|path| path.to_path_buf()).collect();
        self.lookup_ordered(word, &[], &first, &[])
    }

    fn enabled(
        &self,
        scope: SourceScope<'_>,
    ) -> io::Result<(Vec<(DictionaryFile, Info)>, Option<io::Error>)> {
        let mut first_error = None;
        let mut sources = Vec::new();
        for file in self.files()? {
            let preferred = scope.preferred.contains(&file.key);
            let enabled = scope.preset.map_or_else(
                || !scope.disabled.contains(&file.key),
                |members| members.contains(&file.key),
            );
            if scope.excluded.contains(&file.key) || !preferred && !enabled {
                continue;
            }
            match open_dictionary_file(&file.root, &file.path).and_then(Info::load) {
                Ok(info) => sources.push((file, info)),
                Err(error) => {
                    first_error.get_or_insert(error);
                }
            }
        }
        sources.sort_by_cached_key(|(file, info)| {
            let rank = scope
                .preferred
                .iter()
                .chain(scope.order)
                .position(|key| key == &file.key)
                .unwrap_or(usize::MAX);
            (
                rank,
                info.title.to_lowercase(),
                file.key.is_absolute(),
                file.key.clone(),
            )
        });
        Ok((sources, first_error))
    }

    pub(crate) fn lookup_ordered(
        &self,
        word: &str,
        book_order: &[PathBuf],
        order: &[PathBuf],
        disabled: &[PathBuf],
    ) -> io::Result<Vec<LookupEntry>> {
        self.lookup_configured(word, book_order, order, disabled, false)
    }

    pub(crate) fn lookup_configured(
        &self,
        word: &str,
        book_order: &[PathBuf],
        order: &[PathBuf],
        disabled: &[PathBuf],
        with_word_forms: bool,
    ) -> io::Result<Vec<LookupEntry>> {
        self.lookup_report(
            word,
            SourceScope {
                preferred: book_order,
                order,
                disabled,
                ..SourceScope::default()
            },
            with_word_forms,
        )
        .map(|report| report.entries)
    }

    pub(crate) fn lookup_report(
        &self,
        word: &str,
        scope: SourceScope<'_>,
        with_word_forms: bool,
    ) -> io::Result<LookupReport> {
        self.lookup_report_with_japanese_conversions(
            word,
            scope,
            with_word_forms,
            JapaneseTextConversions::default(),
        )
    }

    pub(crate) fn lookup_report_with_japanese_conversions(
        &self,
        word: &str,
        scope: SourceScope<'_>,
        with_word_forms: bool,
        conversions: JapaneseTextConversions,
    ) -> io::Result<LookupReport> {
        let word = word.trim();
        if word.len() > MAX_WORD_BYTES {
            return Ok(LookupReport::default());
        }
        let unwrapped = crate::search::without_soft_hyphens(word);
        let term = unwrapped.trim();
        if term.is_empty() {
            return Ok(LookupReport::default());
        }
        let (sources, mut first_error) = self.enabled(scope)?;
        let folded = CaseMapper::new().fold_string(term);
        let forms = with_word_forms
            .then(|| WordForms::for_word_with_japanese_conversions(term, conversions));
        let query = Query {
            forms: forms.as_ref(),
            word,
            folded: &folded,
        };
        let mut hits = Hits::new();
        let mut budget = LookupBudget {
            index_bytes: MAX_TOTAL_INDEX_BYTES,
            dictzip_bytes: MAX_DZ_LOOKUP_BYTES,
        };
        let mut read_any = false;
        for (file, info) in sources {
            let result = lookup_dictionary(&file, &info, query, &mut budget);
            match result {
                Ok(found) => {
                    read_any = true;
                    if with_word_forms {
                        let remaining = MAX_RESULTS - hits.exact.len();
                        hits.exact
                            .extend(found.into_best().into_iter().take(remaining));
                    } else {
                        hits.extend(found);
                    }
                }
                Err(error) => {
                    first_error.get_or_insert(error);
                }
            }
            if hits.exact.len() == MAX_RESULTS || budget.index_bytes == 0 {
                break;
            }
        }
        if !read_any && let Some(error) = first_error {
            return Err(error);
        }
        Ok(LookupReport {
            entries: hits.into_best(),
            searched: read_any,
        })
    }

    #[cfg(feature = "kindle")]
    pub(crate) fn lookup_reference(
        &self,
        source: &Path,
        word: &str,
    ) -> io::Result<Vec<LookupEntry>> {
        // An article's source is a key from discovery, not a path from its HTML.
        let Some(file) = self.files()?.into_iter().find(|file| file.key == source) else {
            return Ok(Vec::new());
        };
        let info = Info::load(open_dictionary_file(&file.root, &file.path)?)?;
        let folded = CaseMapper::new().fold_string(word);
        let query = Query {
            forms: None,
            word,
            folded: &folded,
        };
        let mut budget = LookupBudget {
            index_bytes: MAX_TOTAL_INDEX_BYTES,
            dictzip_bytes: MAX_DZ_LOOKUP_BYTES,
        };
        Ok(lookup_dictionary(&file, &info, query, &mut budget)?.into_best())
    }
}

/// Find exact and Unicode caseless headwords and synonyms. Close all files before returning.
pub fn lookup(root: &Path, word: &str) -> io::Result<Vec<Definition>> {
    lookup_preferred(root, word, None)
}

fn lookup_preferred(
    root: &Path,
    word: &str,
    preferred: Option<&Path>,
) -> io::Result<Vec<Definition>> {
    let definitions = DictionarySources {
        local: root.to_owned(),
        shared_storage: None,
    }
    .lookup(word, preferred)?;
    Ok(definitions
        .into_iter()
        .map(|entry| entry.definition)
        .collect())
}

fn dictionary_root(root: &Path) -> io::Result<Option<PathBuf>> {
    match fs::symlink_metadata(root) {
        Ok(info) if info.is_dir() => root.canonicalize().map(Some),
        Ok(_) => Err(invalid("The dictionary path is not a directory")),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn dictionary_files(root: &Path, entries: &mut usize, limit: usize) -> io::Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    let mut directories = vec![(0, fs::read_dir(root)?)];
    while let Some((depth, directory)) = directories.last_mut() {
        let Some(entry) = directory.next() else {
            directories.pop();
            continue;
        };
        if *entries == MAX_SCAN_ENTRIES || files.len() == limit {
            break;
        }
        *entries += 1;
        let Ok(entry) = entry else {
            continue;
        };
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        if kind.is_dir() && *depth < MAX_DIRECTORIES_DEPTH {
            let depth = *depth + 1;
            if let Ok(children) = fs::read_dir(path) {
                directories.push((depth, children));
            }
        } else if kind.is_file() && path.extension().is_some_and(|ext| ext == "ifo") {
            files.push(path);
        }
    }
    files.sort_unstable();
    Ok(files)
}

/// Validate downloaded StarDict files with the same metadata and index reader
/// used for lookup before the catalog installer publishes the package.
pub(crate) fn validate_star_dict_package(root: &Path) -> io::Result<String> {
    let Some(root) = dictionary_root(root)? else {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "The dictionary package has no files",
        ));
    };
    let mut entries = 0;
    for path in dictionary_files(&root, &mut entries, MAX_DICTIONARIES)? {
        let result = (|| {
            let info = Info::load(open_dictionary_file(&root, &path)?)?;
            if info.words == 0 {
                return Err(invalid("The dictionary index is empty"));
            }
            let mut budget = LookupBudget {
                index_bytes: info.index_size,
                dictzip_bytes: MAX_DZ_LOOKUP_BYTES,
            };
            let (index, data) = open_index_and_data(&root, &path, &info, &mut budget)?;
            visit_index(index, &info, data.len()?, |_, _, _, _| Ok(()))?;
            Ok(info.title)
        })();
        if let Ok(title) = result {
            return Ok(title);
        }
    }
    Err(invalid(
        "The archive contains no usable StarDict dictionary",
    ))
}

struct Info {
    title: String,
    words: usize,
    synonyms: Option<usize>,
    index_size: usize,
    offset_bytes: usize,
    fields: Option<Vec<u8>>,
    language: Option<parley::Language>,
}

impl Info {
    fn load(file: File) -> io::Result<Self> {
        let mut bytes = Vec::new();
        file.take((MAX_INFO_BYTES + 1) as u64)
            .read_to_end(&mut bytes)?;
        if bytes.len() > MAX_INFO_BYTES {
            return Err(invalid("The dictionary metadata exceeds its size limit"));
        }
        let text = std::str::from_utf8(&bytes)
            .map_err(|_| invalid("Dictionary metadata must be UTF-8"))?;
        let mut lines = text.trim_start_matches('\u{feff}').lines();
        if lines.next() != Some("StarDict's dict ifo file") {
            return Err(invalid("The dictionary metadata is not StarDict"));
        }
        let mut version = "";
        let mut title = None;
        let mut words = None;
        let mut synonyms = None;
        let mut index_size = None;
        let mut offset_bits = "32";
        let mut fields = None;
        let mut language = None;
        for (key, value) in lines.filter_map(|line| line.split_once('=')) {
            let value = value.trim();
            match key {
                "version" => version = value,
                "bookname" if !value.is_empty() => {
                    title = Some(
                        value
                            .chars()
                            .filter(|ch| !ch.is_control())
                            .take(160)
                            .collect(),
                    );
                }
                "wordcount" => words = positive_number(value, MAX_WORDS),
                "synwordcount" => synonyms = positive_number(value, MAX_WORDS),
                "idxfilesize" => index_size = positive_number(value, MAX_INDEX_BYTES),
                "idxoffsetbits" => offset_bits = value,
                "lang" => {
                    let (headword, definition) = value.split_once('-').unwrap_or((value, ""));
                    language = article::language(if definition.is_empty() {
                        headword
                    } else {
                        definition
                    });
                }
                "sametypesequence" => {
                    if value.is_empty()
                        || value.len() > MAX_FIELDS
                        || !value.bytes().all(|b| b.is_ascii_alphabetic())
                    {
                        return Err(invalid(
                            "The dictionary lists an invalid data type sequence",
                        ));
                    }
                    fields = Some(value.as_bytes().to_vec());
                }
                _ => {}
            }
        }
        let offset_bytes = match (version, offset_bits) {
            ("2.4.2" | "3.0.0", "32") => 4,
            ("3.0.0", "64") => 8,
            _ => {
                return Err(invalid(
                    "The StarDict version or index offset width is unsupported",
                ));
            }
        };
        Ok(Self {
            title: title.ok_or_else(|| invalid("The dictionary has no title"))?,
            words: words
                .ok_or_else(|| invalid("The dictionary word count is missing or too large"))?,
            synonyms,
            index_size: index_size
                .ok_or_else(|| invalid("The dictionary index size is missing or too large"))?,
            offset_bytes,
            fields,
            language,
        })
    }
}

fn positive_number(text: &str, max: usize) -> Option<usize> {
    text.parse::<usize>()
        .ok()
        .filter(|value| (1..=max).contains(value))
}

struct Hits<T> {
    exact: Vec<T>,
    fallback: Vec<T>,
}

impl<T> Hits<T> {
    fn new() -> Self {
        Self {
            exact: Vec::new(),
            fallback: Vec::new(),
        }
    }

    fn extend(&mut self, found: Self) {
        self.exact
            .extend(found.exact.into_iter().take(MAX_RESULTS - self.exact.len()));
        self.fallback.extend(
            found
                .fallback
                .into_iter()
                .take(MAX_RESULTS - self.fallback.len()),
        );
    }

    fn into_best(self) -> Vec<T> {
        if self.exact.is_empty() {
            self.fallback
        } else {
            self.exact
        }
    }
}

#[derive(Clone, Copy)]
struct Query<'a> {
    word: &'a str,
    folded: &'a str,
    forms: Option<&'a WordForms>,
}

impl Query<'_> {
    fn caseless(self, headword: &str, mapper: CaseMapperBorrowed<'_>) -> bool {
        if headword.is_ascii() {
            headword.eq_ignore_ascii_case(self.folded)
        } else {
            let unwrapped = crate::search::without_soft_hyphens(headword);
            mapper.fold_string(&unwrapped) == self.folded
        }
    }
}

struct IndexQuery<'a> {
    headword: Query<'a>,
    aliases: Aliases,
}

struct Aliases {
    direct: Hits<usize>,
    forms: Ranked<usize>,
}

impl Default for Aliases {
    fn default() -> Self {
        Self {
            direct: Hits::new(),
            forms: Ranked::default(),
        }
    }
}

struct IndexMatch {
    word: String,
    offset: u64,
    size: usize,
}

fn open_index_and_data(
    root: &Path,
    path: &Path,
    info: &Info,
    budget: &mut LookupBudget,
) -> io::Result<(Box<dyn Read>, Data)> {
    let (index, gzip) = open_variant(root, path, "idx", "idx.gz")?;
    let file_size = index.metadata()?.len();
    if gzip && file_size > MAX_COMPRESSED_INDEX_BYTES {
        return Err(invalid(
            "The compressed dictionary index exceeds its size limit",
        ));
    }
    if !gzip && file_size != info.index_size as u64 {
        return Err(invalid(
            "The dictionary index size does not match its metadata",
        ));
    }
    if info.index_size > budget.index_bytes {
        return Err(invalid(
            "The combined dictionary indexes exceed the lookup limit",
        ));
    }
    budget.index_bytes -= info.index_size;
    let (file, dictzip) = open_variant(root, path, "dict", "dict.dz")?;
    let data = if dictzip {
        Data::DictZip(DictZip::open(file)?)
    } else {
        Data::Plain(file)
    };
    let index: Box<dyn Read> = if gzip {
        Box::new(MultiGzDecoder::new(index.take(file_size)))
    } else {
        Box::new(index)
    };
    Ok((index, data))
}

fn read_definitions(
    data: &mut Data,
    info: &Info,
    file: &DictionaryFile,
    budget: &mut LookupBudget,
    matches: Vec<IndexMatch>,
) -> io::Result<Vec<LookupEntry>> {
    let mut definitions = Vec::new();
    let mut image_bytes_left = MAX_DICTIONARY_IMAGE_BYTES;
    let mut image_pixels_left = MAX_DICTIONARY_IMAGE_PIXELS;
    let (base_css, base_css_bytes) = dictionary_css(file);
    for matched in matches {
        let decoded = if matched.size == 0 {
            // Some bilingual indexes intentionally contain headword-only entries.
            Some((String::new(), None))
        } else {
            let bytes = data.read(matched.offset, matched.size, &mut budget.dictzip_bytes)?;
            let mut css = base_css.clone();
            let mut css_bytes = base_css_bytes;
            for reference in linked_stylesheet_references(&bytes, info.fields.as_deref()) {
                if css_bytes >= MAX_DICTIONARY_CSS_TOTAL_BYTES {
                    break;
                }
                let Some(path) = dictionary_stylesheet_path(file, &reference) else {
                    continue;
                };
                let Some((linked, size)) = read_dictionary_css(
                    &file.root,
                    &path,
                    MAX_DICTIONARY_CSS_TOTAL_BYTES - css_bytes,
                ) else {
                    continue;
                };
                css.append(linked);
                css_bytes = css_bytes.saturating_add(size);
            }
            definition_with_article_and_css(&bytes, info.fields.as_deref(), info.language, &css)
        };
        if let Some((text, mut article)) = decoded {
            if let Some(article) = &mut article {
                load_article_images(article, file, &mut image_bytes_left, &mut image_pixels_left);
            }
            definitions.push(LookupEntry {
                definition: Definition {
                    dictionary: info.title.clone(),
                    word: matched.word,
                    text,
                },
                article,
                source: file.key.clone(),
            });
        }
    }
    definitions.sort_by_key(|entry| entry.text.is_empty());
    Ok(definitions)
}

fn dictionary_css(file: &DictionaryFile) -> (article::CssRules, usize) {
    read_dictionary_css(
        &file.root,
        &file.path.with_extension("css"),
        MAX_DICTIONARY_CSS_TOTAL_BYTES,
    )
    .unwrap_or_default()
}

fn read_dictionary_css(
    root: &Path,
    path: &Path,
    remaining_bytes: usize,
) -> Option<(article::CssRules, usize)> {
    if remaining_bytes == 0 {
        return None;
    }
    let mut source = open_dictionary_file(root, path).ok()?;
    let Ok(metadata) = source.metadata() else {
        return None;
    };
    let limit = MAX_DICTIONARY_CSS_BYTES.min(remaining_bytes);
    if metadata.len() == 0 || metadata.len() > limit as u64 {
        return None;
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    if source
        .by_ref()
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .is_err()
        || bytes.is_empty()
        || bytes.len() > limit
    {
        return None;
    }
    let Ok(css) = std::str::from_utf8(&bytes) else {
        return None;
    };
    Some((article::CssRules::parse(css), bytes.len()))
}

fn dictionary_stylesheet_path(file: &DictionaryFile, reference: &str) -> Option<PathBuf> {
    let reference = reference.trim();
    if reference.is_empty() || reference.len() > MAX_STYLESHEET_REFERENCE_BYTES {
        return None;
    }
    let mut escapes = reference.as_bytes().iter();
    while let Some(&byte) = escapes.next() {
        if byte == b'%'
            && !(escapes.next()?.is_ascii_hexdigit() && escapes.next()?.is_ascii_hexdigit())
        {
            return None;
        }
    }
    let decoded = percent_encoding::percent_decode_str(reference)
        .decode_utf8()
        .ok()?;
    if decoded.is_empty()
        || decoded.len() > MAX_STYLESHEET_REFERENCE_BYTES
        || decoded.chars().any(char::is_control)
        || decoded.contains(['\\', ':', '?', '#'])
    {
        return None;
    }
    let mut relative = PathBuf::new();
    for component in Path::new(decoded.as_ref()).components() {
        match component {
            std::path::Component::Normal(name) => relative.push(name),
            std::path::Component::CurDir => {}
            _ => return None,
        }
    }
    if relative
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("css"))
    {
        Some(file.path.parent()?.join(relative))
    } else {
        None
    }
}

fn load_article_images(
    article: &mut article::Article,
    dictionary: &DictionaryFile,
    bytes_left: &mut usize,
    pixels_left: &mut u64,
) {
    let Some(parent) = dictionary.path.parent() else {
        return;
    };
    let resource_root = parent.join("res");
    if !fs::symlink_metadata(&resource_root).is_ok_and(|metadata| metadata.is_dir()) {
        return;
    }
    let Ok(resource_root) = resource_root.canonicalize() else {
        return;
    };
    if !resource_root.starts_with(&dictionary.root) {
        return;
    }

    for image in &mut article.marker_images {
        if image.bitmap.is_none() {
            image.bitmap = load_dictionary_image(
                &image.resource,
                &dictionary.root,
                &resource_root,
                bytes_left,
                pixels_left,
            );
        }
    }
    for image in &mut article.images {
        if image.bitmap.is_none() {
            image.bitmap = load_dictionary_image(
                &image.resource,
                &dictionary.root,
                &resource_root,
                bytes_left,
                pixels_left,
            );
        }
    }
}

fn load_dictionary_image(
    resource: &str,
    dictionary_root: &Path,
    resource_root: &Path,
    bytes_left: &mut usize,
    pixels_left: &mut u64,
) -> Option<image::GrayImage> {
    if *bytes_left == 0 || *pixels_left == 0 {
        return None;
    }
    let relative = Path::new(resource);
    if relative
        .components()
        .any(|component| !matches!(component, std::path::Component::Normal(_)))
    {
        return None;
    }
    let candidate = resource_root.join(relative);
    if !fs::symlink_metadata(&candidate).is_ok_and(|metadata| metadata.is_file()) {
        return None;
    }
    let canonical = candidate.canonicalize().ok()?;
    if !canonical.starts_with(resource_root) {
        return None;
    }
    let mut source = open_dictionary_file(dictionary_root, &canonical).ok()?;
    let metadata = source.metadata().ok()?;
    let limit = MAX_DICTIONARY_IMAGE_BYTES.min(*bytes_left);
    if metadata.len() == 0 || metadata.len() > limit as u64 {
        return None;
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    if source
        .by_ref()
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .is_err()
        || bytes.is_empty()
        || bytes.len() > limit
    {
        return None;
    }
    *bytes_left -= bytes.len();

    let mut decoder = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_DICTIONARY_IMAGE_SIDE);
    limits.max_image_height = Some(MAX_DICTIONARY_IMAGE_SIDE);
    limits.max_alloc = Some(pixels_left.saturating_mul(8));
    decoder.limits(limits);
    let decoded = decoder.decode().ok()?;
    let (width, height) = (decoded.width(), decoded.height());
    let pixels = u64::from(width).saturating_mul(u64::from(height));
    if width == 0 || height == 0 || pixels > *pixels_left {
        return None;
    }
    *pixels_left -= pixels;
    Some(decoded.into_luma8())
}

fn lookup_dictionary(
    file: &DictionaryFile,
    info: &Info,
    query: Query<'_>,
    budget: &mut LookupBudget,
) -> io::Result<Hits<LookupEntry>> {
    let aliases = synonym_targets(&file.root, &file.path, info, query, budget).unwrap_or_default();
    let (index, mut data) = open_index_and_data(&file.root, &file.path, info, budget)?;
    let matches = scan_index(
        index,
        info,
        IndexQuery {
            headword: query,
            aliases,
        },
        data.len()?,
    )?;
    let mut read_hits = |hits| read_definitions(&mut data, info, file, budget, hits);
    let exact = read_hits(matches.exact)?;
    let fallback = if exact.is_empty() {
        read_hits(matches.fallback)?
    } else {
        Vec::new()
    };
    Ok(Hits { exact, fallback })
}

fn open_variant(
    root: &Path,
    path: &Path,
    plain: &str,
    compressed: &str,
) -> io::Result<(File, bool)> {
    match open_dictionary_file(root, &path.with_extension(plain)) {
        Ok(file) => Ok((file, false)),
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        Err(_) => match open_dictionary_file(root, &path.with_extension(compressed)) {
            Ok(file) => Ok((file, true)),
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            Err(_) => Err(invalid(&format!(
                "The dictionary needs a .{plain} or .{compressed} file"
            ))),
        },
    }
}

fn open_dictionary_file(root: &Path, path: &Path) -> io::Result<File> {
    if !fs::symlink_metadata(path)?.is_file() {
        return Err(invalid("Dictionary files must be regular files"));
    }
    let path = path.canonicalize()?;
    if !path.starts_with(root) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "The dictionary file is outside its configured folder",
        ));
    }
    let file = File::open(path)?;
    if !file.metadata()?.is_file() {
        return Err(invalid("Dictionary files must be regular files"));
    }
    Ok(file)
}

enum Data {
    Plain(File),
    DictZip(DictZip),
}

impl Data {
    fn len(&self) -> io::Result<u64> {
        match self {
            Self::Plain(file) => Ok(file.metadata()?.len()),
            Self::DictZip(data) => Ok(data.size),
        }
    }

    fn read(&mut self, offset: u64, length: usize, budget: &mut u64) -> io::Result<Vec<u8>> {
        match self {
            Self::Plain(file) => {
                let mut bytes = vec![0; length];
                file.seek(SeekFrom::Start(offset))?;
                file.read_exact(&mut bytes)?;
                Ok(bytes)
            }
            Self::DictZip(data) => data.read(offset, length, budget),
        }
    }
}

// dictzip v1 uses gzip's RA extra subfield for raw DEFLATE chunks separated
// by full-flush points. See the dictzip(1) file format and RFC 1952.
struct DictZip {
    file: BufReader<File>,
    size: u64,
    chunk_size: u64,
    offsets: Vec<u64>,
    cached: Option<usize>,
    compressed: Vec<u8>,
    decoded: Vec<u8>,
}

impl DictZip {
    fn open(file: File) -> io::Result<Self> {
        let length = file.metadata()?.len();
        if !(18..=MAX_DZ_FILE_BYTES).contains(&length) {
            return Err(invalid(
                "The dictzip file length is outside Reader's limits",
            ));
        }
        let mut file = BufReader::new(file);
        let header = GzDecoder::new((&mut file).take(MAX_DZ_HEADER_BYTES));
        let extra = header
            .header()
            .and_then(|header| header.extra())
            .ok_or_else(|| {
                invalid("The .dict.dz file has no valid dictzip random-access header")
            })?;
        let (chunk_size, chunks) = dictzip_table(extra)?;
        let header_end = MAX_DZ_HEADER_BYTES - header.into_inner().limit();
        let compressed_end = length - 8;
        file.seek(SeekFrom::End(-4))?;
        let mut size = [0; 4];
        file.read_exact(&mut size)?;
        let size = u64::from(u32::from_le_bytes(size));
        if size == 0 || size > MAX_DZ_DATA_BYTES || size.div_ceil(chunk_size) != chunks.len() as u64
        {
            return Err(invalid(
                "The dictzip data size disagrees with its chunk table",
            ));
        }
        let mut offsets = Vec::with_capacity(chunks.len() + 1);
        offsets.push(header_end);
        let mut offset = header_end;
        for chunk in chunks {
            offset += u64::from(chunk);
            offsets.push(offset);
        }
        let trailing = compressed_end
            .checked_sub(offset)
            .filter(|bytes| *bytes <= 32)
            .ok_or_else(|| invalid("The dictzip chunk table extends beyond its compressed data"))?;
        if trailing > 0 {
            // The reference writer emits an empty final block outside its indexed chunks.
            let mut bytes = [0; 32];
            let bytes = &mut bytes[..trailing as usize];
            file.seek(SeekFrom::Start(offset))?;
            file.read_exact(bytes)?;
            let mut decoder = Decompress::new(false);
            let status = decoder
                .decompress(bytes, &mut [0], FlushDecompress::Finish)
                .map_err(|_| invalid("The dictzip deflate trailer is invalid"))?;
            if status != Status::StreamEnd
                || decoder.total_in() != trailing
                || decoder.total_out() != 0
            {
                return Err(invalid("The dictzip deflate stream has an invalid end"));
            }
        }
        Ok(Self {
            file,
            size,
            chunk_size,
            offsets,
            cached: None,
            compressed: Vec::new(),
            decoded: Vec::new(),
        })
    }

    fn read(&mut self, offset: u64, length: usize, budget: &mut u64) -> io::Result<Vec<u8>> {
        let end = offset
            .checked_add(length as u64)
            .filter(|end| *end <= self.size && length > 0 && length <= MAX_ENTRY_BYTES)
            .ok_or_else(|| invalid("The dictionary definition is outside the dictzip data"))?;
        let first_chunk = (offset / self.chunk_size) as usize;
        let last_chunk = ((end - 1) / self.chunk_size) as usize;
        let compressed = self.offsets[last_chunk + 1] - self.offsets[first_chunk];
        if last_chunk - first_chunk + 1 > MAX_DZ_ENTRY_CHUNKS
            || compressed > MAX_DZ_ENTRY_COMPRESSED_BYTES
        {
            return Err(invalid(
                "The definition exceeds Reader's dictzip chunk limit",
            ));
        }
        *budget = budget
            .checked_sub(compressed)
            .ok_or_else(|| invalid("The lookup exceeds Reader's dictzip I/O limit"))?;
        let mut bytes = Vec::with_capacity(length);
        for chunk in first_chunk..=last_chunk {
            self.load_chunk(chunk)?;
            let chunk_start = chunk as u64 * self.chunk_size;
            let left = offset.saturating_sub(chunk_start) as usize;
            let right = (end - chunk_start).min(self.decoded.len() as u64) as usize;
            bytes.extend_from_slice(&self.decoded[left..right]);
        }
        Ok(bytes)
    }

    fn load_chunk(&mut self, index: usize) -> io::Result<()> {
        if self.cached == Some(index) {
            return Ok(());
        }
        self.cached = None;
        let start = self.offsets[index];
        let compressed = (self.offsets[index + 1] - start) as usize;
        let expected = (self.size - index as u64 * self.chunk_size).min(self.chunk_size) as usize;
        self.compressed.resize(compressed, 0);
        self.decoded.resize(expected + 1, 0);
        self.file.seek(SeekFrom::Start(start))?;
        self.file.read_exact(&mut self.compressed)?;
        let mut decoder = Decompress::new(false);
        let status = decoder
            .decompress(&self.compressed, &mut self.decoded, FlushDecompress::Sync)
            .map_err(|_| invalid("The dictionary has a damaged dictzip chunk"))?;
        if decoder.total_in() != compressed as u64
            || decoder.total_out() != expected as u64
            || (status == Status::StreamEnd && index + 2 != self.offsets.len())
        {
            return Err(invalid(
                "The dictzip chunk exceeds or disagrees with its declared bounds",
            ));
        }
        self.decoded.truncate(expected);
        self.cached = Some(index);
        Ok(())
    }
}

fn dictzip_table(mut extra: &[u8]) -> io::Result<(u64, Vec<u16>)> {
    let mut table = None;
    while !extra.is_empty() {
        let (header, fields) = extra
            .split_at_checked(4)
            .ok_or_else(|| invalid("The dictzip extra field is truncated"))?;
        let size = usize::from(u16::from_le_bytes([header[2], header[3]]));
        let (field, remaining) = fields
            .split_at_checked(size)
            .ok_or_else(|| invalid("The dictzip extra field has an invalid size"))?;
        extra = remaining;
        if &header[..2] != b"RA" {
            continue;
        }
        if table.is_some() || field.len() < 6 {
            return Err(invalid("The dictzip random-access table is malformed"));
        }
        let number = |index| u16::from_le_bytes([field[index], field[index + 1]]);
        let version = number(0);
        let chunk_size = u64::from(number(2));
        let count = usize::from(number(4));
        if version != 1
            || chunk_size == 0
            || !(1..=MAX_DZ_CHUNKS).contains(&count)
            || field.len() != 6 + count * 2
        {
            return Err(invalid(
                "The dictzip random-access format or chunk count is unsupported",
            ));
        }
        let chunks: Vec<_> = field[6..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|entry| u16::from_le_bytes([entry[0], entry[1]]))
            .collect();
        if chunks.contains(&0) {
            return Err(invalid(
                "The dictzip random-access table lists an empty chunk",
            ));
        }
        table = Some((chunk_size, chunks));
    }
    table.ok_or_else(|| {
        invalid("Use a dictzip-compressed .dict.dz file or an uncompressed .dict file")
    })
}

fn visit_synonyms(
    root: &Path,
    path: &Path,
    info: &Info,
    budget: &mut LookupBudget,
    mut visit: impl FnMut(&str, usize) -> io::Result<()>,
) -> io::Result<()> {
    let Some(count) = info.synonyms else {
        return Ok(());
    };
    let file = match open_dictionary_file(root, &path.with_extension("syn")) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    let size = file.metadata()?.len();
    let limit = MAX_INDEX_BYTES.min(budget.index_bytes.saturating_sub(info.index_size));
    if size > limit as u64 || size < (count * 6) as u64 {
        return Err(invalid(
            "The dictionary synonym index exceeds its limits or is truncated",
        ));
    }
    budget.index_bytes -= size as usize;
    let mut index = BufReader::new(file.take(size + 1));
    let mut word = Vec::with_capacity(MAX_WORD_BYTES + 1);
    let mut ordinal = [0; 4];
    let mut bytes_read = 0;
    for _ in 0..count {
        word.clear();
        bytes_read += (&mut index)
            .take((MAX_WORD_BYTES + 1) as u64)
            .read_until(0, &mut word)?;
        if word.pop() != Some(0) || word.is_empty() {
            return Err(invalid("A dictionary synonym is invalid or too long"));
        }
        let word =
            std::str::from_utf8(&word).map_err(|_| invalid("Dictionary synonyms must be UTF-8"))?;
        index.read_exact(&mut ordinal)?;
        bytes_read += ordinal.len();
        let target = u32::from_be_bytes(ordinal) as usize;
        if target >= info.words {
            return Err(invalid(
                "A dictionary synonym references an absent index entry",
            ));
        }
        visit(word, target)?;
    }
    if bytes_read as u64 != size || !index.fill_buf()?.is_empty() {
        return Err(invalid(
            "The dictionary synonym count does not match its index",
        ));
    }
    Ok(())
}

fn synonym_targets(
    root: &Path,
    path: &Path,
    info: &Info,
    query: Query<'_>,
    budget: &mut LookupBudget,
) -> io::Result<Aliases> {
    let mut hits = Aliases::default();
    let mapper = CaseMapper::new();
    visit_synonyms(root, path, info, budget, |word, target| {
        let matches = if word == query.word {
            &mut hits.direct.exact
        } else if hits.direct.fallback.len() < MAX_RESULTS && query.caseless(word, mapper) {
            &mut hits.direct.fallback
        } else {
            if let Some(rank) = query.forms.and_then(|forms| forms.rank(word))
                && (rank < hits.forms.rank || !hits.forms.values.contains(&target))
            {
                hits.forms.record(rank, || target);
            }
            return Ok(());
        };
        if matches.len() < MAX_RESULTS && !matches.contains(&target) {
            matches.push(target);
        }
        Ok(())
    })?;
    hits.direct.exact.sort_unstable();
    hits.direct.fallback.sort_unstable();
    hits.forms.values.sort_unstable();
    hits.forms.values.dedup();
    Ok(hits)
}

fn visit_index(
    index: impl Read,
    info: &Info,
    data_size: u64,
    mut visit: impl FnMut(usize, &str, u64, u32) -> io::Result<()>,
) -> io::Result<()> {
    let mut index = BufReader::new(index.take(info.index_size as u64 + 1));
    let mut headword = Vec::with_capacity(MAX_WORD_BYTES + 1);
    let mut position = [0; 12];
    let record_size = info.offset_bytes + 4;
    let mut bytes_read = 0;
    for ordinal in 0..info.words {
        headword.clear();
        bytes_read += (&mut index)
            .take((MAX_WORD_BYTES + 1) as u64)
            .read_until(0, &mut headword)?;
        if headword.pop() != Some(0) || headword.is_empty() {
            return Err(invalid("A dictionary headword is invalid or too long"));
        }
        let headword = std::str::from_utf8(&headword)
            .map_err(|_| invalid("Dictionary headwords must be UTF-8"))?;
        index.read_exact(&mut position[..record_size])?;
        bytes_read += record_size;
        let offset = if info.offset_bytes == 8 {
            u64::from_be_bytes(position[..8].try_into().unwrap())
        } else {
            u64::from(u32::from_be_bytes(position[..4].try_into().unwrap()))
        };
        let size = u32::from_be_bytes(position[info.offset_bytes..record_size].try_into().unwrap());
        if offset
            .checked_add(u64::from(size))
            .is_none_or(|end| end > data_size)
        {
            return Err(invalid("A dictionary definition is outside the data file"));
        }
        if size as usize > MAX_ENTRY_BYTES {
            continue;
        }
        visit(ordinal, headword, offset, size)?;
    }
    if bytes_read != info.index_size || !index.fill_buf()?.is_empty() {
        return Err(invalid(
            "The dictionary word count does not match its index",
        ));
    }
    Ok(())
}

fn scan_index(
    index: impl Read,
    info: &Info,
    query: IndexQuery<'_>,
    data_size: u64,
) -> io::Result<Hits<IndexMatch>> {
    let mut hits = Hits::new();
    let mut forms = Ranked::default();
    let mapper = CaseMapper::new();
    visit_index(index, info, data_size, |ordinal, headword, offset, size| {
        let exact = headword == query.headword.word
            || query.aliases.direct.exact.binary_search(&ordinal).is_ok();
        let fallback = !exact
            && hits.fallback.len() < MAX_RESULTS
            && (query
                .aliases
                .direct
                .fallback
                .binary_search(&ordinal)
                .is_ok()
                || query.headword.caseless(headword, mapper));
        let entry = || IndexMatch {
            word: headword.to_owned(),
            offset,
            size: size as usize,
        };
        if exact {
            if hits.exact.len() < MAX_RESULTS {
                hits.exact.push(entry());
            }
        } else if fallback {
            hits.fallback.push(entry());
        } else if let Some(candidates) = query.headword.forms {
            let direct = candidates.rank(headword);
            let synonym = query
                .aliases
                .forms
                .values
                .binary_search(&ordinal)
                .ok()
                .map(|_| query.aliases.forms.rank);
            if let Some(best) = direct.into_iter().chain(synonym).min() {
                forms.record(best, entry);
            }
        }
        Ok(())
    })?;
    if hits.exact.is_empty() && hits.fallback.is_empty() {
        hits.fallback = forms.values;
    }
    Ok(hits)
}

/// Plain text of an HTML note, laid out as the dictionary shows HTML.
pub(crate) fn html_note_text(html: &str) -> Option<String> {
    definition_with_article(html.as_bytes(), Some(b"h"), None).map(|(text, _)| text)
}

#[cfg(test)]
fn definition(data: &[u8], sequence: Option<&[u8]>) -> Option<String> {
    definition_with_article(data, sequence, None).map(|(text, _)| text)
}

fn definition_with_article(
    data: &[u8],
    sequence: Option<&[u8]>,
    language: Option<parley::Language>,
) -> Option<(String, Option<article::Article>)> {
    definition_with_article_and_css(data, sequence, language, &article::CssRules::default())
}

fn definition_with_article_and_css(
    data: &[u8],
    sequence: Option<&[u8]>,
    language: Option<parley::Language>,
    css: &article::CssRules,
) -> Option<(String, Option<article::Article>)> {
    let mut text = String::new();
    let mut article = article::Article::default();
    for (kind, value) in definition_fields(data, sequence)? {
        if !matches!(kind, b'm' | b't' | b'y' | b'h' | b'g' | b'x' | b'k') {
            continue;
        }
        let value = std::str::from_utf8(value).ok()?.trim_end_matches('\0');
        let (value, field) = if matches!(kind, b'h' | b'g' | b'x' | b'k') {
            let tracker = (kind == b'h').then(|| article::Tracker::new(language, css.clone()));
            markup_text(value, kind == b'x', tracker)
        } else {
            (display_text(value), article::Article::default())
        };
        if !value.is_empty() {
            if !text.is_empty() {
                text.push('\n');
            }
            article.append(field, text.len());
            text.push_str(&value);
        }
    }
    (!text.is_empty() || !article.is_empty()).then(|| {
        let article = (!article.is_empty()).then_some(article);
        (text, article)
    })
}

fn definition_fields<'a>(
    mut data: &'a [u8],
    sequence: Option<&[u8]>,
) -> Option<Vec<(u8, &'a [u8])>> {
    let count = sequence.map_or(MAX_FIELDS, <[u8]>::len);
    if count > MAX_FIELDS {
        return None;
    }
    let mut fields = Vec::with_capacity(count.min(MAX_FIELDS));
    for index in 0..count {
        if data.is_empty() && sequence.is_none() {
            break;
        }
        let (kind, last) = match sequence {
            Some(types) => (*types.get(index)?, index + 1 == types.len()),
            None => {
                let (&kind, rest) = data.split_first()?;
                data = rest;
                (kind, false)
            }
        };
        if !kind.is_ascii_alphabetic() {
            return None;
        }
        let value = if last {
            std::mem::take(&mut data)
        } else if kind.is_ascii_uppercase() {
            let size = u32::from_be_bytes(data.get(..4)?.try_into().ok()?) as usize;
            let (value, rest) = data.get(4..)?.split_at_checked(size)?;
            data = rest;
            value
        } else {
            let end = data.iter().position(|&byte| byte == 0)?;
            let value = &data[..end];
            data = &data[end + 1..];
            value
        };
        fields.push((kind, value));
    }
    data.is_empty().then_some(fields)
}

fn linked_stylesheet_references(data: &[u8], sequence: Option<&[u8]>) -> Vec<String> {
    let Some(fields) = definition_fields(data, sequence) else {
        return Vec::new();
    };
    fields
        .into_iter()
        .filter(|(kind, _)| *kind == b'h')
        .filter_map(|(_, value)| std::str::from_utf8(value).ok())
        .flat_map(stylesheet_references)
        .take(MAX_LINKED_DICTIONARY_STYLESHEETS)
        .collect()
}

#[derive(Default)]
struct StylesheetReferences(RefCell<Vec<String>>);

impl TokenSink for StylesheetReferences {
    type Handle = ();

    fn process_token(&self, token: Token, _: u64) -> TokenSinkResult<Self::Handle> {
        let Token::TagToken(tag) = token else {
            return TokenSinkResult::Continue;
        };
        if tag.kind != TagKind::StartTag || &*tag.name != "link" {
            return TokenSinkResult::Continue;
        }
        let attribute = |name: &str| {
            tag.attrs
                .iter()
                .find(|attribute| &*attribute.name.local == name)
                .map(|attribute| attribute.value.as_ref())
        };
        let is_stylesheet = attribute("rel").is_some_and(|rel| {
            rel.split_ascii_whitespace()
                .any(|token| token.eq_ignore_ascii_case("stylesheet"))
        });
        if is_stylesheet
            && let Some(href) = attribute("href")
            && !href.is_empty()
            && href.len() <= MAX_STYLESHEET_REFERENCE_BYTES
        {
            let mut references = self.0.borrow_mut();
            if references.len() < MAX_LINKED_DICTIONARY_STYLESHEETS {
                references.push(href.to_owned());
            }
        }
        TokenSinkResult::Continue
    }
}

fn stylesheet_references(html: &str) -> Vec<String> {
    let queue = BufferQueue::default();
    queue.push_back(StrTendril::from_slice(html));
    let tokenizer = Tokenizer::new(StylesheetReferences::default(), Default::default());
    let _ = tokenizer.feed(&queue);
    tokenizer.end();
    tokenizer.sink.0.into_inner()
}

fn display_text(text: &str) -> String {
    let mut output = String::new();
    // Plain-text definitions keep a blank line between paragraphs, as
    // KOReader's popup shows them; runs of blank lines collapse to one.
    let mut blank = false;
    for line in text.lines() {
        if line.trim().is_empty() {
            blank = !output.is_empty();
            continue;
        }
        if blank {
            output.push('\n');
            blank = false;
        }
        push_display_line(&mut output, line, |_, _| {});
    }
    output
}

fn push_display_line(
    output: &mut String,
    line: &str,
    map: impl FnMut(usize, std::ops::Range<usize>),
) -> Option<std::ops::Range<usize>> {
    push_display_line_with_previous(output, line, !output.is_empty(), map)
}

fn push_display_line_with_previous(
    output: &mut String,
    line: &str,
    has_previous_line: bool,
    mut map: impl FnMut(usize, std::ops::Range<usize>),
) -> Option<std::ops::Range<usize>> {
    let mut words = line.split_whitespace().peekable();
    words.peek()?;
    if has_previous_line {
        output.push('\n');
    }
    let start = output.len();
    let mut previous_source_end = None;
    for (index, word) in words.enumerate() {
        let source = word.as_ptr() as usize - line.as_ptr() as usize;
        if index > 0 {
            let visible_start = output.len();
            output.push(' ');
            let visible_space = visible_start..output.len();
            if let Some(previous_end) = previous_source_end {
                for (offset, character) in line[previous_end..source].char_indices() {
                    if character.is_whitespace() {
                        map(previous_end + offset, visible_space.clone());
                    }
                }
            }
        }
        for (offset, ch) in word.char_indices().filter(|(_, ch)| !ch.is_control()) {
            let at = output.len();
            output.push(ch);
            map(source + offset, at..output.len());
        }
        previous_source_end = Some(source + word.len());
    }
    Some(start..output.len())
}

/// Keep authored indentation and repeated spaces for preformatted article
/// blocks. Tabs expand to the next CSS default eight-column tab stop; Kindle
/// line layout can then wrap the text instead of clipping it horizontally.
fn push_preformatted_display_line(
    output: &mut String,
    line: &str,
    has_previous_line: bool,
    mut map: impl FnMut(usize, std::ops::Range<usize>),
) -> std::ops::Range<usize> {
    if has_previous_line {
        output.push('\n');
    }
    let start = output.len();
    let content = line.strip_suffix('\n').unwrap_or(line);
    let content = content.strip_suffix('\r').unwrap_or(content);
    let mut column = 0usize;
    for (source, character) in content.char_indices() {
        if character.is_control() && !character.is_whitespace() {
            continue;
        }
        let visible_start = output.len();
        if character == '\t' {
            let spaces = 8 - column % 8;
            for _ in 0..spaces {
                output.push(' ');
            }
            column += spaces;
        } else {
            output.push(character);
            column = column.saturating_add(1);
        }
        map(source, visible_start..output.len());
    }
    start..output.len()
}

#[derive(Default)]
struct PlainText {
    xdxf: bool,
    headword_start: Cell<Option<usize>>,
    text: RefCell<String>,
    hidden: Cell<Option<&'static str>>,
    article: Option<RefCell<article::Tracker>>,
}

impl TokenSink for PlainText {
    type Handle = ();

    fn process_token(&self, token: Token, _: u64) -> TokenSinkResult<()> {
        match token {
            Token::CharacterTokens(text) if self.hidden.get().is_none() => {
                self.text.borrow_mut().push_str(&text)
            }
            Token::TagToken(tag) => {
                let name: &str = &tag.name;
                if let Some(hidden) = self.hidden.get() {
                    if tag.kind == TagKind::EndTag && name == hidden {
                        self.hidden.set(None);
                    }
                } else if tag.kind == TagKind::StartTag && !tag.self_closing {
                    if name == "script" {
                        self.hidden.set(Some("script"));
                        return TokenSinkResult::RawData(RawKind::ScriptData);
                    }
                    if name == "style" {
                        self.hidden.set(Some("style"));
                        return TokenSinkResult::RawData(RawKind::Rawtext);
                    }
                }
                if self.xdxf && self.hidden.get().is_none() {
                    match (name, tag.kind) {
                        ("k", TagKind::StartTag) if !tag.self_closing => {
                            self.headword_start.set(Some(self.text.borrow().len()));
                            return TokenSinkResult::Continue;
                        }
                        ("k", TagKind::EndTag) => {
                            if let Some(start) = self.headword_start.take() {
                                self.text.borrow_mut().truncate(start);
                            }
                            return TokenSinkResult::Continue;
                        }
                        ("tr", _) => {
                            if !tag.self_closing {
                                let bracket = if tag.kind == TagKind::StartTag {
                                    '['
                                } else {
                                    ']'
                                };
                                self.text.borrow_mut().push(bracket);
                            }
                            return TokenSinkResult::Continue;
                        }
                        _ => {}
                    }
                }
                let hidden_by_style = self
                    .article
                    .as_ref()
                    .is_some_and(|article| article.borrow().hides_tag(&tag));
                if self.hidden.get().is_none()
                    && !hidden_by_style
                    && (matches!(name, "br" | "tr" | "hr" | "k" | "def" | "example")
                        || article::block_spacing_element(name))
                {
                    self.text.borrow_mut().push('\n');
                }
                if self.hidden.get().is_none()
                    && let Some(article) = &self.article
                {
                    article.borrow_mut().tag(&tag, self.text.borrow().len());
                }
            }
            _ => {}
        }
        TokenSinkResult::Continue
    }
}

fn markup_text(
    text: &str,
    xdxf: bool,
    article: Option<article::Tracker>,
) -> (String, article::Article) {
    let queue = BufferQueue::default();
    queue.push_back(StrTendril::from_slice(text));
    let tokenizer = Tokenizer::new(
        PlainText {
            xdxf,
            article: article.map(RefCell::new),
            ..Default::default()
        },
        Default::default(),
    );
    let _ = tokenizer.feed(&queue);
    tokenizer.end();
    let raw = tokenizer.sink.text.into_inner();
    match tokenizer.sink.article {
        Some(tracker) => tracker.into_inner().finish(&raw),
        None => (display_text(&raw), article::Article::default()),
    }
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

#[cfg(test)]
pub(crate) mod tests {
    use std::io::Write;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use flate2::{Compress, Compression, Crc, FlushCompress, write::GzEncoder};

    use super::*;

    // KOReader's popup keeps the empty line between paragraphs of a plain-text
    // (`m`) definition; seen side by side with the pinned runtime 2026-12-18.
    #[test]
    fn plain_text_definitions_keep_one_blank_line_between_paragraphs() {
        assert_eq!(
            display_text("\nA sheltered area.\n\n\nReading  example 1.\n\nExample 2.\n\n"),
            "A sheltered area.\n\nReading example 1.\n\nExample 2."
        );
        assert_eq!(display_text("One line\nnext line"), "One line\nnext line");
    }

    pub(crate) struct TestDirectory(pub(crate) PathBuf);

    impl TestDirectory {
        pub(crate) fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let path = std::env::temp_dir().join(format!(
                "reader-stardict-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn selection_cleanup_matches_koreader_dictionary_and_wikipedia_rules() {
        assert_eq!(clean_selection("\u{00a0}“The boats,”\u{00a0}"), "The boats");
        assert_eq!(clean_selection("qu’autrefois,"), "autrefois");
        assert_eq!(clean_selection("QU’UN"), "UN");
        assert_eq!(clean_selection("l’aujourd’hui"), "aujourd'hui");
        assert_eq!(clean_selection("the reader’s"), "the reader");
        assert_eq!(clean_selection("rock·n|roll↑ ˈseaˌ"), "rocknroll sea");
        assert_eq!(clean_selection("“γεια!”"), "γεια");
        assert_eq!(clean_selection(""), "");
    }

    pub(crate) fn write_dictionary(
        root: &Path,
        name: &str,
        sequence: &str,
        entries: &[(&str, &[u8])],
    ) {
        let mut index = Vec::new();
        let mut data = Vec::new();
        for &(word, value) in entries {
            index.extend_from_slice(word.as_bytes());
            index.push(0);
            index.extend_from_slice(&(data.len() as u32).to_be_bytes());
            index.extend_from_slice(&(value.len() as u32).to_be_bytes());
            data.extend_from_slice(value);
        }
        let info = format!(
            "StarDict's dict ifo file\nversion=2.4.2\nbookname={name}\nwordcount={}\nidxfilesize={}\n{sequence}",
            entries.len(),
            index.len()
        );
        fs::write(root.join(format!("{name}.ifo")), info).unwrap();
        fs::write(root.join(format!("{name}.idx")), index).unwrap();
        fs::write(root.join(format!("{name}.dict")), data).unwrap();
    }

    pub(crate) fn write_synonyms(root: &Path, name: &str, entries: &[(&str, u32)]) {
        let path = root.join(format!("{name}.ifo"));
        let mut info = fs::read_to_string(&path).unwrap();
        info.push_str(&format!("synwordcount={}\n", entries.len()));
        fs::write(path, info).unwrap();
        let mut index = Vec::new();
        for &(word, ordinal) in entries {
            index.extend_from_slice(word.as_bytes());
            index.push(0);
            index.extend_from_slice(&ordinal.to_be_bytes());
        }
        fs::write(root.join(format!("{name}.syn")), index).unwrap();
    }

    #[test]
    fn accepts_soft_hyphens_on_either_side_and_keeps_literal_headword_priority() {
        let root = TestDirectory::new();
        write_dictionary(
            &root.0,
            "Terms",
            "sametypesequence=m\n",
            &[
                ("international", b"Ordinary"),
                ("interna\u{ad}tional", b"Literal"),
            ],
        );
        write_synonyms(&root.0, "Terms", &[("over\u{ad}seas", 0)]);
        let answers = lookup(&root.0, "interna\u{ad}tional").unwrap();
        assert_eq!(answers[0].word, "interna\u{ad}tional");
        let answers = lookup(&root.0, "international").unwrap();
        assert_eq!(answers[0].word, "international");
        let answers = lookup(&root.0, "INTERNA\u{ad}TIONAL").unwrap();
        assert_eq!(answers.len(), 2);
        let answers = lookup(&root.0, "OVERSEAS").unwrap();
        assert_eq!(answers[0].word, "international");
    }

    fn gzip(bytes: &[u8]) -> Vec<u8> {
        let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
        encoder.write_all(bytes).unwrap();
        encoder.finish().unwrap()
    }

    fn dictzip(bytes: &[u8], chunk_size: u16) -> Vec<u8> {
        let mut raw = Vec::new();
        let mut lengths: Vec<u16> = Vec::new();
        let mut encoder = Compress::new(Compression::fast(), false);
        let mut buffer = vec![0; u16::MAX as usize];
        for chunk in bytes.chunks(usize::from(chunk_size)) {
            let start = encoder.total_out();
            let input_start = encoder.total_in();
            encoder
                .compress(chunk, &mut buffer, FlushCompress::Full)
                .unwrap();
            let length = (encoder.total_out() - start) as usize;
            assert_eq!(encoder.total_in() - input_start, chunk.len() as u64);
            lengths.push(length as u16);
            raw.extend_from_slice(&buffer[..length]);
        }
        let start = encoder.total_out();
        assert_eq!(
            encoder
                .compress(&[], &mut buffer, FlushCompress::Finish)
                .unwrap(),
            Status::StreamEnd,
        );
        raw.extend_from_slice(&buffer[..(encoder.total_out() - start) as usize]);
        let mut extra = b"ZZ\0\0RA".to_vec();
        extra.extend_from_slice(&(6 + lengths.len() as u16 * 2).to_le_bytes());
        extra.extend_from_slice(&1u16.to_le_bytes());
        extra.extend_from_slice(&chunk_size.to_le_bytes());
        extra.extend_from_slice(&(lengths.len() as u16).to_le_bytes());
        for length in lengths {
            extra.extend_from_slice(&length.to_le_bytes());
        }
        let mut result = vec![0x1f, 0x8b, 8, 12, 0, 0, 0, 0, 0, 3];
        result.extend_from_slice(&(extra.len() as u16).to_le_bytes());
        result.extend_from_slice(&extra);
        result.extend_from_slice(b"dictionary.dict\0");
        result.extend_from_slice(&raw);
        let mut crc = Crc::new();
        crc.update(bytes);
        result.extend_from_slice(&crc.sum().to_le_bytes());
        result.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        result
    }

    fn pack_dictionary(root: &Path, name: &str, chunk_size: u16) {
        let index = root.join(format!("{name}.idx"));
        let data = root.join(format!("{name}.dict"));
        let plain = fs::read(&data).unwrap();
        let packed = dictzip(&plain, chunk_size);
        let mut decoded = Vec::new();
        MultiGzDecoder::new(packed.as_slice())
            .read_to_end(&mut decoded)
            .unwrap();
        assert_eq!(decoded, plain);
        fs::write(root.join(format!("{name}.dict.dz")), packed).unwrap();
        fs::write(
            root.join(format!("{name}.idx.gz")),
            gzip(&fs::read(&index).unwrap()),
        )
        .unwrap();
        fs::remove_file(index).unwrap();
        fs::remove_file(data).unwrap();
    }

    #[test]
    fn reads_gzip_indexes_and_cross_chunk_dictzip_definitions() {
        let temp = TestDirectory::new();
        write_dictionary(
            &temp.0,
            "Shore",
            "sametypesequence=m\n",
            &[
                ("lantern", b"Thirteen chars"),
                ("tide", b"Water moving beyond the harbor."),
                ("zebra", b"Last entry."),
            ],
        );
        pack_dictionary(&temp.0, "Shore", 16);
        assert_eq!(
            lookup(&temp.0, "tide").unwrap()[0].text,
            "Water moving beyond the harbor."
        );
        assert_eq!(lookup(&temp.0, "ZEBRA").unwrap()[0].text, "Last entry.");
        assert!(lookup(&temp.0, "missing").unwrap().is_empty());
    }

    #[test]
    fn indexed_dictzip_reads_only_the_requested_chunks() {
        let temp = TestDirectory::new();
        write_dictionary(
            &temp.0,
            "Shore",
            "sametypesequence=m\n",
            &[
                ("earlier", b"0123456789abcdef"),
                ("later", b"Later definition."),
            ],
        );
        pack_dictionary(&temp.0, "Shore", 16);
        let path = temp.0.join("Shore.dict.dz");
        let data = DictZip::open(File::open(&path).unwrap()).unwrap();
        let mut bytes = fs::read(&path).unwrap();
        bytes[data.offsets[0] as usize] = 0xff;
        fs::write(path, bytes).unwrap();
        assert_eq!(
            lookup(&temp.0, "later").unwrap()[0].text,
            "Later definition."
        );
        assert!(lookup(&temp.0, "earlier").is_err());
    }

    #[test]
    fn validates_gzip_index_length_crc_and_dictzip_table() {
        let temp = TestDirectory::new();
        write_dictionary(
            &temp.0,
            "Shore",
            "sametypesequence=m\n",
            &[("word", b"Definition.")],
        );
        let idx = fs::read(temp.0.join("Shore.idx")).unwrap();
        pack_dictionary(&temp.0, "Shore", 16);
        let packed = temp.0.join("Shore.idx.gz");
        let mut extra = idx.clone();
        extra.push(0);
        fs::write(&packed, gzip(&extra)).unwrap();
        assert!(lookup(&temp.0, "word").is_err());
        let mut corrupt = gzip(&idx);
        let crc = corrupt.len() - 8;
        corrupt[crc] ^= 1;
        fs::write(&packed, corrupt).unwrap();
        assert!(lookup(&temp.0, "word").is_err());
        fs::write(&packed, gzip(&idx)).unwrap();
        fs::write(temp.0.join("Shore.dict.dz"), gzip(b"Definition.")).unwrap();
        let error = lookup(&temp.0, "word").unwrap_err();
        assert!(error.to_string().contains("random-access"));
    }

    #[test]
    fn prioritizes_exact_matches_and_supports_unicode_case_folding() {
        let temp = TestDirectory::new();
        write_dictionary(
            &temp.0,
            "Shore",
            "sametypesequence=m\n",
            &[
                ("lantern", b"A light carried to the shore."),
                ("Lantern", b"A name on the harbor chart."),
                ("Straße", "A street near the harbour.".as_bytes()),
            ],
        );
        let result = lookup(&temp.0, "lantern").unwrap();
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].text, "A light carried to the shore.");
        let result = lookup(&temp.0, "STRASSE").unwrap();
        assert_eq!(result[0].word, "Straße");
        assert_eq!(result[0].dictionary, "Shore");
        assert!(lookup(&temp.0, "absent").unwrap().is_empty());
    }

    #[test]
    fn preferred_dictionary_changes_the_order_of_exact_matches() {
        let temp = TestDirectory::new();
        for (name, meaning) in [
            ("Harbor", b"One.".as_slice()),
            ("Shore", b"Two.".as_slice()),
        ] {
            write_dictionary(&temp.0, name, "sametypesequence=m\n", &[("word", meaning)]);
        }
        assert_eq!(lookup(&temp.0, "word").unwrap()[0].dictionary, "Harbor");
        let rows = lookup_preferred(&temp.0, "word", Some(Path::new("Shore.ifo"))).unwrap();
        assert_eq!(rows[0].dictionary, "Shore");
        assert_eq!(rows[1].dictionary, "Harbor");
        let fallback =
            lookup_preferred(&temp.0, "word", Some(Path::new("../unavailable.ifo"))).unwrap();
        assert_eq!(fallback[0].dictionary, "Harbor");
    }

    #[test]
    fn an_alias_can_refer_to_a_headword_only_entry_in_the_same_dictionary() {
        let temp = TestDirectory::new();
        write_dictionary(
            &temp.0,
            "Bilingual",
            "sametypesequence=m\n",
            &[("alias", b""), ("lamp", b"A portable light.")],
        );
        write_synonyms(&temp.0, "Bilingual", &[("lamp", 0), ("lamp", 1)]);
        let hits = lookup(&temp.0, "lamp").unwrap();
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].text, "A portable light.");
        assert_eq!(hits[1].word, "alias");
        assert!(hits[1].text.is_empty());
    }

    #[test]
    fn xdxf_headwords_are_shown_once_and_transcriptions_are_bracketed() {
        let entry = b"<k>Quay</k>\n<tr>ki:</tr> A dock &amp; landing.";
        assert_eq!(
            definition(entry, Some(b"x")).as_deref(),
            Some("[ki:] A dock & landing.")
        );
        assert_eq!(
            definition(b"<tr><td>First</td></tr>", Some(b"h")).as_deref(),
            Some("First")
        );
        assert_eq!(
            definition(b"<k>Unclosed headword", Some(b"x")).as_deref(),
            Some("Unclosed headword")
        );
    }

    #[test]
    fn dictionary_html_article_tracks_structure_without_changing_search_text() {
        use crate::dictionary::article::Marker;

        let html = "<div lang='en-US' dir='ltr'><ol start='2'><li>First sense. \
            <blockquote><p>An example.</p><dl><dt>Translation</dt>\
            <dd lang='ar' dir='rtl'>في الميناء.</dd></dl></blockquote></li>\
            <li value='7'>Next sense.</li><li>Last sense.</ol></div>\
            <p>2026</p>";
        let root = TestDirectory::new();
        write_dictionary(
            &root.0,
            "Bilingual",
            "sametypesequence=h\nlang=eng-ara\n",
            &[("port", html.as_bytes())],
        );
        let result = DictionarySources {
            local: root.0.clone(),
            shared_storage: None,
        }
        .lookup("port", None)
        .unwrap()
        .pop()
        .unwrap();
        let text =
            "First sense.\nAn example.\nTranslation\nفي الميناء.\nNext sense.\nLast sense.\n2026";
        assert_eq!(result.text, text);
        let paragraphs = result.article.unwrap().paragraphs;
        assert_eq!(
            paragraphs
                .iter()
                .map(|p| &text[p.range.clone()])
                .collect::<Vec<_>>(),
            text.lines().collect::<Vec<_>>()
        );
        assert_eq!(paragraphs[0].marker, Some(Marker::Number(2)));
        assert_eq!(paragraphs[0].language.unwrap().as_str(), "en-US");
        assert_eq!(paragraphs[1].marker, None);
        assert_eq!(paragraphs[1].indent, 1);
        assert_eq!(paragraphs[3].direction, Some(parley::BaseDirection::Rtl));
        assert_eq!(paragraphs[3].language.unwrap().as_str(), "ar");
        assert_eq!(paragraphs[3].indent, 2);
        assert_eq!(paragraphs[4].marker, Some(Marker::Number(7)));
        assert_eq!(paragraphs[5].marker, Some(Marker::Number(8)));
        assert_eq!(paragraphs[6].direction, None);
        assert_eq!(paragraphs[6].language.unwrap().as_str(), "ara");
    }

    #[test]
    fn dictionary_html_preformatted_whitespace_respects_css_and_source_offsets() {
        let root = TestDirectory::new();
        write_dictionary(
            &root.0,
            "Whitespace",
            "sametypesequence=h\n",
            &[(
                "entry",
                b"<div class='literal'>  berth  <a href='quay'>2</a>\n\n\tturn</div><pre style='white-space:normal'>  collapsed   text</pre><div class='literal' style='white-space:normal!important'>  override   text</div>",
            )],
        );
        fs::write(
            root.0.join("Whitespace.css"),
            ".literal { white-space: pre-wrap; }",
        )
        .unwrap();
        let result = DictionarySources {
            local: root.0.clone(),
            shared_storage: None,
        }
        .lookup("entry", None)
        .unwrap()
        .pop()
        .unwrap();

        assert_eq!(
            result.text,
            "  berth  2\n\n        turn\ncollapsed text\noverride text"
        );
        let article = result.article.as_ref().unwrap();
        let link = article.links.first().unwrap();
        assert_eq!(&result.text[link.range.clone()], "2");
        assert_eq!(link.target.as_deref(), Some("quay"));
        let blank_line = result.text.find("\n\n").unwrap() + 1;
        assert!(article.paragraphs.iter().any(|paragraph| {
            paragraph.range == (blank_line..blank_line) && paragraph.preserve_whitespace
        }));
    }

    #[test]
    fn dictionary_html_honors_list_marker_styles_and_item_overrides() {
        use crate::dictionary::article::Marker;

        let html = "<ol type='a' start='2'><li>Alpha</li>\
            <li type='I' value='4'>Roman override</li><li>Lowercase resumes</li>\
            <li type='A'>Upper override</li><li>Lowercase resumes again</li></ol>\
            <ol type='i' start='3'><li>Lower Roman</li></ol>\
            <ul type='square'><li>Square</li><li type='circle'>Circle override</li>\
            <li>Square resumes</li></ul>";
        let root = TestDirectory::new();
        write_dictionary(
            &root.0,
            "ListStyles",
            "sametypesequence=h\n",
            &[("entry", html.as_bytes())],
        );
        let result = DictionarySources {
            local: root.0.clone(),
            shared_storage: None,
        }
        .lookup("entry", None)
        .unwrap()
        .pop()
        .unwrap();
        let paragraphs = result.article.unwrap().paragraphs;
        assert_eq!(
            paragraphs.iter().map(|p| p.marker).collect::<Vec<_>>(),
            vec![
                Some(Marker::LowerAlpha(2)),
                Some(Marker::UpperRoman(4)),
                Some(Marker::LowerAlpha(5)),
                Some(Marker::UpperAlpha(6)),
                Some(Marker::LowerAlpha(7)),
                Some(Marker::LowerRoman(3)),
                Some(Marker::Square),
                Some(Marker::Circle),
                Some(Marker::Square),
            ]
        );
    }

    #[test]
    fn dictionary_html_matches_koreader_block_fixes_for_added_elements() {
        let root = TestDirectory::new();
        write_dictionary(
            &root.0,
            "BlockFixes",
            "sametypesequence=h\n",
            &[(
                "entry",
                b"<figure style='margin-top:2px;text-indent:1em'>Figure body</figure><summary>Summary body</summary><output>Output body</output>",
            )],
        );
        let result = DictionarySources {
            local: root.0.clone(),
            shared_storage: None,
        }
        .lookup("entry", None)
        .unwrap()
        .pop()
        .unwrap();

        assert_eq!(
            result
                .text
                .lines()
                .filter(|line| !line.is_empty())
                .collect::<Vec<_>>(),
            vec!["Figure body", "Summary body", "Output body"]
        );
        let paragraph = result
            .article
            .unwrap()
            .paragraphs
            .into_iter()
            .find(|paragraph| paragraph.margin_top.is_some())
            .unwrap();
        assert_eq!(
            paragraph.margin_top,
            Some(article::BlockSpacing::Pixels(200))
        );
        assert_eq!(paragraph.text_indent, Some(article::TextIndent::Em(100)));
    }

    #[test]
    fn dictionary_html_loads_only_bounded_images_from_its_res_folder() {
        let root = TestDirectory::new();
        write_dictionary(
            &root.0,
            "Illustrated",
            "sametypesequence=h\n",
            &[(
                "harbour",
                b"<p>A harbour.</p><p style='text-align:right'>Right aligned.</p><img class='thumbnail' width='12' height='13' style='width:32px' src='res/harbour.png'><img width='10' height='8' src='res/harbour.png'>\
                  <img src='../outside.png'><img src='file:///private/image.png'>",
            )],
        );
        fs::write(
            root.0.join("Illustrated.css"),
            "/* only layout-safe properties are applied */ p { text-align: center; color: red; } img.thumbnail { background:url(icon.png) rgb(222, 222, 222); width:42px !important; height:60%; }",
        )
        .unwrap();
        let resources = root.0.join("res");
        fs::create_dir_all(&resources).unwrap();
        image::GrayImage::from_raw(3, 2, vec![0, 64, 128, 192, 224, 255])
            .unwrap()
            .save(resources.join("harbour.png"))
            .unwrap();
        fs::write(root.0.join("outside.png"), b"must not be read").unwrap();

        let entry = DictionarySources {
            local: root.0.clone(),
            shared_storage: None,
        }
        .lookup("harbour", None)
        .unwrap()
        .pop()
        .unwrap();
        assert_eq!(entry.text, "A harbour.\nRight aligned.");
        let article = entry.article.as_ref().unwrap();
        assert_eq!(article.paragraphs.len(), 2);
        assert_eq!(
            article.paragraphs[0].alignment,
            Some(article::Alignment::Center)
        );
        assert_eq!(
            article.paragraphs[1].alignment,
            Some(article::Alignment::Right)
        );
        let images = &article.images;
        assert_eq!(images.len(), 2);
        assert_eq!(images[0].resource, "harbour.png");
        assert_eq!(images[0].width, Some(article::ImageDimension::Pixels(42)));
        assert_eq!(images[0].height, Some(article::ImageDimension::Percent(60)));
        assert_eq!(images[0].background, Some(222));
        assert_eq!(images[1].width, Some(article::ImageDimension::Pixels(10)));
        assert_eq!(images[1].height, Some(article::ImageDimension::Pixels(8)));
        assert_eq!(images[1].background, None);
        let bitmap = images[0].bitmap.as_ref().unwrap();
        assert_eq!((bitmap.width(), bitmap.height()), (3, 2));
        assert_eq!(bitmap.get_pixel(2, 1).0, [255]);
    }

    #[test]
    fn dictionary_html_loads_local_list_marker_images_and_keeps_text_fallbacks() {
        let root = TestDirectory::new();
        let html = concat!(
            "<ol class='sheet'><li>stylesheet marker</li></ol>",
            "<ol style=\"list-style: url('res/marker inside.png') square inside\">",
            "<li>inline shorthand marker</li></ol>",
            "<ol style=\"list-style: url('../outside.png') square\">",
            "<li>unsafe image falls back</li></ol>",
            "<ol class='sheet' style='list-style-image:none'>",
            "<li>none overrides inherited image</li></ol>",
        );
        write_dictionary(
            &root.0,
            "List markers",
            "sametypesequence=h\n",
            &[("term", html.as_bytes())],
        );
        fs::write(
            root.0.join("List markers.css"),
            ".sheet { list-style-image: url('res/marker inside.png'); }",
        )
        .unwrap();
        let resources = root.0.join("res");
        fs::create_dir_all(&resources).unwrap();
        image::GrayImage::from_raw(3, 2, vec![0, 64, 128, 192, 224, 255])
            .unwrap()
            .save(resources.join("marker inside.png"))
            .unwrap();
        fs::write(root.0.join("outside.png"), b"must not be read").unwrap();

        let entry = DictionarySources {
            local: root.0.clone(),
            shared_storage: None,
        }
        .lookup("term", None)
        .unwrap()
        .pop()
        .unwrap();
        let article = entry.article.as_ref().unwrap();
        assert_eq!(article.marker_images.len(), 1);
        assert_eq!(article.marker_images[0].resource, "marker inside.png");
        let bitmap = article.marker_images[0].bitmap.as_ref().unwrap();
        assert_eq!((bitmap.width(), bitmap.height()), (3, 2));
        assert_eq!(
            article
                .paragraphs
                .iter()
                .map(|paragraph| paragraph.marker_image)
                .collect::<Vec<_>>(),
            [Some(0), Some(0), None, None]
        );
        assert_eq!(
            article
                .paragraphs
                .iter()
                .map(|paragraph| paragraph.marker)
                .collect::<Vec<_>>(),
            [
                Some(article::Marker::Number(1)),
                Some(article::Marker::Square),
                Some(article::Marker::Number(1)),
                Some(article::Marker::Number(1)),
            ]
        );
    }

    #[test]
    fn dictionary_css_matches_class_id_compound_and_ancestor_selectors_with_cascade() {
        let root = TestDirectory::new();
        let html = "<div id='article'><p class='definition note'>Direct child.</p>\
            <section><p class='definition note'>Nested child.</p>\
            <p id='important' class='definition note' style='text-align:right'>Important rule.</p>\
            <p id='inline' class='definition note' style='text-align:left!important;text-indent:1.5em'>Inline important.</p>\
            <p id='logical-start' lang='ar'>بداية من اليمين</p>\
            <p id='logical-end' lang='ar'>نهاية إلى اليسار</p></section></div>";
        write_dictionary(
            &root.0,
            "Styled",
            "sametypesequence=h\n",
            &[("term", html.as_bytes())],
        );
        fs::write(
            root.0.join("Styled.css"),
            "p { text-align: left } .note { text-align: center } \
             p.definition { text-align: right; text-indent: 1.25em } \
             div#article > p.definition.note { text-align: justify !important; text-indent: 2em !important } \
             #important { text-align: center !important; text-indent: 3px } \
             #inline { text-align: center !important; text-indent: 8px !important } \
             #logical-start { text-align: start } \
             #logical-end { text-align: end } \
             p:hover { text-align: left }",
        )
        .unwrap();

        let entry = DictionarySources {
            local: root.0.clone(),
            shared_storage: None,
        }
        .lookup("term", None)
        .unwrap()
        .pop()
        .unwrap();
        assert_eq!(
            entry.text,
            "Direct child.\nNested child.\nImportant rule.\nInline important.\nبداية من اليمين\nنهاية إلى اليسار"
        );
        let article = entry.article.as_ref().unwrap();
        let alignments = article
            .paragraphs
            .iter()
            .map(|paragraph| paragraph.alignment)
            .collect::<Vec<_>>();
        assert_eq!(
            alignments,
            [
                Some(article::Alignment::Justify),
                Some(article::Alignment::Right),
                Some(article::Alignment::Center),
                Some(article::Alignment::Left),
                Some(article::Alignment::Start),
                Some(article::Alignment::End),
            ]
        );
        assert_eq!(
            article
                .paragraphs
                .iter()
                .map(|paragraph| paragraph.text_indent)
                .collect::<Vec<_>>(),
            [
                Some(article::TextIndent::Em(200)),
                Some(article::TextIndent::Em(125)),
                Some(article::TextIndent::Pixels(300)),
                Some(article::TextIndent::Pixels(800)),
                None,
                None,
            ]
        );
    }

    #[test]
    fn dictionary_css_parses_crengine_text_align_last_keywords_and_cascade() {
        let root = TestDirectory::new();
        let html = concat!(
            "<p id='auto'>auto</p><p id='left'>left</p><p id='right'>right</p>",
            "<p id='center'>center</p><p id='justify'>justify</p>",
            "<p id='start'>start</p><p id='end'>end</p>",
            "<p id='standard'>standard</p><p id='legacy'>legacy</p>",
            "<p id='important' style='text-align-last:-cr-end-if-not-first'>important</p>",
            "<p id='inline' style='text-align-last:-cr-end-if-not-first !important'>inline</p>",
            "<p id='initial'>initial</p>",
            "<p id='invalid' style='text-align-last:-cr-html-align-left'>invalid</p>",
        );
        write_dictionary(
            &root.0,
            "Text align last",
            "sametypesequence=h\n",
            &[("term", html.as_bytes())],
        );
        fs::write(
            root.0.join("Text align last.css"),
            concat!(
                "#auto { text-align-last:auto } ",
                "#left { text-align-last:-cr-left-if-not-first } ",
                "#right { text-align-last:-cr-right-if-not-first } ",
                "#center { text-align-last:-cr-center-if-not-first } ",
                "#justify { text-align-last:-cr-justify-if-not-first } ",
                "#start { text-align-last:-cr-start-if-not-first } ",
                "#end { text-align-last:-cr-end-if-not-first } ",
                "#standard { text-align-last:center } ",
                "#legacy { -epub-text-align-last:-cr-start-if-not-first } ",
                "#important { text-align-last:-cr-left-if-not-first !important } ",
                "#inline { text-align-last:-cr-left-if-not-first !important }",
                "#initial { text-align-last:initial }",
            ),
        )
        .unwrap();

        let entry = DictionarySources {
            local: root.0.clone(),
            shared_storage: None,
        }
        .lookup("term", None)
        .unwrap()
        .pop()
        .unwrap();
        let article = entry.article.as_ref().unwrap();
        assert!(entry.text.contains("invalid"));
        assert_eq!(
            article
                .paragraphs
                .iter()
                .map(|paragraph| paragraph.alignment_last)
                .collect::<Vec<_>>(),
            [
                Some(article::TextAlignLast::Auto),
                Some(article::TextAlignLast::AlignmentIfNotFirst(
                    article::Alignment::Left
                )),
                Some(article::TextAlignLast::AlignmentIfNotFirst(
                    article::Alignment::Right
                )),
                Some(article::TextAlignLast::AlignmentIfNotFirst(
                    article::Alignment::Center
                )),
                Some(article::TextAlignLast::AlignmentIfNotFirst(
                    article::Alignment::Justify
                )),
                Some(article::TextAlignLast::AlignmentIfNotFirst(
                    article::Alignment::Start
                )),
                Some(article::TextAlignLast::AlignmentIfNotFirst(
                    article::Alignment::End
                )),
                Some(article::TextAlignLast::Alignment(
                    article::Alignment::Center
                )),
                Some(article::TextAlignLast::AlignmentIfNotFirst(
                    article::Alignment::Start
                )),
                Some(article::TextAlignLast::AlignmentIfNotFirst(
                    article::Alignment::Left
                )),
                Some(article::TextAlignLast::AlignmentIfNotFirst(
                    article::Alignment::End
                )),
                Some(article::TextAlignLast::Auto),
            ]
        );
    }

    #[test]
    fn dictionary_css_wide_text_align_last_values_inherit_and_reset() {
        let root = TestDirectory::new();
        let html = concat!(
            "<div class='align-parent'>",
            "<p>parent inherited</p>",
            "<p class='stylesheet-inherit'>stylesheet inherit</p>",
            "<p class='stylesheet-unset'>stylesheet unset</p>",
            "<p style='text-align-last:inherit'>inline inherit</p>",
            "<p style='text-align-last:unset'>inline unset</p>",
            "<p style='text-align-last:initial'>reset to initial</p>",
            "</div>"
        );
        write_dictionary(
            &root.0,
            "Text align last CSS-wide values",
            "sametypesequence=h\n",
            &[("term", html.as_bytes())],
        );
        fs::write(
            root.0.join("Text align last CSS-wide values.css"),
            ".align-parent { text-align-last:right } \
             .stylesheet-inherit { text-align-last:inherit } \
             .stylesheet-unset { text-align-last:unset }",
        )
        .unwrap();

        let entry = DictionarySources {
            local: root.0.clone(),
            shared_storage: None,
        }
        .lookup("term", None)
        .unwrap()
        .pop()
        .unwrap();
        let article = entry.article.as_ref().unwrap();
        let values = article
            .paragraphs
            .iter()
            .filter(|paragraph| !paragraph.range.is_empty())
            .map(|paragraph| paragraph.alignment_last)
            .collect::<Vec<_>>();
        assert_eq!(
            values,
            [
                Some(article::TextAlignLast::Alignment(article::Alignment::Right)),
                Some(article::TextAlignLast::Alignment(article::Alignment::Right)),
                Some(article::TextAlignLast::Alignment(article::Alignment::Right)),
                Some(article::TextAlignLast::Alignment(article::Alignment::Right)),
                Some(article::TextAlignLast::Alignment(article::Alignment::Right)),
                Some(article::TextAlignLast::Auto),
            ]
        );
    }

    #[test]
    fn dictionary_html_display_none_removes_hidden_text_and_remaps_visible_content() {
        let root = TestDirectory::new();
        let html = "<div>before<br style='display:none'> <span class='hidden'>secret <a href='bword://hidden'>secret link</a>\
            <img src='res/hidden.png'></span> after <a href='bword://visible'>visible link</a>.\
            <img src='res/visible.png'></div><p style='display:none'>hidden block</p>\
            <span hidden>hidden attribute</span> <span hidden style='display:inline'>attribute override</span> \
            <span class='hidden' style='display:block'>inline override</span> \
            <span class='locked' style='display:block'>important stylesheet wins</span>\
            <span style='display:none!important'>important inline hidden</span>\
            <p style='text-transform:lowercase'>ΟΣ<span hidden>Α</span> ΣΑ</p>\
            <picture class='hidden'><span>hidden picture text</span><img src='res/hidden.png'></picture>";
        write_dictionary(
            &root.0,
            "Hidden content",
            "sametypesequence=h\n",
            &[("term", html.as_bytes())],
        );
        fs::write(
            root.0.join("Hidden content.css"),
            ".hidden { display:none } .locked { display:none!important }",
        )
        .unwrap();
        let resources = root.0.join("res");
        fs::create_dir_all(&resources).unwrap();
        image::GrayImage::from_raw(1, 1, vec![128])
            .unwrap()
            .save(resources.join("hidden.png"))
            .unwrap();
        image::GrayImage::from_raw(1, 1, vec![192])
            .unwrap()
            .save(resources.join("visible.png"))
            .unwrap();

        let entry = DictionarySources {
            local: root.0.clone(),
            shared_storage: None,
        }
        .lookup("term", None)
        .unwrap()
        .pop()
        .unwrap();
        assert_eq!(
            entry.text,
            "before after visible link.\nattribute override inline override\nος σα"
        );
        let article = entry.article.as_ref().unwrap();
        assert_eq!(article.images.len(), 1);
        assert_eq!(article.images[0].resource, "visible.png");
        assert_eq!(article.links.len(), 1);
        let link = &article.links[0];
        assert_eq!(&entry.text[link.range.clone()], "visible link");
        assert_eq!(link.target.as_deref(), Some("visible"));
    }

    #[test]
    fn dictionary_html_lithuanian_lowercase_preserves_dot_before_above_accents() {
        let root = TestDirectory::new();
        let html = "<span lang='lt-LT' style='text-transform:lowercase'>I&#x301; J&#x301; Į&#x301; I<span hidden>&#x301;</span></span> \
            <a href='bword://tail'>Tail</a>";
        write_dictionary(
            &root.0,
            "Lithuanian casing",
            "sametypesequence=h\n",
            &[("term", html.as_bytes())],
        );

        let entry = DictionarySources {
            local: root.0.clone(),
            shared_storage: None,
        }
        .lookup("term", None)
        .unwrap()
        .pop()
        .unwrap();
        assert_eq!(
            entry.text,
            "i\u{0307}\u{0301} j\u{0307}\u{0301} į\u{0307}\u{0301} i Tail"
        );
        let link = &entry.article.as_ref().unwrap().links[0];
        assert_eq!(&entry.text[link.range.clone()], "Tail");
        assert_eq!(link.target.as_deref(), Some("tail"));
    }

    #[test]
    fn dictionary_html_lithuanian_uppercase_removes_contextual_dot_above() {
        let root = TestDirectory::new();
        let html = "<span lang='lt-LT' style='text-transform:uppercase'>i&#x307; i&#x323;&#x307; \
            i&#x301;&#x307; j&#x307; i<span hidden>&#x301;</span>&#x307;</span> \
            <a href='bword://tail'>Tail</a>";
        write_dictionary(
            &root.0,
            "Lithuanian uppercase casing",
            "sametypesequence=h\n",
            &[("term", html.as_bytes())],
        );

        let entry = DictionarySources {
            local: root.0.clone(),
            shared_storage: None,
        }
        .lookup("term", None)
        .unwrap()
        .pop()
        .unwrap();
        assert_eq!(entry.text, "I I\u{0323} I\u{0301}\u{0307} J I Tail");
        let link = &entry.article.as_ref().unwrap().links[0];
        assert_eq!(&entry.text[link.range.clone()], "Tail");
        assert_eq!(link.target.as_deref(), Some("tail"));
    }

    #[test]
    fn dictionary_html_turkic_lowercase_uses_visible_before_dot_context() {
        let root = TestDirectory::new();
        let html = "<span lang='tr' style='text-transform:lowercase'>I&#x323;&#x307; I&#x301;&#x307; İ I<span hidden>&#x307;</span></span> \
            <span lang='az-Latn' style='text-transform:lowercase'>I&#x307;</span> \
            <a href='bword://tail' lang='tr' style='text-transform:lowercase'>I&#x307; Tail</a>";
        write_dictionary(
            &root.0,
            "Turkic casing",
            "sametypesequence=h\n",
            &[("term", html.as_bytes())],
        );

        let entry = DictionarySources {
            local: root.0.clone(),
            shared_storage: None,
        }
        .lookup("term", None)
        .unwrap()
        .pop()
        .unwrap();
        assert_eq!(
            entry.text,
            "i\u{0323} \u{0131}\u{0301}\u{0307} i \u{0131} i i tail"
        );
        let link = &entry.article.as_ref().unwrap().links[0];
        assert_eq!(&entry.text[link.range.clone()], "i tail");
        assert_eq!(link.target.as_deref(), Some("tail"));
    }

    #[test]
    fn dictionary_html_turkic_uppercase_uses_locale_mappings_and_remaps_links() {
        let root = TestDirectory::new();
        let html = "<span lang='tr' style='text-transform:uppercase'>i ı I İ i&#x307; i&#x301;</span> \
            <span lang='az-Latn' style='text-transform:uppercase'>i ı</span> \
            <a href='bword://tail' lang='tr' style='text-transform:uppercase'>i Tail</a>";
        write_dictionary(
            &root.0,
            "Turkic uppercase casing",
            "sametypesequence=h\n",
            &[("term", html.as_bytes())],
        );

        let entry = DictionarySources {
            local: root.0.clone(),
            shared_storage: None,
        }
        .lookup("term", None)
        .unwrap()
        .pop()
        .unwrap();
        assert_eq!(entry.text, "İ I I İ İ\u{0307} İ\u{0301} İ I İ TAİL");
        let link = &entry.article.as_ref().unwrap().links[0];
        assert_eq!(&entry.text[link.range.clone()], "İ TAİL");
        assert_eq!(link.target.as_deref(), Some("tail"));
    }

    #[test]
    fn dictionary_css_direction_inherits_and_respects_cascade_and_inline_priority() {
        let root = TestDirectory::new();
        let html = "<body><p>Root direction.</p>\
            <p id='cascade'>Specific rule.</p>\
            <p id='inline' style='direction:ltr'>Important stylesheet.</p>\
            <p id='inline-important' style='direction:ltr!important'>Inline important.</p></body>";
        write_dictionary(
            &root.0,
            "Direction",
            "sametypesequence=h\n",
            &[("term", html.as_bytes())],
        );
        fs::write(
            root.0.join("Direction.css"),
            "body { direction: rtl } p { direction: rtl !important } \
             #cascade { direction: ltr !important } \
             #inline { direction: rtl !important } \
             #inline-important { direction: rtl !important }",
        )
        .unwrap();

        let entry = DictionarySources {
            local: root.0.clone(),
            shared_storage: None,
        }
        .lookup("term", None)
        .unwrap()
        .pop()
        .unwrap();
        let directions = entry
            .article
            .unwrap()
            .paragraphs
            .into_iter()
            .map(|paragraph| paragraph.direction)
            .collect::<Vec<_>>();
        assert_eq!(
            directions,
            [
                Some(parley::BaseDirection::Rtl),
                Some(parley::BaseDirection::Ltr),
                Some(parley::BaseDirection::Rtl),
                Some(parley::BaseDirection::Ltr),
            ]
        );
    }

    #[test]
    fn dictionary_css_colors_inherit_obey_cascade_and_keep_inline_text_ranges() {
        let root = TestDirectory::new();
        let html = "<body><p id='root'>Root gray.</p>\
            <p id='block'>Block <span class='shade'>deep  blue</span> tail.</p>\
            <p id='integer'>Integer RGB.</p>\
            <p id='important' style='color:#fff'>Stylesheet priority.</p>\
            <p id='inline' style='color:#fff!important'>Inline important.</p>\
            <p id='legacy'><font color='#0f0'>Legacy.</font></p></body>";
        write_dictionary(
            &root.0,
            "Color",
            "sametypesequence=h\n",
            &[("term", html.as_bytes())],
        );
        fs::write(
            root.0.join("Color.css"),
            "body { color: #666 } \
             #block { color: rgb(0%,0%,100%) !important } .shade { color: white } \
             #integer { color: rgb(255,0,0) } \
             #important { color: #000 !important } #inline { color: #000 !important }",
        )
        .unwrap();

        let entry = DictionarySources {
            local: root.0.clone(),
            shared_storage: None,
        }
        .lookup("term", None)
        .unwrap()
        .pop()
        .unwrap();
        assert_eq!(
            entry.text,
            "Root gray.\nBlock deep blue tail.\nInteger RGB.\nStylesheet priority.\nInline important.\nLegacy."
        );
        let article = entry.article.as_ref().unwrap();
        assert_eq!(
            article
                .paragraphs
                .iter()
                .map(|paragraph| paragraph.color)
                .collect::<Vec<_>>(),
            [Some(102), Some(29), Some(76), Some(0), Some(255), Some(150)]
        );
        assert_eq!(
            article
                .text_colors
                .iter()
                .map(|span| (entry.text[span.range.clone()].to_owned(), span.ink))
                .collect::<Vec<_>>(),
            [("deep blue".to_owned(), 255)]
        );
    }

    #[test]
    fn dictionary_css_text_decorations_follow_cascade_and_propagate_through_blocks() {
        let root = TestDirectory::new();
        let html = "<body><p id='root'>Root underline.</p>\
            <p id='strike'>Strike through.</p>\
            <p id='inline' style='text-decoration:underline'>Inline wins.</p>\
            <p id='inline-important' style='text-decoration:underline!important'>Inline important.</p>\
            <p id='combined'>Combined lines.</p></body>";
        write_dictionary(
            &root.0,
            "Decoration",
            "sametypesequence=h\n",
            &[("term", html.as_bytes())],
        );
        fs::write(
            root.0.join("Decoration.css"),
            "body { text-decoration: underline } p { text-decoration: line-through !important } \
             #strike { text-decoration: overline underline !important } \
             #inline { text-decoration: line-through !important } \
             #inline-important { text-decoration: line-through !important } \
             #combined { text-decoration: underline line-through }",
        )
        .unwrap();

        let entry = DictionarySources {
            local: root.0.clone(),
            shared_storage: None,
        }
        .lookup("term", None)
        .unwrap()
        .pop()
        .unwrap();
        let decorations = entry
            .article
            .unwrap()
            .paragraphs
            .into_iter()
            .map(|paragraph| paragraph.text_decoration)
            .collect::<Vec<_>>();
        assert_eq!(
            decorations,
            [
                article::TextDecoration {
                    underline: true,
                    overline: false,
                    line_through: true,
                },
                article::TextDecoration {
                    underline: true,
                    overline: true,
                    line_through: false,
                },
                article::TextDecoration {
                    underline: true,
                    overline: false,
                    line_through: true,
                },
                article::TextDecoration {
                    underline: true,
                    overline: false,
                    line_through: false,
                },
                article::TextDecoration {
                    underline: true,
                    overline: false,
                    line_through: true,
                },
            ]
        );
    }

    #[test]
    fn dictionary_inline_text_decorations_keep_exact_visible_text_ranges() {
        let root = TestDirectory::new();
        let html = "<p>Plain <span class='mark' style='text-decoration:line-through'>\
            styled  two   words</span> middle <span class='important' \
            style='text-decoration:underline!important'>priority</span> <a class='link' \
            href='harbor'>linked</a> <u>semantic</u> <s>removed</s> \
            <mark class='highlight'>marked</mark></p>";
        write_dictionary(
            &root.0,
            "Inline decoration",
            "sametypesequence=h\n",
            &[("term", html.as_bytes())],
        );
        fs::write(
            root.0.join("Inline decoration.css"),
            ".mark { text-decoration: underline !important } \
             .important { text-decoration: overline !important } \
             .link { text-decoration: overline } \
             .highlight { text-decoration: overline }",
        )
        .unwrap();

        let entry = DictionarySources {
            local: root.0.clone(),
            shared_storage: None,
        }
        .lookup("term", None)
        .unwrap()
        .pop()
        .unwrap();
        assert_eq!(
            entry.text,
            "Plain styled two words middle priority linked semantic removed marked"
        );
        let text = entry.text.clone();
        let article_data = entry.article.unwrap();
        let ranges = article_data
            .text_decorations
            .into_iter()
            .map(|span| (text[span.range].to_owned(), span.decoration))
            .collect::<Vec<_>>();
        assert_eq!(
            ranges,
            [
                (
                    "styled two words".to_owned(),
                    article::TextDecoration {
                        underline: true,
                        overline: false,
                        line_through: false,
                    },
                ),
                (
                    "priority".to_owned(),
                    article::TextDecoration {
                        underline: true,
                        overline: false,
                        line_through: false,
                    },
                ),
                (
                    "linked".to_owned(),
                    article::TextDecoration {
                        underline: false,
                        overline: true,
                        line_through: false,
                    },
                ),
                (
                    "semantic".to_owned(),
                    article::TextDecoration {
                        underline: true,
                        overline: false,
                        line_through: false,
                    },
                ),
                (
                    "removed".to_owned(),
                    article::TextDecoration {
                        underline: false,
                        overline: false,
                        line_through: true,
                    },
                ),
                (
                    "marked".to_owned(),
                    article::TextDecoration {
                        underline: false,
                        overline: true,
                        line_through: false,
                    },
                ),
            ]
        );
    }

    #[test]
    fn dictionary_css_backgrounds_cascade_for_blocks_and_keep_inline_text_offsets() {
        let root = TestDirectory::new();
        let html = "<body style='background-color:#eeeeee'><div id='panel' \
            style='background-color:#dddddd'><p>Base <span class='mark' \
            style='background-color:#cccccc!important'>styled  two words</span> tail</p>\
            <p id='block'>Block row.</p></div></body>";
        write_dictionary(
            &root.0,
            "Backgrounds",
            "sametypesequence=h\n",
            &[("term", html.as_bytes())],
        );
        fs::write(
            root.0.join("Backgrounds.css"),
            ".mark { background-color:#bbbbbb!important } \
             #block { background:#aaaaaa!important }",
        )
        .unwrap();

        let entry = DictionarySources {
            local: root.0.clone(),
            shared_storage: None,
        }
        .lookup("term", None)
        .unwrap()
        .pop()
        .unwrap();
        assert_eq!(
            entry
                .article
                .as_ref()
                .unwrap()
                .paragraphs
                .iter()
                .map(|paragraph| paragraph.background)
                .collect::<Vec<_>>(),
            [Some(221), Some(170)]
        );
        let text = entry.text.clone();
        let backgrounds = entry
            .article
            .unwrap()
            .text_backgrounds
            .into_iter()
            .map(|span| (text[span.range].to_owned(), span.gray))
            .collect::<Vec<_>>();
        assert_eq!(backgrounds, [("styled two words".to_owned(), 204)]);
    }

    #[test]
    fn dictionary_css_block_padding_expands_shorthand_and_obeys_cascade() {
        let root = TestDirectory::new();
        let html = "<p class='short'>Shorthand.</p>\
            <p id='inline' style='padding:4px 5px 6px 7px!important;padding-left:0px'>Inline.</p>\
            <p id='invalid' style='padding:-1px 2px'>Invalid negative padding.</p>";
        write_dictionary(
            &root.0,
            "Padding",
            "sametypesequence=h\n",
            &[("term", html.as_bytes())],
        );
        fs::write(
            root.0.join("Padding.css"),
            ".short { padding:1px 2px 3px 4px; padding-left:6px } #inline { padding:8px }",
        )
        .unwrap();

        let entry = DictionarySources {
            local: root.0.clone(),
            shared_storage: None,
        }
        .lookup("term", None)
        .unwrap()
        .pop()
        .unwrap();
        let article = entry.article.unwrap();
        let padding = &article.block_paddings;
        assert_eq!(
            [
                padding[0].top,
                padding[0].right,
                padding[0].bottom,
                padding[0].left,
            ],
            [
                Some(article::BlockSpacing::Pixels(100)),
                Some(article::BlockSpacing::Pixels(200)),
                Some(article::BlockSpacing::Pixels(300)),
                Some(article::BlockSpacing::Pixels(600)),
            ]
        );
        assert_eq!(
            [
                padding[1].top,
                padding[1].right,
                padding[1].bottom,
                padding[1].left,
            ],
            [
                Some(article::BlockSpacing::Pixels(400)),
                Some(article::BlockSpacing::Pixels(500)),
                Some(article::BlockSpacing::Pixels(600)),
                Some(article::BlockSpacing::Pixels(700)),
            ]
        );
        assert_eq!(padding.len(), 2);
    }

    #[test]
    fn dictionary_css_outer_padding_maps_across_nested_child_blocks() {
        let root = TestDirectory::new();
        let html = "<div id='box'><p>First child.</p><p>Second child.</p></div>";
        write_dictionary(
            &root.0,
            "OuterPadding",
            "sametypesequence=h\n",
            &[("term", html.as_bytes())],
        );
        fs::write(
            root.0.join("OuterPadding.css"),
            "#box { padding:2px 3px 4px 5px }",
        )
        .unwrap();

        let entry = DictionarySources {
            local: root.0.clone(),
            shared_storage: None,
        }
        .lookup("term", None)
        .unwrap()
        .pop()
        .unwrap();
        let text_length = entry.text.len();
        let article = entry.article.unwrap();
        assert_eq!(article.paragraphs.len(), 2);
        assert_eq!(article.block_paddings.len(), 1);
        let padding = &article.block_paddings[0];
        assert_eq!(padding.range, 0..text_length);
        assert_eq!(
            [padding.top, padding.right, padding.bottom, padding.left],
            [
                Some(article::BlockSpacing::Pixels(200)),
                Some(article::BlockSpacing::Pixels(300)),
                Some(article::BlockSpacing::Pixels(400)),
                Some(article::BlockSpacing::Pixels(500)),
            ]
        );
    }

    #[test]
    fn dictionary_css_block_borders_cascade_and_keep_nested_ranges() {
        let root = TestDirectory::new();
        let html = "<div class='outer'><p>First child.</p>\
            <div id='inner' class='inner' style='border-left:5px groove #777!important'>\
            <p>Inner first.</p><p>Inner last.</p></div><p>Final child.</p></div>";
        write_dictionary(
            &root.0,
            "Nested borders",
            "sametypesequence=h\n",
            &[("term", html.as_bytes())],
        );
        fs::write(
            root.0.join("Nested borders.css"),
            ".outer { border:2px dashed #666 } \
             .inner { border-width:1px 2px 3px 4px; \
                      border-style:solid dotted double ridge; \
                      border-color:#111 #222 #333 #444; \
                      border-left:1px solid #000!important } \
             #inner { border-top:4px groove #555!important }",
        )
        .unwrap();

        let entry = DictionarySources {
            local: root.0.clone(),
            shared_storage: None,
        }
        .lookup("term", None)
        .unwrap()
        .pop()
        .unwrap();
        let text = &entry.text;
        let article = entry.article.as_ref().unwrap();
        assert_eq!(article.paragraphs.len(), 4);
        assert!(
            article
                .paragraphs
                .iter()
                .all(|paragraph| { text[paragraph.range.clone()].trim().len() > 0 })
        );
        assert_eq!(article.block_borders.len(), 2);
        let outer = article
            .block_borders
            .iter()
            .find(|border| border.range == (0..text.len()))
            .unwrap();
        assert_eq!(
            outer.edges,
            [Some(article::BorderEdge {
                width: article::BlockSpacing::Pixels(200),
                style: article::BorderStyle::Dashed,
                gray: Some(102),
            }); 4]
        );

        let inner_start = text.find("Inner first.").unwrap();
        let inner_end = text.find("Inner last.").unwrap() + "Inner last.".len();
        let inner = article
            .block_borders
            .iter()
            .find(|border| border.range == (inner_start..inner_end))
            .unwrap();
        assert_eq!(
            inner.edges,
            [
                Some(article::BorderEdge {
                    width: article::BlockSpacing::Pixels(400),
                    style: article::BorderStyle::Groove,
                    gray: Some(85),
                }),
                Some(article::BorderEdge {
                    width: article::BlockSpacing::Pixels(200),
                    style: article::BorderStyle::Dotted,
                    gray: Some(34),
                }),
                Some(article::BorderEdge {
                    width: article::BlockSpacing::Pixels(300),
                    style: article::BorderStyle::Double,
                    gray: Some(51),
                }),
                Some(article::BorderEdge {
                    width: article::BlockSpacing::Pixels(500),
                    style: article::BorderStyle::Groove,
                    gray: Some(119),
                }),
            ]
        );
    }

    #[test]
    fn dictionary_css_font_sizes_inherit_and_obey_cascade_and_bounds() {
        let root = TestDirectory::new();
        let html = "<div class='large'><p class='child'>Relative cascade.</p>\
            <p class='child' style='font-size:100%'>Important stylesheet wins.</p>\
            <p class='child' style='font-size:100%!important'>Inline important wins.</p>\
            <p class='oversized'>Bounded size.</p><p class='pixels'>Pixel size.</p>\
            <p class='root-size'>Root relative size.</p><p class='keyword'>Keyword size.</p></div>";
        write_dictionary(
            &root.0,
            "Font sizing",
            "sametypesequence=h\n",
            &[("term", html.as_bytes())],
        );
        fs::write(
            root.0.join("Font sizing.css"),
            ".large { font-size: 150% } .child { font-size: 80% !important } \
             .child { font-size: 50% } .oversized { font-size: 500% } \
             .pixels { font-size: 24px } .root-size { font-size: 1.2rem } \
             .keyword { font-size: small }",
        )
        .unwrap();

        let entry = DictionarySources {
            local: root.0.clone(),
            shared_storage: None,
        }
        .lookup("term", None)
        .unwrap()
        .pop()
        .unwrap();
        let article = entry.article.unwrap();
        assert_eq!(
            article
                .paragraphs
                .iter()
                .map(|paragraph| paragraph.font_scale)
                .collect::<Vec<_>>(),
            [12_000, 12_000, 15_000, 30_000, 15_000, 12_000, 7_500]
        );
    }

    #[test]
    fn dictionary_inline_font_size_alone_preserves_article_metadata() {
        let root = TestDirectory::new();
        let html = "<p style='font-size:150%'>Scaled inline text.</p><p>Normal text.</p>\
            <p style='font-size:500%'>Bounded inline text.</p>";
        write_dictionary(
            &root.0,
            "Inline font sizing",
            "sametypesequence=h\n",
            &[("term", html.as_bytes())],
        );

        let entry = DictionarySources {
            local: root.0.clone(),
            shared_storage: None,
        }
        .lookup("term", None)
        .unwrap()
        .pop()
        .unwrap();
        assert!(entry.text.contains("Normal text."));
        let article = entry
            .article
            .expect("inline size should retain article metadata");
        assert_eq!(
            article
                .paragraphs
                .iter()
                .map(|paragraph| paragraph.font_scale)
                .collect::<Vec<_>>(),
            [15_000, 30_000]
        );
    }

    #[test]
    fn dictionary_css_font_weight_inherits_and_obeys_numeric_and_important_cascade() {
        let root = TestDirectory::new();
        let html = "<div class='heavy'><p>Inherited weight.</p>\
            <p class='medium'>Numeric regular weight.</p>\
            <p class='force' style='font-weight:400'>Important stylesheet weight.</p>\
            <p class='inline' style='font-weight:400!important'>Inline important reset.</p>\
            <p class='inline-bold' style='font-weight:700!important'>Inline important bold.</p></div>";
        write_dictionary(
            &root.0,
            "Font weight",
            "sametypesequence=h\n",
            &[("term", html.as_bytes())],
        );
        fs::write(
            root.0.join("Font weight.css"),
            ".heavy { font-weight: 700 } .medium { font-weight: 500; font-size: 101% } \
             .force { font-weight: 800 !important } \
             .inline { font-weight: 800 !important; font-size: 101% } \
             .inline-bold { font-weight: 400 !important; font-size: 101% }",
        )
        .unwrap();

        let entry = DictionarySources {
            local: root.0.clone(),
            shared_storage: None,
        }
        .lookup("term", None)
        .unwrap()
        .pop()
        .unwrap();
        let article = entry.article.unwrap();
        assert_eq!(
            article
                .paragraphs
                .iter()
                .map(|paragraph| paragraph.bold)
                .collect::<Vec<_>>(),
            [true, false, true, false, true]
        );
    }

    #[test]
    fn dictionary_semantic_and_inline_font_weights_keep_visible_ranges() {
        let root = TestDirectory::new();
        let html = "<p class='heavy'>Block <span style='font-weight:normal!important'>regular</span> bold.</p>\
            <p>Plain <strong>semantic bold</strong> plain.</p>";
        write_dictionary(
            &root.0,
            "Inline weight",
            "sametypesequence=h\n",
            &[("term", html.as_bytes())],
        );
        fs::write(
            root.0.join("Inline weight.css"),
            ".heavy { font-weight: 700 }",
        )
        .unwrap();

        let entry = DictionarySources {
            local: root.0.clone(),
            shared_storage: None,
        }
        .lookup("term", None)
        .unwrap()
        .pop()
        .unwrap();
        let text = entry.text.clone();
        let weights = entry
            .article
            .unwrap()
            .text_weights
            .into_iter()
            .map(|span| (text[span.range].trim().to_owned(), span.bold))
            .collect::<Vec<_>>();
        assert_eq!(
            weights,
            [
                ("regular".to_owned(), false),
                ("semantic bold".to_owned(), true)
            ]
        );
    }

    #[test]
    fn dictionary_semantic_and_inline_font_styles_keep_visible_ranges() {
        let root = TestDirectory::new();
        let html = "<p class='lean'>Italic block <span style='font-style:normal!important'>upright reset</span> italic resumes.</p>\
            <p>Plain <em>semantic emphasis</em> and <i>semantic italic</i>.</p>";
        write_dictionary(
            &root.0,
            "Inline italic",
            "sametypesequence=h\n",
            &[("term", html.as_bytes())],
        );
        fs::write(
            root.0.join("Inline italic.css"),
            ".lean { font-style: oblique 10deg }",
        )
        .unwrap();

        let entry = DictionarySources {
            local: root.0.clone(),
            shared_storage: None,
        }
        .lookup("term", None)
        .unwrap()
        .pop()
        .unwrap();
        let text = entry.text.clone();
        let article = entry.article.unwrap();
        assert!(article.paragraphs[0].italic);
        let italics = article
            .text_italics
            .into_iter()
            .map(|span| (text[span.range].trim().to_owned(), span.italic))
            .collect::<Vec<_>>();
        assert_eq!(
            italics,
            [
                ("upright reset".to_owned(), false),
                ("semantic emphasis".to_owned(), true),
                ("semantic italic".to_owned(), true),
            ]
        );
    }

    #[test]
    fn dictionary_css_line_height_inherits_lengths_and_unitless_factors() {
        let root = TestDirectory::new();
        let html = "<div id='length' style='font-size:150%;line-height:160%'>\
            <p style='font-size:200%'>Absolute line height.</p></div>\
            <div id='factor' style='font-size:150%;line-height:1.4'>\
            <p style='font-size:200%'>Inherited multiplier.</p></div>\
            <p id='cascade' style='line-height:1.8'>Important stylesheet.</p>\
            <p id='inline' style='line-height:1.8!important'>Inline important.</p>\
            <p id='normal' style='line-height:normal'>Normal spacing.</p>";
        write_dictionary(
            &root.0,
            "Line spacing",
            "sametypesequence=h\n",
            &[("term", html.as_bytes())],
        );
        fs::write(
            root.0.join("Line spacing.css"),
            "#cascade { line-height: 2 !important } \
             #inline { line-height: 2 !important }",
        )
        .unwrap();

        let entry = DictionarySources {
            local: root.0.clone(),
            shared_storage: None,
        }
        .lookup("term", None)
        .unwrap()
        .pop()
        .unwrap();
        let article = entry.article.unwrap();
        assert_eq!(
            article
                .paragraphs
                .iter()
                .map(|paragraph| paragraph.line_height)
                .collect::<Vec<_>>(),
            [
                Some(article::LineHeight::Length(24_000)),
                Some(article::LineHeight::Factor(14_000)),
                Some(article::LineHeight::Factor(20_000)),
                Some(article::LineHeight::Factor(18_000)),
                Some(article::LineHeight::Normal),
            ]
        );
    }

    #[test]
    fn dictionary_html_loads_bounded_local_linked_stylesheets_only() {
        let root = TestDirectory::new();
        let html = "<link rel='alternate stylesheet' href='res/linked.css'>\
            <link rel='stylesheet' href='../escape.css'>\
            <link rel='stylesheet' href='https://example.invalid/remote.css'>\
            <p style='margin-top:3px'>Styled from the local linked sheet.</p>\
            <p style='margin:5% 2em'>Inline block<br>spacing.</p>\
            <p style='margin:0.25em'>Single edge.</p>\
            <p style='margin:1px 2px 3px 4px'>Four edges.</p>\
            <p style='margin:-1.5em -2px -2.25em'>Signed edges.</p>";
        write_dictionary(
            &root.0,
            "Linked",
            "sametypesequence=h\n",
            &[("term", html.as_bytes())],
        );
        fs::write(root.0.join("Linked.css"), "p { text-align: left }").unwrap();
        let resources = root.0.join("res");
        fs::create_dir_all(&resources).unwrap();
        fs::write(
            resources.join("linked.css"),
            "p { text-align: center; text-indent: 2em; margin: 1.5em 4px 2.25em; margin-bottom: 3em }",
        )
        .unwrap();

        let entry = DictionarySources {
            local: root.0.clone(),
            shared_storage: None,
        }
        .lookup("term", None)
        .unwrap()
        .pop()
        .unwrap();
        assert_eq!(
            entry.text,
            "Styled from the local linked sheet.\nInline block\nspacing.\nSingle edge.\nFour edges.\nSigned edges."
        );
        let article = entry.article.unwrap();
        let paragraph = &article.paragraphs[0];
        assert_eq!(paragraph.alignment, Some(article::Alignment::Center));
        assert_eq!(paragraph.text_indent, Some(article::TextIndent::Em(200)));
        assert_eq!(
            paragraph.margin_top,
            Some(article::BlockSpacing::Pixels(300))
        );
        assert_eq!(
            paragraph.margin_right,
            Some(article::BlockSpacing::Pixels(400))
        );
        assert_eq!(
            paragraph.margin_bottom,
            Some(article::BlockSpacing::Em(300))
        );
        assert_eq!(
            paragraph.margin_left,
            Some(article::BlockSpacing::Pixels(400))
        );
        assert_eq!(
            article.paragraphs[1].margin_top,
            Some(article::BlockSpacing::Percent(500))
        );
        assert_eq!(
            article.paragraphs[1].margin_bottom,
            Some(article::BlockSpacing::Percent(500))
        );
        assert_eq!(
            article.paragraphs[1].margin_right,
            Some(article::BlockSpacing::Em(200))
        );
        assert_eq!(
            article.paragraphs[1].margin_left,
            Some(article::BlockSpacing::Em(200))
        );
        assert_eq!(
            article.paragraphs[1].block_scope,
            article.paragraphs[2].block_scope
        );
        assert_ne!(
            article.paragraphs[0].block_scope,
            article.paragraphs[1].block_scope
        );
        assert_eq!(
            article.paragraphs[3].margin_top,
            Some(article::BlockSpacing::Em(25))
        );
        assert_eq!(
            article.paragraphs[3].margin_right,
            Some(article::BlockSpacing::Em(25))
        );
        assert_eq!(
            article.paragraphs[3].margin_bottom,
            Some(article::BlockSpacing::Em(25))
        );
        assert_eq!(
            article.paragraphs[3].margin_left,
            Some(article::BlockSpacing::Em(25))
        );
        assert_eq!(
            article.paragraphs[4].margin_top,
            Some(article::BlockSpacing::Pixels(100))
        );
        assert_eq!(
            article.paragraphs[4].margin_right,
            Some(article::BlockSpacing::Pixels(200))
        );
        assert_eq!(
            article.paragraphs[4].margin_bottom,
            Some(article::BlockSpacing::Pixels(300))
        );
        assert_eq!(
            article.paragraphs[4].margin_left,
            Some(article::BlockSpacing::Pixels(400))
        );
        assert_eq!(
            article.paragraphs[5].margin_top,
            Some(article::BlockSpacing::Em(-150))
        );
        assert_eq!(
            article.paragraphs[5].margin_right,
            Some(article::BlockSpacing::Pixels(-200))
        );
        assert_eq!(
            article.paragraphs[5].margin_bottom,
            Some(article::BlockSpacing::Em(-225))
        );
        assert_eq!(
            article.paragraphs[5].margin_left,
            Some(article::BlockSpacing::Pixels(-200))
        );
    }

    #[test]
    fn dictionary_cross_references_keep_canonical_ranges_and_reject_other_targets() {
        let prefix = "Header\0";
        let html = "<p>See <a href='bword://port%20%C3%A9clair'> café <br> au   lait </a>. \
            <a href='https://example.invalid'>Web</a> <a href='file:///private/file'>File</a> \
            <a href='bword://https%3A%2F%2Fexample.invalid'>Wrapped URL</a> \
            <a href='bword://bad%GG'>Bad escape</a> <a href='bword://%0Aheader'>Control</a> \
            <a href='bword://'>Empty destination</a></p>";
        let record = format!("{prefix}{html}");
        let (text, article) =
            definition_with_article(record.as_bytes(), Some(b"mh"), None).unwrap();
        let links = article.unwrap().links;
        assert_eq!(
            text,
            "Header\nSee café\nau lait . Web File Wrapped URL Bad escape Control Empty destination"
        );
        assert_eq!(&text[links[0].range.clone()], "café\nau lait");
        assert_eq!(links[0].target.as_deref(), Some("port éclair"));
        assert_eq!(links.len(), 7);
        assert!(links[1..].iter().all(|link| link.target.is_none()));
        assert_eq!(&text[links[1].range.clone()], "Web");
        assert_eq!(&text[links[6].range.clone()], "Empty destination");
        assert!(
            links
                .windows(2)
                .all(|pair| pair[0].range.end <= pair[1].range.start)
        );
    }

    #[test]
    fn dictionary_html_article_bounds_structure_and_leaves_untrusted_resources_inert() {
        let open = "<blockquote lang='../../files' dir='untrusted'>".repeat(64);
        let close = "</blockquote>".repeat(64);
        let active = "<script>hidden_script()</script><style>.hidden {color:red}</style>\
            <img src='file:///private/file' onload='hidden_load()'><a href='https://example.invalid'>Anchor label</a>";
        let html = format!("{open}<p>Visible sense.</p>{active}{close}");
        let (text, article) = definition_with_article(html.as_bytes(), Some(b"h"), None).unwrap();
        assert_eq!(text, "Visible sense.\nAnchor label");
        assert!(article.is_none());
        let html = format!(
            "<ol start='9999999999999'><li dir='rtl' lang='{}'>{active}</li></ol>",
            "q".repeat(200)
        );
        let (text, article) = definition_with_article(html.as_bytes(), Some(b"h"), None).unwrap();
        let paragraphs = article.unwrap().paragraphs;
        assert_eq!(text, "Anchor label");
        assert_eq!(paragraphs.len(), 1);
        assert_eq!(
            paragraphs[0].marker,
            Some(crate::dictionary::article::Marker::Number(1))
        );
        assert_eq!(paragraphs[0].language, None);
    }

    #[cfg(feature = "kindle")]
    #[test]
    fn search_reader_and_existing_koreader_dictionaries_in_preference_order() {
        let temp = TestDirectory::new();
        let docs = temp.0.join("documents");
        let data = temp.0.join("reader/data");
        let local = data.join("dictionaries");
        let shared = temp.0.join("koreader/data");
        for (root, definition) in [
            (local.clone(), "Reader"),
            (shared.join("dict"), "KOReader"),
            (shared.join("dict_ext"), "Extended"),
        ] {
            fs::create_dir_all(&root).unwrap();
            write_dictionary(
                &root,
                "Same",
                "sametypesequence=m\n",
                &[("word", definition.as_bytes())],
            );
        }
        let sources = DictionarySources::for_reader(&docs, &data);
        let dictionaries = sources.installed().unwrap();
        assert_eq!(dictionaries.len(), 3);
        assert_eq!(dictionaries[0].path, Path::new("Same.ifo"));
        assert_ne!(dictionaries[1].path, dictionaries[2].path);
        for (file, first) in dictionaries.iter().zip(["Reader", "KOReader", "Extended"]) {
            let result = sources.lookup("word", Some(&file.path)).unwrap();
            assert_eq!(result.len(), 3);
            assert_eq!(result[0].text, first);
        }
        fs::remove_dir_all(&local).unwrap();
        assert_eq!(sources.lookup("word", None).unwrap()[0].text, "KOReader");
        assert!(!local.exists());
        assert!(
            DictionarySources::for_reader(&temp.0.join("custom"), &data)
                .installed()
                .unwrap()
                .is_empty()
        );
    }

    #[cfg(all(unix, feature = "kindle"))]
    #[test]
    fn shared_dictionary_discovery_skips_redirected_or_inaccessible_sources() {
        let temp = TestDirectory::new();
        let data = temp.0.join("reader/data");
        let local = data.join("dictionaries");
        fs::create_dir_all(&local).unwrap();
        write_dictionary(
            &local,
            "Home",
            "sametypesequence=m\n",
            &[("word", b"Reader")],
        );
        let other = temp.0.join("elsewhere/data/dict");
        fs::create_dir_all(&other).unwrap();
        write_dictionary(
            &other,
            "Other",
            "sametypesequence=m\n",
            &[("word", b"Other")],
        );
        std::os::unix::fs::symlink(temp.0.join("elsewhere"), temp.0.join("koreader")).unwrap();
        let sources = DictionarySources::for_reader(&temp.0.join("documents"), &data);
        assert_eq!(sources.installed().unwrap().len(), 1);
        fs::remove_file(temp.0.join("koreader")).unwrap();
        let shared = temp.0.join("koreader/data");
        fs::create_dir_all(&shared).unwrap();
        fs::write(shared.join("dict_ext"), b"unavailable").unwrap();
        std::os::unix::fs::symlink(&other, shared.join("dict")).unwrap();
        assert_eq!(sources.lookup("word", None).unwrap().len(), 1);
    }

    #[test]
    fn follows_synonym_ordinals_through_plain_and_compressed_dictionaries() {
        let temp = TestDirectory::new();
        write_dictionary(
            &temp.0,
            "Harbor",
            "sametypesequence=m\n",
            &[("lamp", b"First."), ("lantern", b"Second.")],
        );
        write_synonyms(
            &temp.0,
            "Harbor",
            &[("firelight", 0), ("firelight", 1), ("Straße", 1)],
        );
        write_dictionary(
            &temp.0,
            "Shore",
            "sametypesequence=m\n",
            &[("torch", b"Third.")],
        );
        write_synonyms(&temp.0, "Shore", &[("firelight", 0), ("lantern", 0)]);
        pack_dictionary(&temp.0, "Shore", 8);

        let names = |rows: Vec<Definition>| {
            rows.into_iter()
                .map(|definition| (definition.word, definition.text))
                .collect::<Vec<_>>()
        };
        let first = ("lamp".into(), "First.".into());
        let second = ("lantern".into(), "Second.".into());
        let third = ("torch".into(), "Third.".into());
        assert_eq!(
            names(lookup(&temp.0, "firelight").unwrap()),
            vec![first.clone(), second.clone(), third.clone()]
        );
        assert_eq!(
            names(lookup_preferred(&temp.0, "firelight", Some(Path::new("Shore.ifo"))).unwrap()),
            vec![third.clone(), first, second.clone()]
        );
        assert_eq!(
            names(lookup(&temp.0, "STRASSE").unwrap()),
            vec![second.clone()]
        );
        for query in ["lantern", "LANTERN"] {
            assert_eq!(
                names(lookup_preferred(&temp.0, query, Some(Path::new("Shore.ifo"))).unwrap()),
                vec![third.clone(), second.clone()]
            );
        }
    }

    #[test]
    fn malformed_or_missing_synonyms_leave_the_headword_available() {
        let temp = TestDirectory::new();
        write_dictionary(
            &temp.0,
            "Shore",
            "sametypesequence=m\n",
            &[("lamp", b"Still here.")],
        );
        write_synonyms(&temp.0, "Shore", &[("firelight", 0), ("lantern", 0)]);
        let path = temp.0.join("Shore.syn");
        let valid = fs::read(&path).unwrap();
        let mut invalid_target = valid.clone();
        *invalid_target.last_mut().unwrap() = 1;
        let mut invalid_utf8 = valid.clone();
        invalid_utf8[valid.len() - 5 - "lantern".len()] = 0xff;
        let mut extra = valid.clone();
        extra.push(0);
        for bytes in [
            &valid[..valid.len() - 1],
            &invalid_target,
            &invalid_utf8,
            &extra,
        ] {
            fs::write(&path, bytes).unwrap();
            assert!(lookup(&temp.0, "firelight").unwrap().is_empty());
            assert_eq!(lookup(&temp.0, "lamp").unwrap()[0].text, "Still here.");
        }
        fs::remove_file(&path).unwrap();
        assert!(lookup(&temp.0, "firelight").unwrap().is_empty());
        assert_eq!(lookup(&temp.0, "lamp").unwrap()[0].text, "Still here.");
    }

    #[test]
    fn each_dictionary_can_supply_its_own_headword_or_inflected_synonym() {
        let temp = TestDirectory::new();
        write_dictionary(
            &temp.0,
            "North",
            "sametypesequence=m\n",
            &[("moving", b"Travelling.")],
        );
        write_dictionary(
            &temp.0,
            "South",
            "sametypesequence=m\n",
            &[
                ("move", b"Change position."),
                ("run", b"Proceed quickly."),
                ("transport", b"Carry from place to place."),
            ],
        );
        write_synonyms(&temp.0, "South", &[("carry", 2)]);
        let sources = DictionarySources {
            local: temp.0.clone(),
            shared_storage: None,
        };
        let query = |word, enabled| {
            sources
                .lookup_configured(word, &[], &[], &[], enabled)
                .unwrap()
                .into_iter()
                .map(|r| r.definition.word)
                .collect::<Vec<_>>()
        };
        assert_eq!(query("moving", true), ["moving", "move"]);
        assert_eq!(query("moving", false), ["moving"]);
        assert_eq!(query("running", true), ["run"]);
        assert_eq!(query("carried", true), ["transport"]);
        assert!(query("carried", false).is_empty());
        assert!(query("đang", true).is_empty());
    }

    #[test]
    fn parses_tagged_and_shared_fields_to_safe_text() {
        let temp = TestDirectory::new();
        let nested = temp.0.join("travel");
        fs::create_dir(&nested).unwrap();
        write_dictionary(&nested, "Words", "", &[(
            "tide", b"t/taid/\0h<b>Rise &amp; fall</b><br>of the sea.<script>hidden</script><img src='https://example.org/p'>\0",
        )]);
        write_dictionary(
            &nested,
            "More",
            "sametypesequence=tg\n",
            &[("bank", b"/bank/\0<b>Ground</b> by a river.")],
        );
        assert_eq!(
            lookup(&temp.0, "tide").unwrap()[0].text,
            "/taid/\nRise & fall\nof the sea."
        );
        assert_eq!(
            lookup(&temp.0, "bank").unwrap()[0].text,
            "/bank/\nGround by a river."
        );
    }

    #[test]
    fn rejects_index_records_outside_the_data_file() {
        let temp = TestDirectory::new();
        write_dictionary(
            &temp.0,
            "Shore",
            "sametypesequence=m\n",
            &[("tide", b"A short definition.")],
        );
        fs::write(temp.0.join("Shore.dict"), b"tiny").unwrap();
        assert_eq!(
            lookup(&temp.0, "tide").unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
    }

    #[cfg(unix)]
    #[test]
    fn ignores_symlinked_folders_and_rejects_symlinked_data() {
        let root = TestDirectory::new();
        let outside = TestDirectory::new();
        write_dictionary(
            &outside.0,
            "Shore",
            "sametypesequence=m\n",
            &[("tide", b"Definition outside the configured root.")],
        );
        std::os::unix::fs::symlink(&outside.0, root.0.join("other")).unwrap();
        assert!(lookup(&root.0, "tide").unwrap().is_empty());
        for ext in ["ifo", "idx"] {
            fs::copy(
                outside.0.join(format!("Shore.{ext}")),
                root.0.join(format!("Shore.{ext}")),
            )
            .unwrap();
        }
        std::os::unix::fs::symlink(outside.0.join("Shore.dict"), root.0.join("Shore.dict"))
            .unwrap();
        assert_eq!(
            lookup(&root.0, "tide").unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
    }
}
