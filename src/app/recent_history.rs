//! KOReader's History list details (`filemanagerhistory.lua`): the last-read
//! date and collection star on each row, Remove from history, and the filter
//! by reading status or collection.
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
}

pub(super) enum Command {
    ChooseFilter,
    SetFilter(Filter),
    Remove(u64),
}

/// KOReader shows the date the book was last read as each row's right text.
fn last_read_label(seconds: Option<i64>) -> Option<String> {
    let local = crate::mark_time::local_parts(seconds?)?;
    (0..=9999)
        .contains(&local.year)
        .then(|| format!("{:04}-{:02}-{:02}", local.year, local.month, local.day))
}

impl Reader {
    fn recent_matches(&self, book: &BookState) -> bool {
        match &self.recent_filter {
            Filter::All => true,
            Filter::Status(status) => book.status() == *status,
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
        }
    }

    /// One History row: the book, its last-read date and a ☆ when it is in a
    /// collection, as KOReader marks it.
    fn recent_book_item(&self, book: &BookState) -> Item {
        let mut item = tracked_book_item(book);
        let in_collection = self
            .library
            .collections()
            .iter()
            .any(|collection| collection.contains(book.id));
        let mut parts = Vec::new();
        if in_collection {
            parts.push("☆".to_owned());
        }
        if let Some(date) = last_read_label(book.last_read_at) {
            parts.push(date);
        }
        if !parts.is_empty() {
            let detail = item.detail.take().unwrap_or_default();
            item.detail = Some(format!("{} · {detail}", parts.join(" ")));
        }
        item
    }

    pub(super) fn recent_items(&self, items: &mut Vec<Item>, query: &str) {
        items.extend(
            self.library
                .recently_read()
                .filter(|book| super::book_matches(book, query) && self.recent_matches(book))
                .map(|book| self.recent_book_item(book)),
        );
        self.book_list_search_items(items, BookList::Recent);
        items.push(
            Item::new(
                self.controls
                    .interface_language
                    .recent_history_text("Filter"),
                Action::RecentHistory(Command::ChooseFilter),
            )
            .detail(self.recent_filter_label()),
        );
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
        let mut items = vec![choice(
            language.recent_history_text("All books").into(),
            Filter::All,
        )];
        items.extend(
            ReadingStatus::ALL
                .into_iter()
                .map(|status| choice(language.text(status.label()).into(), Filter::Status(status))),
        );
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
        }
        Ok(())
    }

    /// Book details' "Remove from history" row, for a book in Recently read.
    pub(super) fn recent_history_row(&self, id: u64) -> Option<Item> {
        if self.open_book_id() == Some(id)
            || !self.library.recently_read().any(|book| book.id == id)
        {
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
