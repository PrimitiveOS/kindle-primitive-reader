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
            current_folder: true,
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
    // Treat the implicit leading wildcard as our first retry point. Once an
    // explicit star matches, extending it subsumes all earlier retry points.
    // Avoid exploring exponentially many splits on every keystroke.
    let (mut index, mut token) = (0, 0);
    let (mut retry, mut start) = (0, 0);
    while index < text.len() && token < pattern.len() {
        match pattern[token] {
            '*' => {
                token += 1;
                retry = token;
                start = index;
            }
            ch if ch == '?' || ch == text[index] => {
                token += 1;
                index += 1;
            }
            _ => {
                start += 1;
                index = start;
                token = retry;
            }
        }
    }
    pattern[token..].iter().all(|&ch| ch == '*')
}

impl Options {
    fn in_scope(self, book: &LibraryBook, folder: &Path) -> bool {
        if !self.current_folder {
            return true;
        }
        let parent = book.path.parent().unwrap_or(Path::new(""));
        parent == folder || self.subfolders && book.path.starts_with(folder)
    }

    /// Compile the query once per pass over Documents, including live previews.
    pub(super) fn matcher(self, query: &str, folder: &Path) -> impl Fn(&LibraryBook) -> bool {
        let query = if self.case_sensitive {
            query.to_owned()
        } else {
            fold_search(query)
        };
        let wildcard = query
            .contains(['*', '?'])
            .then(|| query.chars().collect::<Vec<_>>());
        move |book| {
            if !self.in_scope(book, folder) {
                return false;
            }
            if query == "*" {
                return true;
            }
            let path = book.path.to_string_lossy();
            let mut text = if self.metadata {
                format!(
                    "{}\n{}\n{path}",
                    book.title,
                    book.author.as_deref().unwrap_or_default()
                )
            } else {
                path.into_owned()
            };
            if !self.case_sensitive {
                text = fold_search(&text);
            }
            if let Some(pattern) = &wildcard {
                let text: Vec<char> = text.chars().collect();
                return text
                    .split(|c| *c == '\n')
                    .any(|line| wildcard_find(line, pattern));
            }
            query.split_whitespace().all(|word| text.contains(word))
        }
    }

    #[cfg(test)]
    fn matches(self, book: &LibraryBook, query: &str, folder: &Path) -> bool {
        self.matcher(query, folder)(book)
    }
}

impl Reader {
    /// Keep the last committed search available from Search options.
    pub(super) fn remember_library_query(&mut self, query: &str) {
        if !query.is_empty() {
            self.last_library_query = query.to_owned();
        }
    }

    pub(super) fn file_search_results<'a>(
        &'a self,
        query: &'a str,
    ) -> impl Iterator<Item = &'a LibraryBook> {
        let matches = self.file_search.matcher(query, self.browser.directory());
        self.library
            .entries()
            .iter()
            .filter(move |book| matches(book))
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
        items.push(Item::new(
            language.library_view_text("View"),
            Action::Show(Screen::LibraryLayout),
        ));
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
        if !self.library_query.is_empty()
            && !matches!(command, Command::Open | Command::LastResults)
        {
            // A narrower scope may not have the page of the previous results.
            self.browser.first_page();
        }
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
}
