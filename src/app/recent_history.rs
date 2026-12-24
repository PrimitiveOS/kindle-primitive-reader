//! KOReader's History list details (`filemanagerhistory.lua`, `readhistory.lua`): the last-read date and time and
//! collection star on each row, Remove from history, the filter by reading status or collection, and books whose
//! files are gone, dimmed, with "Clear history of deleted files" and the auto-remove switch.
use super::{Action, BookList, Item, Reader, Screen, tracked_book_item};
use crate::Result;
use crate::library::{BookState, ReadingStatus};

#[cfg(test)]
mod tests;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) enum Filter {
    #[default]
    All,
    Status(ReadingStatus),
    Collection(String),
    /// KOReader's "deleted" status: books whose files are gone.
    Deleted,
}

pub(super) enum Command {
    ChooseFilter,
    SetFilter(Filter),
    Remove(u64),
    ConfirmClearDeleted,
    ClearDeleted,
    /// Hold on Open last document (false) or Open previous document (true): ask first, naming the file.
    AskOpenLast(bool),
}

/// KOReader shows when the book was last read as each row's right text: date and time
/// (`datetime.secondsToDateTime`), or `yy-mm-dd` with "Shorten date/time".
fn last_read_label(seconds: Option<i64>, short: bool, twelve_hour_clock: bool) -> Option<String> {
    let local = crate::mark_time::local_parts(seconds?)?;
    if !(0..=9999).contains(&local.year) {
        return None;
    }
    if short {
        return Some(format!(
            "{:02}-{:02}-{:02}",
            local.year % 100,
            local.month,
            local.day
        ));
    }
    let time = if twelve_hour_clock {
        let period = if local.hour < 12 { "AM" } else { "PM" };
        format!(
            "{}:{:02} {period}",
            (local.hour + 11) % 12 + 1,
            local.minute
        )
    } else {
        format!("{:02}:{:02}", local.hour, local.minute)
    };
    Some(format!(
        "{:04}-{:02}-{:02} {time}",
        local.year, local.month, local.day
    ))
}

fn file_name(book: &BookState) -> String {
    book.path.file_name().map_or_else(
        || book.title.clone(),
        |name| name.to_string_lossy().into_owned(),
    )
}

fn count_label(language: super::interface_language::InterfaceLanguage, count: usize) -> String {
    if count == 1 {
        language.recent_history_text("1 book").to_owned()
    } else {
        language
            .recent_history_text("{count} books")
            .replace("{count}", &count.to_string())
    }
}

impl Reader {
    fn recent_matches(&self, book: &BookState, missing: bool) -> bool {
        match &self.recent_filter {
            Filter::All => true,
            Filter::Deleted => missing,
            Filter::Status(status) => !missing && book.status() == *status,
            Filter::Collection(name) => self
                .library
                .collection(name)
                .is_some_and(|collection| collection.contains(book.id)),
        }
    }

    fn recent_filter_label(&self) -> String {
        let language = self.controls.interface_language;
        match &self.recent_filter {
            Filter::All => language.recent_history_text("All books").into(),
            Filter::Status(status) => language.text(status.label()).into(),
            Filter::Collection(name) => name.clone(),
            Filter::Deleted => language.recent_history_text("Deleted").into(),
        }
    }

    /// History rows with whether each book's file is gone. With auto-remove on, gone books are not listed.
    fn history_books(&self) -> Vec<(&BookState, bool)> {
        self.library
            .history()
            .map(|book| (book, self.library.history_file_missing(book)))
            .filter(|(_, missing)| !(*missing && self.controls.history_autoremove_deleted))
            .collect()
    }

    /// One History row: the book, its last-read date and a ☆ when it is in a
    /// collection, as KOReader marks it.
    fn recent_book_item(&self, book: &BookState, missing: bool) -> Item {
        let mut item = tracked_book_item(book);
        if missing {
            item = item.dimmed();
        }
        let in_collection = !self.controls.hide_collection_mark
            && self
                .library
                .collections()
                .iter()
                .any(|collection| collection.contains(book.id));
        let mut parts = Vec::new();
        if missing {
            parts.push(
                self.controls
                    .interface_language
                    .recent_history_text("Deleted")
                    .to_owned(),
            );
        }
        if in_collection {
            parts.push("☆".to_owned());
        }
        if let Some(date) = last_read_label(
            book.last_read_at,
            self.controls.history_short_dates,
            self.controls.twelve_hour_clock,
        ) {
            parts.push(date);
        }
        if !parts.is_empty() {
            let detail = item.detail.take().unwrap_or_default();
            item.detail = Some(format!("{} · {detail}", parts.join(" ")));
        }
        item
    }

