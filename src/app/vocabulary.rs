//! Local vocabulary review data and the reading workflow that owns it.
//! Scheduling follows the observed KOReader vocabulary-builder contract.
use primitive_app::Change;
use primitive_ui::{BODY, CAPTION, Canvas, Input, PAPER, Press, Rect, keyboard_key};
use ring::digest::{SHA256, digest};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
};

use super::{Action, Item, Reader, Result, Screen, interface_language::InterfaceLanguage};
use super::{reading_history::sqlite_import::files, vocabulary_sqlite};
use primitive_ui::Rows;

const VOCABULARY_DATABASE: &str = "vocabulary_builder.sqlite3";

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub(super) struct Entry {
    pub book: String,
    pub created_at: Option<u64>,
    pub reviewed_at: Option<u64>,
    pub due_at: Option<u64>,
    pub reviews: u32,
    pub streak: u32,
    pub before: Option<String>,
    pub after: Option<String>,
    pub highlight: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub(super) struct Vocabulary {
    pub automatic: bool,
    pub with_context: bool,
    pub due_only: bool,
    pub books: BTreeSet<String>,
    pub excluded_books: BTreeSet<String>,
    pub words: BTreeMap<String, Entry>,
}

impl Default for Vocabulary {
    fn default() -> Self {
        Self {
            automatic: false,
            with_context: true,
            due_only: false,
            books: BTreeSet::new(),
            excluded_books: BTreeSet::new(),
            words: BTreeMap::new(),
        }
    }
}

impl Entry {
    fn review(&mut self, got_it: bool, now: u64) {
        self.reviews = if got_it {
            self.reviews.saturating_add(1)
        } else {
            self.reviews.saturating_sub(1)
        };
        self.streak = if got_it {
            self.streak.saturating_add(1)
        } else {
            0
        };
        let seconds = match self.streak {
            0 => 300,
            1 => 1800,
            2 => 43_200,
            3 => 86_400,
            4 => 172_800,
            5 => 345_600,
            6 => 604_800,
            7 => 1_296_000,
            n => 2_592_000u64 << (n - 8).min(6),
        };
        self.reviewed_at = Some(now);
        self.due_at = Some(now.saturating_add(seconds));
    }
}

impl Vocabulary {
    pub fn remember(&mut self, word: &str, mut entry: Entry, now: u64) {
        if !entry.book.is_empty() {
            self.books.insert(entry.book.clone());
        }
        if let Some(prior) = self.words.get(word) {
            entry.reviews = prior.reviews.saturating_sub(1);
            entry.reviewed_at = prior.reviewed_at;
            if entry.before.is_none() {
                entry.before = prior.before.clone();
            }
            if entry.after.is_none() {
                entry.after = prior.after.clone();
            }
            if entry.highlight.is_none() {
                entry.highlight = prior.highlight.clone();
            }
        } else {
            entry.reviewed_at = Some(now);
        }
        entry.created_at = Some(now);
        entry.due_at = Some(now.saturating_add(300));
        entry.streak = 0;
        self.words.insert(word.to_owned(), entry);
    }

    fn visible(&self, query: &str, now: u64) -> Vec<(&String, &Entry)> {
        let query = query.to_lowercase();
        let mut entries: Vec<_> = self
            .words
            .iter()
            .filter(|(word, entry)| {
                !self.excluded_books.contains(&entry.book)
                    && (!self.due_only || entry.due_at.is_none_or(|due| due <= now))
                    && (query.is_empty() || word_matches(&query, &word.to_lowercase()))
            })
            .collect();
        entries.sort_by(|(a, x), (b, y)| {
            let dates = x.due_at.cmp(&y.due_at);
            (if self.due_only {
                dates.reverse()
            } else {
                dates
            })
            .then(a.cmp(b))
        });
        entries
    }

    fn book_names(&self) -> BTreeSet<String> {
        self.books
            .iter()
            .chain(self.excluded_books.iter())
            .cloned()
            .chain(self.words.values().map(|entry| entry.book.clone()))
            .collect()
    }
}

/// KOReader's vocabulary search: `%` stands for any letters and `_` for one
/// (SQL LIKE, matched against the whole word); without either, the text may
/// appear anywhere in the word. Both sides are lowercase.
fn word_matches(query: &str, word: &str) -> bool {
    if !query.contains(['%', '_']) {
        return word.contains(query);
    }
    let pattern: Vec<char> = query.chars().collect();
    let text: Vec<char> = word.chars().collect();
    // Iterative LIKE with backtracking to the last `%`.
    let (mut p, mut t) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while t < text.len() {
        if p < pattern.len() && (pattern[p] == '_' || pattern[p] == text[t]) {
            p += 1;
            t += 1;
        } else if p < pattern.len() && pattern[p] == '%' {
            star = Some((p, t));
            p += 1;
        } else if let Some((star_p, star_t)) = star {
            p = star_p + 1;
            t = star_t + 1;
            star = Some((star_p, star_t + 1));
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|&c| c == '%')
}
#[derive(Clone, Debug)]
pub(super) enum Command {
    Open(String),
    /// KOReader's quick deletion mode: a tap on a listed word removes it.
    ToggleQuickDelete,
    QuickRemove(String),
    /// KOReader's book filter bulk choices.
    SelectAllBooks,
    DeselectAllBooks,
    /// KOReader's word Copy button.
    Copy,
    Context,
    Review(bool),
    /// KOReader's Forgot / Got it buttons on a due row of the word list.
    ReviewListed(String, bool),
    /// A tap on a listed word looks it up, as KOReader's list does.
    LookUpListed(String),
    Undo,
    Reset,
    Remove,
    ClearAll,
    ConfirmReset,
    ConfirmClearAll,
    ConfirmResetWord,
    ConfirmRemove,
    ToggleAutomatic,
    ToggleContext,
    ToggleDue,
    ToggleBook(String),
    AssignBook,
    ChooseBook(String),
    NewBook,
    ClearFilter,
    Search,
    BeginImport,
    PreviewImport,
    BrowseImportFiles,
    ImportFolder(PathBuf),
    ImportFile(PathBuf),
    ApplyImport,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Confirmation {
    Reset,
    Remove,
    ClearAll,
}

#[derive(Default)]
pub(super) struct View {
    pub word: Option<String>,
    pub query: String,
    pub(super) quick_delete: bool,
    undo: BTreeMap<String, Entry>,
    confirm: Option<Confirmation>,
    reset_word: bool,
    pub repeated: Option<(String, Entry)>,
    confirmation_origin: Option<Screen>,
    text_page: usize,
    text_pages: std::cell::Cell<usize>,
    rename_book: Option<BookEdit>,
    assigning_book: bool,
    /// `(page to restore on cancel, number of pages in the current list)`.
    pub(super) page_jump: Option<(usize, usize)>,
    import: Import,
}

impl View {
    pub(super) fn keyboard_active(&self) -> bool {
        self.rename_book.is_some()
    }
}

#[derive(Default)]
struct Import {
    pending: Option<PendingImport>,
    picker: Option<ImportPicker>,
}

#[derive(Clone)]
struct PendingImport {
    path: PathBuf,
    checksum: [u8; 32],
    records: vocabulary_sqlite::Records,
}

struct ImportPicker {
    directory: PathBuf,
    listing: files::Listing,
}

#[derive(Clone)]
enum BookEdit {
    Rename(String),
    Assign,
    Virtual,
}

pub(super) fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

impl Reader {
    pub(super) fn vocabulary_items(&self) -> Vec<Item> {
        let language = self.controls.interface_language;
        let data = &self.lookup_history.review;
        match self.screen {
            Screen::Vocabulary => {
                let entries = data.visible(&self.vocabulary_view.query, now());
                let mut items = vec![
                    Item::new(
                        language.vocabulary_settings_text("Review options"),
                        Action::Show(Screen::VocabularyOptions),
                    )
                    .detail(if language.uses_english_fallback() {
                        format!(
                            "{} words · {}",
                            entries.len(),
                            if data.due_only {
                                "Due for review"
                            } else {
                                "All scheduled words"
                            }
                        )
                    } else {
                        format!(
                            "{} từ · {}",
                            entries.len(),
                            language.vocabulary_settings_text(if data.due_only {
                                "Due for review"
                            } else {
                                "All scheduled words"
                            })
                        )
                    }),
                    Item::new(
                        language.vocabulary_settings_text("Find a word"),
                        Action::Vocabulary(Command::Search),
                    )
                    .detail(&self.vocabulary_view.query),
                ];
                if !self.vocabulary_view.query.is_empty() {
                    items.push(Item::new(
                        language.vocabulary_settings_text("Clear search"),
                        Action::Vocabulary(Command::ClearFilter),
                    ));
                }
                let quick = self.vocabulary_view.quick_delete;
                items.push(
                    Item::new(
                        language.vocabulary_settings_text("Quick deletion"),
                        Action::Vocabulary(Command::ToggleQuickDelete),
                    )
                    .detail(if quick {
                        language.vocabulary_settings_text("On · tap a word to remove it")
                    } else {
                        language.vocabulary_settings_text(on_off(false))
                    }),
                );
                items.extend(entries.into_iter().map(|(word, entry)| {
                    Item::new(
                        word,
                        Action::Vocabulary(if quick {
                            Command::QuickRemove(word.clone())
                        } else {
                            Command::Open(word.clone())
                        }),
                    )
                    .detail(format!(
                        "{} · {}",
                        source(entry, language),
                        due(entry, language)
                    ))
                }));
                items
            }
            Screen::VocabularyOptions => vec![
                Item::new(
                    language.vocabulary_settings_text("Show due words only"),
                    Action::Vocabulary(Command::ToggleDue),
                )
                .detail(language.vocabulary_settings_text(on_off(data.due_only))),
                Item::new(
                    language.vocabulary_settings_text("Add dictionary lookups automatically"),
                    Action::Vocabulary(Command::ToggleAutomatic),
                )
                .detail(language.vocabulary_settings_text(on_off(data.automatic))),
                Item::new(
                    language.vocabulary_settings_text("Save reading context"),
                    Action::Vocabulary(Command::ToggleContext),
                )
                .detail(language.vocabulary_settings_text(on_off(data.with_context))),
                Item::new(
                    language.vocabulary_settings_text("Filter by book"),
                    Action::Show(Screen::VocabularyBooks),
                )
                .detail(if language.uses_english_fallback() {
                    format!("{} books excluded", data.excluded_books.len())
                } else {
                    format!("Đã loại trừ {} sách", data.excluded_books.len())
                }),
                Item::new(
                    language.vocabulary_settings_text("Reset all review progress"),
                    Action::Vocabulary(Command::ConfirmReset),
                ),
                Item::new(
                    language.vocabulary_settings_text("Clear all words"),
                    Action::Vocabulary(Command::ConfirmClearAll),
                )
                .detail(language.vocabulary_settings_text("Remove saved words and review data")),
                Item::new(
                    language.vocabulary_settings_text("Import KOReader vocabulary"),
                    Action::Vocabulary(Command::BeginImport),
                )
                .detail(language.vocabulary_settings_text(
                    "Copy a closed vocabulary_builder.sqlite3 to Documents",
                )),
            ],
            Screen::VocabularyImport => self.vocabulary_import_items(),
            Screen::VocabularyImportFiles => self.vocabulary_import_file_items(),
            Screen::VocabularyBooks => {
                let books = data.book_names();
                let assigning = self.vocabulary_view.assigning_book;
                let current = self
                    .vocabulary_view
                    .word
                    .as_ref()
                    .and_then(|word| data.words.get(word))
                    .map(|entry| entry.book.as_str());
                let mut items: Vec<_> = books
                    .into_iter()
                    .map(|book| {
                        Item::new(
                            if book.is_empty() {
                                language.vocabulary_settings_text("Dictionary lookup")
                            } else {
                                &book
                            },
                            Action::Vocabulary(if assigning {
                                Command::ChooseBook(book.clone())
                            } else {
                                Command::ToggleBook(book.clone())
                            }),
                        )
                        .detail(
                            if assigning && current == Some(book.as_str()) {
                                language.vocabulary_settings_text("Current source")
                            } else if assigning {
                                language.vocabulary_settings_text("Move this word here")
                            } else if data.excluded_books.contains(&book) {
                                language.vocabulary_settings_text("Excluded · Hold to rename")
                            } else if !data.words.values().any(|entry| entry.book == book) {
                                language.vocabulary_settings_text("Virtual book · Hold to rename")
                            } else {
                                language.vocabulary_settings_text("Included · Hold to rename")
                            },
                        )
                    })
                    .collect();
                if assigning {
                    items.insert(
                        0,
                        Item::new(
                            language.vocabulary_settings_text("New book title"),
                            Action::Vocabulary(Command::NewBook),
                        ),
                    );
                } else {
                    items.splice(
                        0..0,
                        [
                            Item::new(
                                language.vocabulary_settings_text("Add virtual book"),
                                Action::Vocabulary(Command::NewBook),
                            ),
                            Item::new(
                                language.vocabulary_settings_text("Select all books"),
                                Action::Vocabulary(Command::SelectAllBooks),
                            ),
                            Item::new(
                                language.vocabulary_settings_text("Deselect all books"),
                                Action::Vocabulary(Command::DeselectAllBooks),
                            ),
                        ],
                    );
                }
                items
            }
            Screen::VocabularyWord => {
                let Some(word) = &self.vocabulary_view.word else {
                    return vec![];
                };
                let Some(entry) = data.words.get(word) else {
                    return vec![];
                };
                let mut items = vec![Item::new(word, Action::Heading).detail(format!(
                    "{} · {}",
                    source(entry, language),
                    due(entry, language)
                ))];
                if entry.before.is_some() || entry.after.is_some() || entry.highlight.is_some() {
                    items.push(
                        Item::new(
                            language.vocabulary_settings_text("Reading context"),
                            Action::Vocabulary(Command::Context),
                        )
                        .detail(entry.highlight.as_deref().unwrap_or(word)),
                    );
                }
                items.extend([
                    Item::new(
                        language.vocabulary_settings_text("Show definition"),
                        Action::LookUp(word.clone()),
                    ),
                    Item::new(
                        language.vocabulary_settings_text("Copy word"),
                        Action::Vocabulary(Command::Copy),
                    ),
                    Item::new(
                        language.vocabulary_settings_text("Change source book"),
                        Action::Vocabulary(Command::AssignBook),
                    )
                    .detail(source(entry, language)),
                    Item::new(
                        language.vocabulary_settings_text("Got it"),
                        Action::Vocabulary(Command::Review(true)),
                    )
                    .detail(language.vocabulary_settings_text("Schedule the next review")),
                    Item::new(
                        language.vocabulary_settings_text("Forgot"),
                        Action::Vocabulary(Command::Review(false)),
                    )
                    .detail(language.vocabulary_settings_text("Review again in 5 minutes")),
                    Item::new(
                        if language.uses_english_fallback() {
                            format!("{} reviews · {} consecutive", entry.reviews, entry.streak)
                        } else {
                            format!("{} lần ôn · {} lần liên tiếp", entry.reviews, entry.streak)
                        },
                        Action::Heading,
                    ),
                    Item::new(
                        if language.uses_english_fallback() {
                            format!("Added {}", date(entry.created_at))
                        } else {
                            format!("Đã thêm {}", date(entry.created_at))
                        },
                        Action::Heading,
                    )
                    .detail(if language.uses_english_fallback() {
                        format!(
                            "Reviewed {} · Scheduled {}",
                            date(entry.reviewed_at),
                            date(entry.due_at)
                        )
                    } else {
                        format!(
                            "Đã ôn {} · Đã lên lịch {}",
                            date(entry.reviewed_at),
                            date(entry.due_at)
                        )
                    }),
                ]);
                if self.vocabulary_view.undo.contains_key(word) {
                    items.push(Item::new(
                        language.vocabulary_settings_text("Undo last review"),
                        Action::Vocabulary(Command::Undo),
                    ));
                }
                items.push(Item::new(
                    language.vocabulary_settings_text("Remove word"),
                    Action::Vocabulary(Command::ConfirmRemove),
                ));
                items.push(Item::new(
                    language.vocabulary_settings_text("Reset this word's progress"),
                    Action::Vocabulary(Command::ConfirmResetWord),
                ));
                items
            }
            _ => vec![],
        }
    }

    pub(super) fn vocabulary_command(&mut self, command: Command) -> Result<()> {
        match command {
            Command::Open(word) => {
                self.vocabulary_view.word = Some(word);
                self.show(Screen::VocabularyWord);
            }
            Command::ToggleQuickDelete => {
                self.vocabulary_view.quick_delete = !self.vocabulary_view.quick_delete;
            }
            Command::QuickRemove(word) => {
                self.update_lookup_history(|h| {
                    h.vocabulary.retain(|w| w != &word);
                    h.review.words.remove(&word);
                })?;
                self.vocabulary_view.undo.remove(&word);
                self.notice = Some(format!(
                    "{} {word}",
                    self.controls
                        .interface_language
                        .vocabulary_settings_text("Removed:")
                ));
            }
            Command::SelectAllBooks => {
                self.update_lookup_history(|h| h.review.excluded_books.clear())?
            }
            Command::DeselectAllBooks => self.update_lookup_history(|h| {
                h.review.excluded_books = h.review.book_names();
            })?,
            Command::Copy => {
                let word = self
                    .vocabulary_view
                    .word
                    .clone()
                    .ok_or("Choose a word first")?;
                self.clipboard_text = Some(word);
                self.notice = Some(
                    self.controls
                        .interface_language
                        .vocabulary_settings_text("Word copied to clipboard.")
                        .to_owned(),
                );
            }
            Command::Context => {
                self.vocabulary_view.text_page = 0;
                self.show(Screen::VocabularyContext);
            }
            Command::ReviewListed(word, got) => {
                self.vocabulary_view.word = Some(word.clone());
                self.review_vocabulary_word(&word, got)?;
                // KOReader opens a forgotten word's definition to learn it again.
                if !got {
                    self.look_up(&word)?;
                }
            }
            Command::LookUpListed(word) => {
                self.vocabulary_view.word = Some(word.clone());
                self.look_up(&word)?;
            }
            Command::Review(got) => {
                let word = self
                    .vocabulary_view
                    .word
                    .clone()
                    .ok_or("Choose a vocabulary word first")?;
                self.review_vocabulary_word(&word, got)?;
            }
            Command::Undo => {
                let word = self
                    .vocabulary_view
                    .word
                    .clone()
                    .ok_or("Choose a vocabulary word first")?;
                let prior = self
                    .vocabulary_view
                    .undo
                    .get(&word)
                    .cloned()
                    .ok_or("No review to undo")?;
                self.update_lookup_history(|h| {
                    h.review.words.insert(word.clone(), prior);
                })?;
                self.vocabulary_view.undo.remove(&word);
            }
            Command::Reset => {
                let only = if self.vocabulary_view.reset_word {
                    self.vocabulary_view.word.clone()
                } else {
                    None
                };
                self.update_lookup_history(|h| {
                    for (word, entry) in &mut h.review.words {
                        if only.as_ref().is_some_and(|only| only != word) {
                            continue;
                        }
                        entry.reviews = 0;
                        entry.streak = 0;
                        entry.due_at = Some(now());
                        if only.is_some() {
                            entry.reviewed_at = entry.due_at;
                        }
                    }
                })?;
                if let Some(word) = &only {
                    self.vocabulary_view.undo.remove(word);
                } else {
                    self.vocabulary_view.undo.clear();
                }
                self.show(if only.is_some() {
                    Screen::VocabularyWord
                } else {
                    Screen::VocabularyOptions
                });
            }
            Command::Remove => {
                let word = self
                    .vocabulary_view
                    .word
                    .clone()
                    .ok_or("Choose a vocabulary word first")?;
                self.update_lookup_history(|h| {
                    h.vocabulary.retain(|w| w != &word);
                    h.review.words.remove(&word);
                })?;
                self.vocabulary_view.undo.remove(&word);
                if self.vocabulary_view.confirmation_origin.take() != Some(Screen::Definition) {
                    self.show(Screen::Vocabulary);
                }
            }
            Command::ClearAll => {
                self.update_lookup_history(|history| {
                    history.vocabulary.clear();
                    history.review.words.clear();
                    history.review.books.clear();
                    history.review.excluded_books.clear();
                })?;
                self.vocabulary_view.undo.clear();
                self.vocabulary_view.query.clear();
                self.vocabulary_view.word = None;
                self.vocabulary_view.confirmation_origin = None;
                self.show(Screen::VocabularyOptions);
            }
            Command::ConfirmReset
            | Command::ConfirmResetWord
            | Command::ConfirmRemove
            | Command::ConfirmClearAll => {
                self.vocabulary_view.reset_word = matches!(command, Command::ConfirmResetWord);
                self.vocabulary_view.confirm = Some(match command {
                    Command::ConfirmRemove => Confirmation::Remove,
                    Command::ConfirmClearAll => Confirmation::ClearAll,
                    _ => Confirmation::Reset,
                });
                self.vocabulary_view.confirmation_origin = Some(self.screen);
            }
            Command::ToggleAutomatic => {
                self.update_lookup_history(|h| h.review.automatic = !h.review.automatic)?
            }
            Command::ToggleContext => {
                self.update_lookup_history(|h| h.review.with_context = !h.review.with_context)?
            }
            Command::ToggleDue => {
                self.update_lookup_history(|h| h.review.due_only = !h.review.due_only)?
            }
            Command::ToggleBook(book) => self.update_lookup_history(|h| {
                if !h.review.excluded_books.remove(&book) {
                    h.review.excluded_books.insert(book);
                }
            })?,
            Command::AssignBook => {
                self.vocabulary_view.assigning_book = true;
                self.show(Screen::VocabularyBooks);
            }
            Command::ChooseBook(book) => self.assign_vocabulary_book(book)?,
            Command::NewBook => {
                self.editor = super::Editor::new(512);
                self.vocabulary_view.rename_book = Some(if self.vocabulary_view.assigning_book {
                    BookEdit::Assign
                } else {
                    BookEdit::Virtual
                });
                self.notice = None;
            }
            Command::ClearFilter => {
                self.vocabulary_view.query.clear();
                self.show(Screen::Vocabulary);
            }
            Command::Search => {
                self.vocabulary_view.page_jump = None;
                self.editor = super::Editor::new(128);
                self.editor.text = self.vocabulary_view.query.chars().collect();
                self.editor.caret = self.editor.text.len();
                self.show(Screen::VocabularySearch);
            }
            Command::BeginImport => self.begin_vocabulary_import()?,
            Command::PreviewImport => {
                let path = self.vocabulary_view.import.pending.as_ref().map_or_else(
                    || PathBuf::from(VOCABULARY_DATABASE),
                    |pending| pending.path.clone(),
                );
                self.preview_vocabulary_import(path)?;
            }
            Command::BrowseImportFiles => self.browse_vocabulary_import_files(PathBuf::new())?,
            Command::ImportFolder(path) => self.browse_vocabulary_import_files(path)?,
            Command::ImportFile(path) => self.preview_vocabulary_import(path)?,
            Command::ApplyImport => self.apply_vocabulary_import()?,
        }
        Ok(())
    }

    fn begin_vocabulary_import(&mut self) -> Result<()> {
        self.vocabulary_view.import = Import::default();
        self.show(Screen::VocabularyImport);
        Ok(())
    }

    fn preview_vocabulary_import(&mut self, path: PathBuf) -> Result<()> {
        if !path.as_os_str().is_empty() && path.extension().is_none() {
            return Err("Choose a SQLite database in Documents".into());
        }
        let bytes = primitive_app::with_storage(|| files::read(&self.library, &path))?;
        let records = vocabulary_sqlite::read(bytes.clone())?;
        let checksum: [u8; 32] = digest(&SHA256, &bytes)
            .as_ref()
            .try_into()
            .map_err(|_| "Could not verify the selected database")?;
        self.vocabulary_view.import.pending = Some(PendingImport {
            path,
            checksum,
            records,
        });
        self.show(Screen::VocabularyImport);
        self.notice = None;
        Ok(())
    }

    fn browse_vocabulary_import_files(&mut self, directory: PathBuf) -> Result<()> {
        let listing = primitive_app::with_storage(|| files::list(&self.library, &directory))?;
        self.vocabulary_view.import.picker = Some(ImportPicker { directory, listing });
        self.show(Screen::VocabularyImportFiles);
        Ok(())
    }

    fn apply_vocabulary_import(&mut self) -> Result<()> {
        let pending = self
            .vocabulary_view
            .import
            .pending
            .clone()
            .ok_or("Preview a KOReader vocabulary database first")?;
        let bytes = primitive_app::with_storage(|| files::read(&self.library, &pending.path))?;
        let checksum: [u8; 32] = digest(&SHA256, &bytes)
            .as_ref()
            .try_into()
            .map_err(|_| "Could not verify the selected database")?;
        if checksum != pending.checksum {
            return Err("The database changed. Preview it again before importing.".into());
        }

        let (added_words, added_books, skipped_words) = self.update_lookup_history(|history| {
            let existing_books = history.review.book_names();
            let added_books = pending
                .records
                .books
                .iter()
                .filter(|book| !existing_books.contains(*book))
                .count();
            history
                .review
                .books
                .extend(pending.records.books.iter().cloned());
            for book in &pending.records.excluded_books {
                if !existing_books.contains(book) {
                    history.review.excluded_books.insert(book.clone());
                }
            }

            let mut added = 0;
            let mut skipped = pending.records.source_duplicates;
            for (word, entry) in &pending.records.words {
                if history.review.words.contains_key(word)
                    || history.vocabulary.iter().any(|saved| saved == word)
                {
                    skipped += 1;
                    continue;
                }
                history.vocabulary.insert(0, word.clone());
                history.review.words.insert(word.clone(), entry.clone());
                added += 1;
            }
            (added, added_books, skipped)
        })?;
        self.vocabulary_view.import.pending = None;
        self.vocabulary_view.import.picker = None;
        self.show(Screen::VocabularyOptions);
        self.notice = Some(format!(
            "Imported {added_words} words and {added_books} titles · {skipped_words} duplicate words skipped"
        ));
        Ok(())
    }

    fn vocabulary_import_items(&self) -> Vec<Item> {
        let language = self.controls.interface_language;
        let Some(pending) = &self.vocabulary_view.import.pending else {
            return vec![
                Item::new(
                    language
                        .vocabulary_settings_text("Import a closed KOReader vocabulary database"),
                    Action::Heading,
                )
                .detail(language.vocabulary_settings_text(
                    "Copy vocabulary_builder.sqlite3 from KOReader settings to Documents first",
                )),
                Item::new(
                    language.vocabulary_settings_text("Preview database"),
                    Action::Vocabulary(Command::PreviewImport),
                )
                .detail(format!("Documents / {VOCABULARY_DATABASE}")),
                Item::new(
                    language.vocabulary_settings_text("Browse Documents"),
                    Action::Vocabulary(Command::BrowseImportFiles),
                ),
            ];
        };
        let existing_words = &self.lookup_history.review.words;
        let saved_words = &self.lookup_history.vocabulary;
        let new_words = pending
            .records
            .words
            .iter()
            .filter(|(word, _)| {
                !existing_words.contains_key(word) && !saved_words.iter().any(|saved| saved == word)
            })
            .count();
        let duplicates = pending.records.source_duplicates
            + pending
                .records
                .words
                .iter()
                .filter(|(word, _)| {
                    existing_words.contains_key(word)
                        || saved_words.iter().any(|saved| saved == word)
                })
                .count();
        vec![
            Item::new(
                language.vocabulary_settings_text("Database"),
                Action::Heading,
            )
            .detail(format!("Documents / {}", pending.path.display())),
            Item::new(
                language.vocabulary_settings_text("New words"),
                Action::Heading,
            )
            .detail(new_words.to_string()),
            Item::new(
                language.vocabulary_settings_text("Book titles"),
                Action::Heading,
            )
            .detail(pending.records.books.len().to_string()),
            Item::new(
                language.vocabulary_settings_text("Words to skip"),
                Action::Heading,
            )
            .detail(duplicates.to_string()),
            Item::new(
                language.vocabulary_settings_text("SQLite schema version"),
                Action::Heading,
            )
            .detail(pending.records.schema_version.to_string()),
            Item::new(
                language.vocabulary_settings_text("Import words and titles"),
                Action::Vocabulary(Command::ApplyImport),
            ),
            Item::new(
                language.vocabulary_settings_text("Preview another database"),
                Action::Vocabulary(Command::PreviewImport),
            ),
            Item::new(
                language.vocabulary_settings_text("Browse Documents"),
                Action::Vocabulary(Command::BrowseImportFiles),
            ),
        ]
    }

    fn vocabulary_import_file_items(&self) -> Vec<Item> {
        let language = self.controls.interface_language;
        let Some(picker) = &self.vocabulary_view.import.picker else {
            return vec![Item::new(
                language.vocabulary_settings_text("Browse Documents"),
                Action::Vocabulary(Command::BrowseImportFiles),
            )];
        };
        let mut items = Vec::new();
        if let Some(parent) = picker.directory.parent() {
            items.push(Item::new(
                language.vocabulary_settings_text("Up"),
                Action::Vocabulary(Command::ImportFolder(parent.to_path_buf())),
            ));
        }
        if picker.listing.entries.is_empty() {
            items.push(Item::new(
                language.vocabulary_settings_text("No SQLite databases in this folder"),
                Action::Heading,
            ));
        }
        items.extend(picker.listing.entries.iter().map(|entry| {
            let label = entry
                .path
                .file_name()
                .map(|name| crate::library::display_filename(&name.to_string_lossy()))
                .unwrap_or_default();
            let action = if entry.folder {
                Command::ImportFolder(entry.path.clone())
            } else {
                Command::ImportFile(entry.path.clone())
            };
            Item::new(label, Action::Vocabulary(action)).detail(if entry.folder {
                language.vocabulary_settings_text("Folder")
            } else {
                language.vocabulary_settings_text("SQLite database")
            })
        }));
        if picker.listing.truncated {
            items.push(Item::new(
                language.vocabulary_settings_text("Some entries are hidden by the folder limit"),
                Action::Heading,
            ));
        }
        items
    }

    fn assign_vocabulary_book(&mut self, title: String) -> Result<()> {
        let word = self
            .vocabulary_view
            .word
            .clone()
            .ok_or("Choose a vocabulary word first")?;
        if !self.lookup_history.review.words.contains_key(&word) {
            return Err("That vocabulary word is unavailable".into());
        }
        self.update_lookup_history(|history| {
            history.review.books.insert(title.clone());
            if let Some(entry) = history.review.words.get_mut(&word) {
                entry.book.clone_from(&title);
            }
        })?;
        if let Some(previous) = self.vocabulary_view.undo.get_mut(&word) {
            previous.book = title;
        }
        self.vocabulary_view.assigning_book = false;
        self.vocabulary_view.rename_book = None;
        self.notice = None;
        self.show(Screen::VocabularyWord);
        Ok(())
    }

    pub(super) fn vocabulary_entry(&self, word: &str) -> Entry {
        let mut entry = Entry::default();
        if let Some(active) = &self.active {
            entry.book = active.reading.probe.title.clone();
            if self.lookup_history.review.with_context {
                if let Some(selection) = &self.selection
                    && selection.text.to_lowercase().contains(&word.to_lowercase())
                {
                    if let Some((before, after)) = active.reading.probe.word_context(selection, 15)
                    {
                        entry.before = Some(before);
                        entry.after = Some(after);
                        entry.highlight = Some(selection.text.clone());
                    }
                }
            }
        } else if let Some(fixed) = &self.fixed {
            entry.book = fixed
                .reading
                .title()
                .unwrap_or_else(|| fixed.entry.title.clone());
            if self.lookup_history.review.with_context
                && let Some(selection) = &self.pdf_selection
                && selection
                    .text()
                    .to_lowercase()
                    .contains(&word.to_lowercase())
            {
                let (before, after) = selection.word_context(15);
                entry.before = Some(before);
                entry.after = Some(after);
                entry.highlight = Some(selection.text().to_owned());
            }
        }
        entry
    }

    /// The listed word under a row, its inline buttons (Forgot, Got it when
    /// due, then KOReader's "…" details button) and which one a tap hits.
    pub(super) fn vocabulary_row_buttons(&self, item: &Item, row: Rect) -> Vec<(Rect, Command)> {
        let Action::Vocabulary(Command::Open(word)) = &item.action else {
            return Vec::new();
        };
        let Some(entry) = self.lookup_history.review.words.get(word) else {
            return Vec::new();
        };
        let height = (row.h - 28).clamp(40, 64);
        let y = row.y + (row.h - height) / 2;
        let more = Rect::new(row.right() - 24 - 64, y, 64, height);
        let mut buttons = Vec::new();
        if entry.due_at.is_none_or(|due| due <= now()) {
            let width = 136;
            let got = Rect::new(more.x - 12 - width, y, width, height);
            let forgot = Rect::new(got.x - 12 - width, y, width, height);
            buttons.push((forgot, Command::ReviewListed(word.clone(), false)));
            buttons.push((got, Command::ReviewListed(word.clone(), true)));
        }
        buttons.push((more, Command::Open(word.clone())));
        buttons
    }

    /// KOReader's list row tap: a button runs its command, the rest of the
    /// row looks the word up.
    pub(super) fn vocabulary_row_tap(
        &self,
        item: &Item,
        row: Rect,
        x: f32,
        y: f32,
    ) -> Option<Action> {
        let Action::Vocabulary(Command::Open(word)) = &item.action else {
            return None;
        };
        let hit = self
            .vocabulary_row_buttons(item, row)
            .into_iter()
            .find(|(rect, _)| rect.contains(x, y))
            .map(|(_, command)| command)
            .unwrap_or_else(|| Command::LookUpListed(word.clone()));
        Some(Action::Vocabulary(hit))
    }

    pub(super) fn draw_vocabulary_row_buttons(
        &self,
        canvas: &mut Canvas,
        group: &Rows,
        items: &[Item],
    ) {
        let language = self.controls.interface_language;
        for (index, item) in items.iter().enumerate() {
            let Some(row) = group.row_rect(index) else {
                continue;
            };
            let buttons = self.vocabulary_row_buttons(item, row);
            if buttons.is_empty() {
                continue;
            }
            let first = buttons[0].0.x;
            canvas.fill(
                Rect::new(first - 8, row.y + 2, row.right() - first + 6, row.h - 4),
                PAPER,
            );
            for (rect, command) in buttons {
                let label = match command {
                    Command::ReviewListed(_, false) => language.vocabulary_settings_text("Forgot"),
                    Command::ReviewListed(_, true) => language.vocabulary_settings_text("Got it"),
                    _ => "…",
                };
                let pressed = canvas.control_pressed(rect, false);
                canvas.button(rect, label, pressed, false);
            }
        }
    }

    pub(super) fn review_vocabulary_word(&mut self, word: &str, got: bool) -> Result<()> {
        let previous = self
            .lookup_history
            .review
            .words
            .get(word)
            .cloned()
            .ok_or("That word was removed")?;
        self.update_lookup_history(|h| h.review.words.get_mut(word).unwrap().review(got, now()))?;
        self.vocabulary_view.undo.insert(word.to_owned(), previous);
        Ok(())
    }

    pub(super) fn draw_vocabulary_dialog(&self, canvas: &mut Canvas) {
        let language = self.controls.interface_language;
        if let Some(editor) = &self.vocabulary_view.rename_book {
            let layout = self.navigation_layout();
            canvas.fill(Rect::new(0, 0, layout.width, layout.height), PAPER);
            layout.header(
                canvas,
                match editor {
                    BookEdit::Rename(_) => {
                        language.vocabulary_settings_text("Change vocabulary book title")
                    }
                    BookEdit::Assign => language.vocabulary_settings_text("Move word to book"),
                    BookEdit::Virtual => language.vocabulary_settings_text("Add virtual book"),
                },
            );
            canvas.single_line_field(
                layout.body(super::LIST_Y, 130),
                &self.editor,
                language.vocabulary_settings_text("Book title"),
                false,
            );
            if let Some(notice) = &self.notice {
                canvas.text(layout.body(super::LIST_Y + 140, 70), notice, CAPTION);
            }
            canvas.keyboard(
                self.editor.layer,
                language.vocabulary_settings_text("Save"),
                None,
            );
            return;
        }
        if let Some((word, _)) = &self.vocabulary_view.repeated {
            let Some(entry) = self.lookup_history.review.words.get(word) else {
                return;
            };
            canvas.popup(EXISTS);
            canvas.text(
                Rect::new(140, 550, 984, 90),
                language.vocabulary_settings_text("Word already saved"),
                BODY.bold(),
            );
            canvas.text(
                Rect::new(140, 650, 984, 250),
                &if language.uses_english_fallback() {
                    format!(
                        "{word}\n{}\n{} · {} consecutive reviews",
                        source(entry, language),
                        due(entry, language),
                        entry.streak
                    )
                } else {
                    format!(
                        "{word}\n{}\n{} · {} lần ôn liên tiếp",
                        source(entry, language),
                        due(entry, language),
                        entry.streak
                    )
                },
                BODY.lines(4),
            );
            canvas.text(
                Rect::new(140, 930, 984, 100),
                language.vocabulary_settings_text(
                    "Keep reviewing, or replace its source and context with this lookup.",
                ),
                CAPTION.lines(2),
            );
            for (rect, label) in EXIST_CHOICES
                .into_iter()
                .zip(["Got it", "Forgot", "Replace"])
            {
                canvas.button(rect, language.vocabulary_settings_text(label), false, false);
            }
            canvas.button(
                EXIST_CANCEL,
                language.vocabulary_settings_text("Cancel"),
                false,
                false,
            );
            return;
        }
        let Some(confirmation) = self.vocabulary_view.confirm else {
            return;
        };
        canvas.popup(DIALOG);
        canvas.text(
            Rect::new(210, 650, 840, 86),
            language.vocabulary_settings_text(match confirmation {
                Confirmation::Reset => "Reset review progress?",
                Confirmation::Remove => "Remove this word?",
                Confirmation::ClearAll => "Clear all vocabulary?",
            }),
            BODY.bold(),
        );
        let detail = match confirmation {
            Confirmation::Reset if self.vocabulary_view.reset_word => {
                "The word and reading context are kept. This word becomes due now."
            }
            Confirmation::Reset => {
                "Words and reading context are kept. Every word becomes due now."
            }
            Confirmation::Remove => {
                "This removes the word, its context and its review history. You can save the word again."
            }
            Confirmation::ClearAll => {
                "All saved words, reading context and review schedules will be removed. Review settings will stay."
            }
        };
        canvas.text(
            Rect::new(210, 760, 840, 160),
            language.vocabulary_settings_text(detail),
            BODY.lines(3),
        );
        canvas.button(
            CANCEL,
            language.vocabulary_settings_text("Cancel"),
            false,
            false,
        );
        canvas.button(
            CONFIRM,
            language.vocabulary_settings_text(match confirmation {
                Confirmation::Reset => "Reset",
                Confirmation::Remove => "Remove",
                Confirmation::ClearAll => "Clear all",
            }),
            true,
            false,
        );
    }

    pub(super) fn vocabulary_dialog_input(&mut self, input: Input) -> Option<Change> {
        if let Some(editor) = self.vocabulary_view.rename_book.clone() {
            if matches!(input, Input::Sleep | Input::Wake) {
                return None;
            }
            let layout = self.navigation_layout();
            if input == Input::PageBack
                || matches!(input, Input::Tap(x, y) if layout.back().contains(x, y))
            {
                self.vocabulary_view.rename_book = None;
                self.notice = None;
                return Some(Change::Partial);
            }
            let Input::Tap(x, y) = input else {
                return Some(Change::None);
            };
            let Some(key) = keyboard_key(
                &layout.keyboard(),
                &self.editor,
                self.controls
                    .interface_language
                    .vocabulary_settings_text("Save"),
                x,
                y,
            ) else {
                return Some(Change::None);
            };
            if self.editor.press(key) != Press::Go {
                self.notice = None;
                return Some(Change::Partial);
            }
            let title = self.editor.string().trim().to_owned();
            if title.is_empty() || title.len() > 512 || title.chars().any(char::is_control) {
                self.notice = Some("Enter a nonempty title of at most 512 bytes".into());
                return Some(Change::Partial);
            }
            let original = match editor {
                BookEdit::Rename(original) => original,
                BookEdit::Assign => {
                    if self.lookup_history.review.book_names().contains(&title) {
                        self.notice = Some("That vocabulary book title is already in use".into());
                        return Some(Change::Partial);
                    }
                    return Some(match self.assign_vocabulary_book(title) {
                        Ok(()) => Change::Partial,
                        Err(error) => self.report(error),
                    });
                }
                BookEdit::Virtual => {
                    if self.lookup_history.review.book_names().contains(&title) {
                        self.notice = Some("That vocabulary book title is already in use".into());
                        return Some(Change::Partial);
                    }
                    if let Err(error) = self.update_lookup_history(|history| {
                        history.review.books.insert(title);
                    }) {
                        return Some(self.report(error));
                    }
                    self.vocabulary_view.rename_book = None;
                    self.vocabulary_view.assigning_book = false;
                    self.notice = None;
                    return Some(Change::Partial);
                }
            };
            if title != original && self.lookup_history.review.book_names().contains(&title) {
                self.notice = Some("That vocabulary book title is already in use".into());
                return Some(Change::Partial);
            }
            if title != original {
                if let Err(error) = self.update_lookup_history(|history| {
                    for entry in history.review.words.values_mut() {
                        if entry.book == original {
                            entry.book.clone_from(&title);
                        }
                    }
                    if history.review.excluded_books.remove(&original) {
                        history.review.excluded_books.insert(title.clone());
                    }
                    if history.review.books.remove(&original) {
                        history.review.books.insert(title.clone());
                    }
                }) {
                    return Some(self.report(error));
                }
                // Undo snapshots belong to the same saved words and must not
                // silently resurrect a renamed source title on the next undo.
                for entry in self.vocabulary_view.undo.values_mut() {
                    if entry.book == original {
                        entry.book.clone_from(&title);
                    }
                }
            }
            self.vocabulary_view.rename_book = None;
            self.notice = None;
            return Some(Change::Partial);
        }
        if self.screen == Screen::VocabularyBooks && self.vocabulary_view.assigning_book {
            let back = self.navigation_layout().back();
            if input == Input::PageBack || matches!(input, Input::Tap(x, y) if back.contains(x, y))
            {
                self.vocabulary_view.assigning_book = false;
                self.show(Screen::VocabularyWord);
                return Some(Change::Partial);
            }
        }
        if self.screen == Screen::VocabularyBooks
            && !self.vocabulary_view.assigning_book
            && let Input::LongTap(x, y) = input
        {
            let (count, mut items) = self.list_window();
            let geometry = self.list_geometry();
            let Some(index) = geometry.item_at(self.list_page, count, x, y) else {
                return Some(Change::None);
            };
            let Action::Vocabulary(Command::ToggleBook(book)) =
                items.swap_remove(index % geometry.rows).action
            else {
                return Some(Change::None);
            };
            self.editor = super::Editor::new(512);
            self.editor.text = book.chars().collect();
            self.editor.caret = self.editor.text.len();
            self.vocabulary_view.rename_book = Some(BookEdit::Rename(book));
            self.notice = None;
            return Some(Change::Partial);
        }
        if let Some((word, entry)) = self.vocabulary_view.repeated.clone() {
            match input {
                Input::Sleep | Input::Wake => return None,
                Input::PageBack => self.vocabulary_view.repeated = None,
                Input::Tap(x, y) if EXIST_CANCEL.contains(x, y) || !EXISTS.contains(x, y) => {
                    self.vocabulary_view.repeated = None
                }
                Input::Tap(x, y) => {
                    let Some(choice) = EXIST_CHOICES.iter().position(|r| r.contains(x, y)) else {
                        return Some(Change::None);
                    };
                    let result = if choice < 2 {
                        self.review_vocabulary_word(&word, choice == 0)
                    } else {
                        self.update_lookup_history(|h| h.review.remember(&word, entry, now()))
                    };
                    return Some(match result {
                        Ok(()) => {
                            if choice == 2 {
                                self.vocabulary_view.undo.remove(&word);
                            }
                            self.vocabulary_view.repeated = None;
                            Change::Partial
                        }
                        Err(error) => self.report(error),
                    });
                }
                _ => return Some(Change::None),
            }
            return Some(Change::Partial);
        }
        let confirmation = self.vocabulary_view.confirm?;
        match input {
            Input::Sleep | Input::Wake => return None,
            Input::PageBack => self.vocabulary_view.confirm = None,
            Input::Tap(x, y) if CONFIRM.contains(x, y) => {
                self.vocabulary_view.confirm = None;
                return Some(
                    match self.vocabulary_command(match confirmation {
                        Confirmation::Reset => Command::Reset,
                        Confirmation::Remove => Command::Remove,
                        Confirmation::ClearAll => Command::ClearAll,
                    }) {
                        Ok(()) => Change::Partial,
                        Err(error) => self.report(error),
                    },
                );
            }
            Input::Tap(x, y) if CANCEL.contains(x, y) || !DIALOG.contains(x, y) => {
                self.vocabulary_view.confirm = None
            }
            _ => return Some(Change::None),
        }
        Some(Change::Partial)
    }

    pub(super) fn draw_vocabulary_context(&self, canvas: &mut Canvas) {
        let Some(word) = &self.vocabulary_view.word else {
            return;
        };
        let Some(entry) = self.lookup_history.review.words.get(word) else {
            return;
        };
        let language = self.controls.interface_language;
        canvas.text(
            Rect::new(40, 154, 1184, 90),
            source(entry, language),
            CAPTION.center().lines(2),
        );
        let text = format!(
            "{}\n\n[{}]\n\n{}",
            entry.before.as_deref().unwrap_or(""),
            entry.highlight.as_deref().unwrap_or(word),
            entry.after.as_deref().unwrap_or("")
        );
        let bounds = Rect::new(60, 270, 1144, 1080);
        let style = BODY.lines(22).break_long_words();
        let pages = canvas.text_pages(bounds, &text, style);
        self.vocabulary_view.text_pages.set(pages.len());
        let page = self
            .vocabulary_view
            .text_page
            .min(pages.len().saturating_sub(1));
        if let Some(range) = pages.get(page) {
            canvas.text(bounds, &text[range.clone()], style);
        }
        if page > 0 {
            canvas.button(
                super::PREV,
                language.vocabulary_settings_text("Previous"),
                false,
                false,
            );
        }
        if page + 1 < pages.len() {
            canvas.button(
                super::NEXT,
                language.vocabulary_settings_text("Next"),
                false,
                false,
            );
        }
        canvas.text(
            Rect::new(450, 1480, 364, 60),
            &if language.uses_english_fallback() {
                format!("{} of {}", page + 1, pages.len())
            } else {
                format!("{} trên {}", page + 1, pages.len())
            },
            CAPTION.center(),
        );
    }

    pub(super) fn vocabulary_context_input(&mut self, input: Input) -> Change {
        if matches!(input, Input::Tap(x,y) if primitive_ui::back_button(primitive_app::WIDTH as i32).contains(x,y))
        {
            self.show(Screen::VocabularyWord);
            return Change::Partial;
        }
        let direction = match input {
            Input::PageForward => 1,
            Input::PageBack => -1,
            Input::Tap(x, y) if super::PREV.contains(x, y) => -1,
            Input::Tap(x, y) if super::NEXT.contains(x, y) => 1,
            Input::Swipe { dx, dy, .. } => {
                if (if dy.abs() > dx.abs() { dy } else { dx }) < 0.0 {
                    1
                } else {
                    -1
                }
            }
            _ => return Change::None,
        };
        if let Some(page) = self.vocabulary_view.text_page.checked_add_signed(direction)
            && page < self.vocabulary_view.text_pages.get()
        {
            self.vocabulary_view.text_page = page;
            return Change::Partial;
        }
        Change::None
    }
}

const DIALOG: Rect = Rect::new(160, 590, 944, 510);
const CANCEL: Rect = Rect::new(210, 950, 380, 110);
const CONFIRM: Rect = Rect::new(674, 950, 380, 110);
const EXISTS: Rect = Rect::new(90, 490, 1084, 850);
const EXIST_CHOICES: [Rect; 3] = [
    Rect::new(140, 1060, 310, 110),
    Rect::new(477, 1060, 310, 110),
    Rect::new(814, 1060, 310, 110),
];
const EXIST_CANCEL: Rect = Rect::new(470, 1200, 324, 100);

fn on_off(value: bool) -> &'static str {
    if value { "On" } else { "Off" }
}
fn source(entry: &Entry, language: InterfaceLanguage) -> &str {
    if entry.book.is_empty() {
        language.vocabulary_settings_text("Dictionary lookup")
    } else {
        &entry.book
    }
}
fn date(seconds: Option<u64>) -> String {
    let Some(local) = seconds
        .and_then(|value| i64::try_from(value).ok())
        .and_then(crate::mark_time::local_parts)
        .filter(|time| (0..=9999).contains(&time.year))
    else {
        return "Unknown".into();
    };
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}",
        local.year, local.month, local.day, local.hour, local.minute
    )
}
fn due(entry: &Entry, language: InterfaceLanguage) -> String {
    let remaining = entry.due_at.unwrap_or(0).saturating_sub(now());
    // KOReader shows how long an overdue word has waited.
    let overdue = entry.due_at.map_or(0, |due| now().saturating_sub(due));
    if remaining == 0 && overdue >= 60 {
        let (count, unit_en, unit_vi) = match overdue {
            0..3600 => (overdue / 60, "min", "phút"),
            3600..86_400 => (overdue / 3600, "h", "giờ"),
            _ if overdue < 2 * 86_400 => (1, "day", "ngày"),
            _ => (overdue / 86_400, "days", "ngày"),
        };
        if language.uses_english_fallback() {
            format!("Due {count} {unit_en} ago")
        } else {
            format!("Đến hạn {count} {unit_vi} trước")
        }
    } else if remaining == 0 {
        language.vocabulary_settings_text("Due now").into()
    } else if remaining < 3600 {
        let count = remaining.div_ceil(60);
        if language.uses_english_fallback() {
            format!("Due in {count} min")
        } else {
            format!("Đến hạn sau {count} phút")
        }
    } else if remaining < 86_400 {
        let count = remaining.div_ceil(3600);
        if language.uses_english_fallback() {
            format!("Due in {count} h")
        } else {
            format!("Đến hạn sau {count} giờ")
        }
    } else {
        let count = remaining.div_ceil(86_400);
        if language.uses_english_fallback() {
            format!("Due in {count} days")
        } else {
            format!("Đến hạn sau {count} ngày")
        }
    }
}

#[cfg(test)]
mod tests;
