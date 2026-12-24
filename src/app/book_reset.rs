//! KOReader's per-book Reset (`filemanagerutil.genResetSettingsButton`): forget
//! the book's settings and reading data, its custom cover, or its custom
//! metadata, each chosen separately.
use super::{Action, Item, Reader, Screen};
use crate::Result;
use crate::library::ResetParts;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Part {
    Settings,
    Cover,
    Metadata,
}

impl Part {
    const ALL: [Self; 3] = [Self::Settings, Self::Cover, Self::Metadata];

    fn label(self) -> &'static str {
        match self {
            Self::Settings => "Settings, progress, bookmarks, highlights, notes",
            Self::Cover => "Custom cover image",
            Self::Metadata => "Custom book metadata",
        }
    }

    fn get(self, parts: ResetParts) -> bool {
        match self {
            Self::Settings => parts.settings,
            Self::Cover => parts.cover,
            Self::Metadata => parts.metadata,
        }
    }

    fn flip(self, parts: &mut ResetParts) {
        match self {
            Self::Settings => parts.settings = !parts.settings,
            Self::Cover => parts.cover = !parts.cover,
            Self::Metadata => parts.metadata = !parts.metadata,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Command {
    Open,
    Toggle(Part),
    Confirm,
}

impl Reader {
    /// What the book in Book details has saved, as KOReader enables each box.
    pub(super) fn book_reset_available(&self) -> Option<ResetParts> {
        let book = self.book_details.as_ref()?;
        let state = self.library.state(book.id)?;
        let parts = ResetParts {
            settings: true,
            cover: state.custom_cover_path.is_some(),
            metadata: state.imported_document_properties != Default::default(),
        };
        Some(parts)
    }

    pub(super) fn book_reset_checked(&self, part: Part) -> bool {
        part.get(self.book_reset)
    }

    pub(super) fn book_reset_items(&self) -> Vec<Item> {
        let language = self.controls.interface_language;
        let Some(available) = self.book_reset_available() else {
            return Vec::new();
        };
        let mut items = vec![
            Item::new(
                language.book_reset_text("Information will be permanently lost."),
                Action::Heading,
            )
            .detail(
                self.book_details
                    .as_ref()
                    .map(|book| book.entry.path.to_string_lossy().into_owned())
                    .unwrap_or_default(),
            ),
        ];
        items.extend(Part::ALL.into_iter().map(|part| {
            let label = language.book_reset_text(part.label());
            if part.get(available) {
                Item::new(label, Action::BookReset(Command::Toggle(part)))
            } else {
                Item::new(label, Action::Heading).detail(language.book_reset_text("Nothing saved"))
            }
        }));
        items.push(Item::new(
            language.book_reset_text("Reset"),
            Action::BookReset(Command::Confirm),
        ));
        items
    }

    pub(super) fn book_reset_command(&mut self, command: Command) -> Result<()> {
        match command {
            Command::Open => {
                let book = self.book_details.as_ref().ok_or("Choose a book first")?;
                if self.open_book_id() == Some(book.id) {
                    return Err("Close the book before resetting it".into());
                }
                self.book_reset = self
                    .book_reset_available()
                    .ok_or("This book has no saved information")?;
                self.show(Screen::BookReset);
            }
            Command::Toggle(part) => part.flip(&mut self.book_reset),
            Command::Confirm => {
                let parts = self.book_reset;
                if parts == ResetParts::default() {
                    return Err("Choose what to reset".into());
                }
                let book = self.book_details.as_ref().ok_or("Choose a book first")?;
                if self.open_book_id() == Some(book.id) {
                    return Err("Close the book before resetting it".into());
                }
                let (entry, id) = (book.entry.clone(), book.id);
                if parts.cover {
                    self.clear_book_cover()?;
                }
                self.library.reset_book(&entry, id, parts)?;
                if parts.metadata
                    && let Some(details) = &mut self.book_details
                    && let Some(refreshed) = self
                        .library
                        .entries()
                        .iter()
                        .find(|candidate| candidate.path == entry.path)
                {
                    details.entry.title.clone_from(&refreshed.title);
                    details.entry.author.clone_from(&refreshed.author);
                }
                self.book_reset = ResetParts::default();
                self.mark_dirty();
                self.show(Screen::BookDetails);
                self.notice = Some(
                    self.controls
                        .interface_language
                        .book_reset_text("Book reset")
                        .into(),
                );
            }
        }
        Ok(())
    }
}