    pub(super) fn recent_items(&self, items: &mut Vec<Item>, query: &str) {
        let books = self.history_books();
        items.extend(
            books
                .iter()
                .filter(|(book, missing)| {
                    super::book_matches(book, query) && self.recent_matches(book, *missing)
                })
                .map(|(book, missing)| self.recent_book_item(book, *missing)),
        );
        self.book_list_search_items(items, BookList::Recent);
        let language = self.controls.interface_language;
        items.push(
            Item::new(
                language.recent_history_text("Filter"),
                Action::RecentHistory(Command::ChooseFilter),
            )
            .detail(self.recent_filter_label()),
        );
        let deleted = books.iter().filter(|(_, missing)| *missing).count();
        if deleted > 0 {
            items.push(
                Item::new(
                    language.recent_history_text("Clear history of deleted files"),
                    Action::RecentHistory(Command::ConfirmClearDeleted),
                )
                .detail(count_label(language, deleted)),
            );
        }
        let controls = self.controls;
        items.push(
            Item::new(
                self.controls
                    .interface_language
                    .recent_history_text("Freeze finished books"),
                Action::SetReadingControls(crate::reading_controls::ReadingControls {
                    freeze_finished_history: !controls.freeze_finished_history,
                    ..controls
                }),
            )
            .detail(
                self.controls
                    .interface_language
                    .recent_history_text("Reopening a finished book keeps its place and date"),
            ),
        );
        items.push(Item::new(
            language.recent_history_text("Shorten date/time"),
            Action::SetReadingControls(crate::reading_controls::ReadingControls {
                history_short_dates: !controls.history_short_dates,
                ..controls
            }),
        ));
        items.push(
            Item::new(
                language.recent_history_text("Auto-remove deleted items from history"),
                Action::SetReadingControls(crate::reading_controls::ReadingControls {
                    history_autoremove_deleted: !controls.history_autoremove_deleted,
                    ..controls
                }),
            )
            .detail(language.recent_history_text("Books whose files are gone leave History")),
        );
        items.push(Item::new(
            language.recent_history_text("Show file name in Last and Previous"),
            Action::SetReadingControls(crate::reading_controls::ReadingControls {
                last_file_names: !controls.last_file_names,
                ..controls
            }),
        ));
    }

    /// The book "Open previous document" opens: the most recent other book still in Documents.
    fn previous_history_book(&self) -> Option<&BookState> {
        let current = self.open_book_id();
        self.library
            .recently_read()
            .filter(|book| Some(book.id) != current)
            .find(|book| !self.library.history_file_missing(book))
    }

    /// KOReader's "Previous: %1" with "Show filename in Open last/previous menu items".
    pub(super) fn previous_document_title(&self) -> String {
        let language = self.controls.interface_language;
        match self.previous_history_book() {
            Some(book) if self.controls.last_file_names => language
                .recent_history_text("Previous: {file}")
                .replace("{file}", &file_name(book)),
            // The menu translates its own titles.
            _ => "Open previous document".to_owned(),
        }
    }

    /// KOReader's "Last: %1" for the library's Continue reading row.
    pub(super) fn last_document_title(&self, book: &BookState) -> String {
        let language = self.controls.interface_language;
        if self.controls.last_file_names {
            language
                .recent_history_text("Last: {file}")
                .replace("{file}", &file_name(book))
        } else {
            language.library_view_text("Continue reading").to_owned()
        }
    }

