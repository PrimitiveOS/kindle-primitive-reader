//! Book metadata settings and the list of fingerprint-based reading records.
use super::*;
use crate::library::live_metadata::{HashBook, Location};

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Page {
    Settings,
    About,
    Hashed,
}

impl Page {
    pub(super) fn title(self) -> &'static str {
        match self {
            Self::Settings => "Book metadata location",
            Self::About => "About book metadata",
            Self::Hashed => "Fingerprint metadata",
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Command {
    Open,
    Select(Location),
    ListHashed,
    OpenHashed(u64),
    /// KOReader's "Move book metadata": scan this folder and its subfolders.
    ScanMisplaced,
    MoveMisplaced,
}

#[derive(Default)]
pub(super) struct State {
    origin: Option<Screen>,
    hashed: Vec<HashBook>,
    /// The folder the settings were opened from, and the books the last scan found there.
    folder: PathBuf,
    misplaced: Vec<u64>,
}

fn location_detail(location: Location) -> &'static str {
    match location {
        Location::BookFolder => "Move the sidecar with the book",
        Location::Profile => "Store by path in Reader’s data folder",
        Location::Hash => "Keep reading data when you move or rename a book",
    }
}

impl Reader {
    pub(super) fn live_metadata_item(&self) -> Item {
        Item::new(
            "Book metadata location",
            Action::LiveMetadata(Command::Open),
        )
        .detail(self.library.live_metadata_location().label())
    }

    pub(super) fn live_metadata_items(&self, page: Page) -> Vec<Item> {
        let selected = self.library.live_metadata_location();
        match page {
            Page::Settings => {
                let mut rows = vec![Item::new(
                    "About book metadata location",
                    Action::Show(Screen::LiveMetadata(Page::About)),
                )];
                rows.extend(Location::ALL.into_iter().map(|location| {
                    let row = Item::new(
                        location.label(),
                        Action::LiveMetadata(Command::Select(location)),
                    );
                    row.detail(if location == selected {
                        "Selected"
                    } else {
                        location_detail(location)
                    })
                }));
                rows.push(
                    if !self.live_metadata.hashed.is_empty() || selected == Location::Hash {
                        let count = self.live_metadata.hashed.len();
                        Item::new(
                            "Books with fingerprint metadata",
                            Action::LiveMetadata(Command::ListHashed),
                        )
                        .detail(if count == 1 {
                            "1 book".to_owned()
                        } else {
                            format!("{count} books")
                        })
                    } else {
                        Item::new("No books with fingerprint metadata", Action::Heading)
                    },
                );
                rows.push(
                    Item::new(
                        "Move book metadata",
                        Action::LiveMetadata(Command::ScanMisplaced),
                    )
                    .detail(
                        if self.live_metadata.folder.as_os_str().is_empty() {
                            "Scan all of Documents".to_owned()
                        } else {
                            format!(
                                "Scan {} and its subfolders",
                                self.live_metadata.folder.display()
                            )
                        },
                    ),
                );
                rows
            }
            Page::About => {
                let mut rows = vec![
                    Item::new("Reading data", Action::Heading)
                        .detail("Position, reading settings, bookmarks, highlights and notes"),
                ];
                rows.extend(Location::ALL.into_iter().map(|location| {
                    Item::new(location.label(), Action::Heading).detail(location_detail(location))
                }));
                rows.push(
                    Item::new("Changing location", Action::Heading)
                        .detail("Reader moves each sidecar when it next saves the book"),
                );
                rows
            }
            Page::Hashed => {
                if self.live_metadata.hashed.is_empty() {
                    return vec![Item::new(
                        "No books with fingerprint metadata",
                        Action::Heading,
                    )];
                }
                self.live_metadata
                    .hashed
                    .iter()
                    .map(|book| {
                        let path = book.path.to_string_lossy();
                        let detail = book.author.as_ref().map_or_else(
                            || path.to_string(),
                            |author| format!("{author} · {path}"),
                        );
                        Item::new(
                            &book.title,
                            Action::LiveMetadata(Command::OpenHashed(book.id)),
                        )
                        .detail(detail)
                    })
                    .collect()
            }
        }
    }

    pub(super) fn live_metadata_command(&mut self, command: Command) -> Result<()> {
        match command {
            Command::Open => {
                self.live_metadata.origin = Some(self.screen);
                // From the file browser, Move book metadata scans the folder shown there.
                self.live_metadata.folder = if self.screen == Screen::Library {
                    self.browser.directory().to_owned()
                } else {
                    PathBuf::new()
                };
                self.live_metadata.hashed =
                    with_storage(|| self.library.hashed_metadata_books()).unwrap_or_default();
                self.show(Screen::LiveMetadata(Page::Settings));
            }
            Command::Select(location) => {
                with_storage(|| self.library.set_live_metadata_location(location))?;
                if let Some(id) = self.open_book_id() {
                    self.library.request_live_metadata(id);
                    self.dirty = true;
                    self.save_library()?;
                }
                self.live_metadata.hashed =
                    with_storage(|| self.library.hashed_metadata_books()).unwrap_or_default();
            }
            Command::ListHashed => {
                self.live_metadata.hashed = with_storage(|| self.library.hashed_metadata_books())?;
                self.show(Screen::LiveMetadata(Page::Hashed));
            }
            Command::OpenHashed(id) => {
                let book = with_storage(|| self.library.locate_hashed_metadata_book(id))?;
                self.open_book(book)?;
            }
            Command::ScanMisplaced => {
                let misplaced = with_storage(|| {
                    Ok(self
                        .library
                        .misplaced_live_metadata(&self.live_metadata.folder))
                })?;
                let count = misplaced.len();
                self.live_metadata.misplaced = misplaced;
                if count == 0 {
                    self.notice =
                        Some("No books with metadata not in your preferred location found.".into());
                } else {
                    let found = if count == 1 {
                        "1 book with metadata not in your preferred location found.".to_owned()
                    } else {
                        format!("{count} books with metadata not in your preferred location found.")
                    };
                    self.ask_confirmation(
                        "Move book metadata",
                        format!("{found} Move book metadata to your preferred location?"),
                        "Move",
                        Action::LiveMetadata(Command::MoveMisplaced),
                    );
                }
            }
            Command::MoveMisplaced => {
                let books = std::mem::take(&mut self.live_metadata.misplaced);
                for id in &books {
                    self.library.request_live_metadata(*id);
                }
                self.dirty = true;
                self.save_library()?;
                if let Some(warning) = self.library.take_live_metadata_warning() {
                    return Err(warning.into());
                }
                self.notice = Some(if books.len() == 1 {
                    "Moved the metadata of 1 book".to_owned()
                } else {
                    format!("Moved the metadata of {} books", books.len())
                });
            }
        }
        Ok(())
    }

    pub(super) fn back_from_live_metadata(&mut self, page: Page) {
        let next = if page == Page::Settings {
            self.live_metadata
                .origin
                .take()
                .unwrap_or(Screen::ReadingControls)
        } else {
            Screen::LiveMetadata(Page::Settings)
        };
        self.show(next);
    }
}
