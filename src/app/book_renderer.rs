//! Choose the reflow layout provider for one book.

use super::Reader;
use crate::library::ReflowEngineChoice;

impl Reader {
    pub(super) fn cycle_book_renderer(&mut self) -> crate::Result<()> {
        let (id, entry, available) = {
            let book = self.book_details.as_ref().ok_or("Choose a book first")?;
            (
                book.id,
                book.entry.clone(),
                book.metadata
                    .as_ref()
                    .is_some_and(|metadata| metadata.supports_alternate_reflow_engine),
            )
        };
        if !available {
            return Err("This book does not support alternate reflow engines".into());
        }
        let state = self.library.track(&entry, id);
        let current = state.preferences.reflow_engine_choice.unwrap_or_default();
        let next = current.next();
        state.preferences.reflow_engine_choice = Some(next);
        self.mark_book_changed();
        self.notice = Some(if self.open_book_id() == Some(id) {
            format!(
                "Open with {}. Close and reopen this book to use it.",
                next.label()
            )
        } else {
            format!(
                "Open with {}. It will be used when you open this book.",
                next.label()
            )
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{Screen, tests::Fixture};
    use std::path::Path;

    #[test]
    fn reflow_engine_choice_is_available_before_a_book_is_first_opened() {
        let fixture = Fixture::new();
        let path = fixture.root.join("First read.md");
        std::fs::write(&path, "# First chapter\n\nA first reading.\n").unwrap();
        let mut reader = fixture.app();
        let entry = reader.library.resolve(Path::new("First read.md")).unwrap();
        let id = reader.library.identify(&entry).unwrap();
        reader.organize_book(entry, Screen::Library).unwrap();

        let row = reader
            .items_for(Screen::BookDetails)
            .into_iter()
            .find(|item| item.title == "Open with")
            .expect("a reflow format can choose its provider before opening");
        assert_eq!(
            row.detail.as_deref(),
            Some("Auto (Parley) · applies next time you open this book")
        );
        assert!(reader.library.state(id).is_none());

        reader.cycle_book_renderer().unwrap();
        assert_eq!(
            reader.notice.as_deref(),
            Some("Open with Parley. It will be used when you open this book.")
        );
        reader.cycle_book_renderer().unwrap();
        assert!(reader.library.state(id).unwrap().position.is_none());
        assert_eq!(
            reader
                .library
                .state(id)
                .unwrap()
                .preferences
                .reflow_engine_choice,
            Some(ReflowEngineChoice::Blitz)
        );
        reader.save_library().unwrap();
        let reopened = Reader::open(&fixture.root, &fixture.state, reader.fonts.clone()).unwrap();
        let state = reopened.library.state(id).unwrap();
        assert_eq!(
            state.preferences.reflow_engine_choice,
            Some(ReflowEngineChoice::Blitz)
        );
        assert!(state.position.is_none());
    }

    #[test]
    fn reflow_engine_choice_is_visible_cycles_per_book_and_survives_reopen() {
        let fixture = Fixture::new();
        let mut reader = fixture.app();
        reader.open_path(&fixture.book).unwrap();
        let active = reader.active.as_ref().unwrap();
        let (entry, id) = (active.entry.clone(), active.id);
        reader.organize_book(entry, Screen::BookTools).unwrap();

        let items = reader.items_for(Screen::BookDetails);
        assert!(items.iter().any(|item| item.title == "Open with"));
        assert_eq!(
            reader
                .library
                .state(id)
                .unwrap()
                .preferences
                .reflow_engine_choice,
            None
        );

        reader.cycle_book_renderer().unwrap();
        reader.cycle_book_renderer().unwrap();
        assert_eq!(
            reader
                .library
                .state(id)
                .unwrap()
                .preferences
                .reflow_engine_choice,
            Some(ReflowEngineChoice::Blitz)
        );
        reader.save_library().unwrap();

        let reopened = Reader::open(&fixture.root, &fixture.state, reader.fonts.clone()).unwrap();
        assert_eq!(
            reopened
                .library
                .state(id)
                .unwrap()
                .preferences
                .reflow_engine_choice,
            Some(ReflowEngineChoice::Blitz)
        );
    }
}