    pub(super) fn recent_filter_items(&self) -> Vec<Item> {
        let language = self.controls.interface_language;
        let choice = |label: String, filter: Filter| {
            let selected = filter == self.recent_filter;
            let item = Item::new(label, Action::RecentHistory(Command::SetFilter(filter)));
            if selected {
                item.detail(language.recent_history_text("Selected"))
            } else {
                item
            }
        };
        // KOReader's filter buttons carry their counts: "Finished (3)".
        let books = self.history_books();
        let count = |filter: &Filter| {
            books
                .iter()
                .filter(|(book, missing)| match filter {
                    Filter::All => true,
                    Filter::Deleted => *missing,
                    Filter::Status(status) => !missing && book.status() == *status,
                    Filter::Collection(_) => false,
                })
                .count()
        };
        let counted = |label: &str, filter: Filter| {
            let label = format!("{label} ({})", count(&filter));
            choice(label, filter)
        };
        let mut items = vec![counted(
            language.recent_history_text("All books"),
            Filter::All,
        )];
        items.extend(
            ReadingStatus::ALL
                .into_iter()
                .map(|status| counted(language.text(status.label()), Filter::Status(status))),
        );
        items.push(counted(
            language.recent_history_text("Deleted"),
            Filter::Deleted,
        ));
        items.extend(self.library.collections().iter().map(|collection| {
            choice(
                collection.name.clone(),
                Filter::Collection(collection.name.clone()),
            )
        }));
        items
    }

    pub(super) fn recent_command(&mut self, command: Command) -> Result<()> {
        match command {
            Command::ChooseFilter => self.show(Screen::RecentFilter),
            Command::SetFilter(filter) => {
                self.recent_filter = filter;
                self.book_list = Some(BookList::Recent);
                self.show(Screen::BookList);
            }
            Command::Remove(id) => {
                if self.open_book_id() == Some(id) {
                    return Err("Close the book before removing it from history".into());
                }
                self.library
                    .state_mut(id)
                    .ok_or("This book has no reading history")?
                    .history_hidden = true;
                self.mark_dirty();
                self.notice = Some(
                    self.controls
                        .interface_language
                        .recent_history_text("Removed from history")
                        .into(),
                );
            }
            Command::ConfirmClearDeleted => {
                let language = self.controls.interface_language;
                self.ask_confirmation(
                    "Clear history of deleted files?",
                    language
                        .recent_history_text("Their reading data is kept.")
                        .to_owned(),
                    "Clear",
                    Action::RecentHistory(Command::ClearDeleted),
                );
            }
            Command::AskOpenLast(previous) => {
                let language = self.controls.interface_language;
                let book = if previous {
                    self.previous_history_book()
                } else {
                    self.library.recently_read().next()
                }
                .ok_or("No previous document in the library")?;
                let path = book.path.to_string_lossy().into_owned();
                let (title, question, action) = if previous {
                    (
                        "Open previous document",
                        "Would you like to open the previous document: {file}?",
                        Action::OpenPreviousDocument,
                    )
                } else {
                    (
                        "Open last document",
                        "Would you like to open the last document: {file}?",
                        Action::Continue,
                    )
                };
                let body = language
                    .recent_history_text(question)
                    .replace("{file}", &path);
                self.ask_confirmation(title, body, "OK", action);
            }
            Command::ClearDeleted => {
                let cleared = self.library.clear_missing_history();
                if cleared > 0 {
                    self.mark_dirty();
                }
                if self.recent_filter == Filter::Deleted {
                    self.recent_filter = Filter::All;
                }
                self.notice = Some(
                    self.controls
                        .interface_language
                        .recent_history_text("Removed from history")
                        .into(),
                );
            }
        }
        Ok(())
    }

    /// With auto-remove on, KOReader clears gone books from History when it loads it.
    pub(super) fn autoremove_deleted_history(&mut self) {
        if self.controls.history_autoremove_deleted && self.library.clear_missing_history() > 0 {
            self.mark_dirty();
        }
    }

    /// Book details' "Remove from history" row, for a book in Recently read.
    pub(super) fn recent_history_row(&self, id: u64) -> Option<Item> {
        if self.open_book_id() == Some(id) || !self.library.history().any(|book| book.id == id) {
            return None;
        }
        Some(Item::new(
            self.controls
                .interface_language
                .recent_history_text("Remove from history"),
            Action::RecentHistory(Command::Remove(id)),
        ))
    }
}
