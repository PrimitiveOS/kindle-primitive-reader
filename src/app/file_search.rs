//! KOReader's file search options (`filemanagerfilesearcher.lua`): the
//! current folder or all of Documents, subfolders, case, book metadata,
//! `*` and `?` wildcards, and the last search.
use std::path::Path;

use super::{Action, Item, Reader, Screen};
use crate::Result;
use crate::library::{LibraryBook, fold_search};

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Options {
    /// Search only the folder shown in Documents (KOReader's "Current
    /// folder"); otherwise all of Documents (its "Home folder").
    pub(super) current_folder: bool,
    pub(super) subfolders: bool,
    pub(super) case_sensitive: bool,
    /// Also match titles and authors, not only file names and folders.
    pub(super) metadata: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            current_folder: false,
            subfolders: true,
            case_sensitive: false,
            metadata: true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Command {
    Open,
    CurrentFolder,
    Subfolders,
    CaseSensitive,
    Metadata,
    LastResults,
}

/// KOReader turns `*` into "any run" and `?` into "one character", and finds
/// the pattern anywhere in the name.
fn wildcard_find(text: &[char], pattern: &[char]) -> bool {
    fn prefix(text: &[char], pattern: &[char]) -> bool {
        match pattern.split_first() {
            None => true,
            Some(('*', rest)) => (0..=text.len()).any(|skip| prefix(&text[skip..], rest)),
            Some(('?', rest)) => !text.is_empty() && prefix(&text[1..], rest),
            Some((c, rest)) => text.first() == Some(c) && prefix(&text[1..], rest),
        }
    }
    (0..=text.len()).any(|start| prefix(&text[start..], pattern))
}

impl Options {
    fn in_scope(self, book: &LibraryBook, folder: &Path) -> bool {
        if !self.current_folder {
            return true;
        }
        let parent = book.path.parent().unwrap_or(Path::new(""));
        parent == folder || self.subfolders && book.path.starts_with(folder)
    }

    pub(super) fn matches(self, book: &LibraryBook, query: &str, folder: &Path) -> bool {
        if !self.in_scope(book, folder) {
            return false;
        }
        if query == "*" {
            return true;
        }
        let mut text = book.path.to_string_lossy().into_owned();
        if self.metadata {
            text = format!(
                "{}\n{}\n{text}",
                book.title,
                book.author.as_deref().unwrap_or_default()
            );
        }
        let (text, query) = if self.case_sensitive {
            (text, query.to_owned())
        } else {
            (fold_search(&text), fold_search(query))
        };
        if query.contains(['*', '?']) {
            let text: Vec<char> = text.chars().collect();
            let pattern: Vec<char> = query.chars().collect();
            return text
                .split(|c| *c == '\n')
                .any(|line| wildcard_find(line, &pattern));
        }
        query.split_whitespace().all(|word| text.contains(word))
    }
}

impl Reader {
    /// KOReader keeps the last search string for "Last file search results"
    /// and the next search dialog.
    pub(super) fn remember_library_query(&mut self, query: &str) {
        if !query.is_empty() {
            self.last_library_query = query.to_owned();
        }
    }

    pub(super) fn file_search_matches(&self, book: &LibraryBook) -> bool {
        self.file_search
            .matches(book, &self.library_query, self.browser.directory())
    }

    pub(super) fn file_search_checked(&self, command: Command) -> Option<bool> {
        let options = self.file_search;
        Some(match command {
            Command::CurrentFolder => options.current_folder,
            Command::Subfolders => options.subfolders,
            Command::CaseSensitive => options.case_sensitive,
            Command::Metadata => options.metadata,
            Command::Open | Command::LastResults => return None,
        })
    }

    pub(super) fn file_search_items(&self) -> Vec<Item> {
        let language = self.controls.interface_language;
        let row = |title: &str, command| {
            Item::new(
                language.file_search_text(title),
                Action::FileSearch(command),
            )
        };
        let mut items = vec![
            row("Search current folder only", Command::CurrentFolder)
                .detail(super::book_archive::folder_title(self.browser.directory())),
        ];
        if self.file_search.current_folder {
            items.push(row("Include subfolders", Command::Subfolders));
        }
        items.extend([
            row("Case sensitive", Command::CaseSensitive),
            row("Also search in book metadata", Command::Metadata),
        ]);
        items.push(
            Item::new(language.file_search_text("Wildcards"), Action::Heading).detail(
                language.file_search_text("? one character, * any characters, * alone shows all"),
            ),
        );
        if !self.last_library_query.is_empty() {
            items.push(
                row("Last file search results", Command::LastResults)
                    .detail(&self.last_library_query),
            );
        }
        items
    }

    pub(super) fn file_search_command(&mut self, command: Command) -> Result<()> {
        let options = &mut self.file_search;
        match command {
            Command::Open => self.show(Screen::FileSearchOptions),
            Command::CurrentFolder => options.current_folder = !options.current_folder,
            Command::Subfolders => options.subfolders = !options.subfolders,
            Command::CaseSensitive => options.case_sensitive = !options.case_sensitive,
            Command::Metadata => options.metadata = !options.metadata,
            Command::LastResults => {
                if self.last_library_query.is_empty() {
                    return Err("No earlier file search".into());
                }
                self.library_query = self.last_library_query.clone();
                self.browser.first_page();
                self.show(Screen::Library);
            }
        }
        Ok(())
    }

    /// The menu row next to "Find a document" that opens the options.
    pub(super) fn file_search_options_item(&self) -> Item {
        let language = self.controls.interface_language;
        Item::new(
            language.file_search_text("Search options"),
            Action::FileSearch(Command::Open),
        )
        .detail(if self.file_search.current_folder {
            language.file_search_text("Current folder")
        } else {
            language.file_search_text("All of Documents")
        })
    }
}
