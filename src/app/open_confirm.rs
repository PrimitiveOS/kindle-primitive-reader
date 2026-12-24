//! KOReader's "Ask to open files" (`filemanagerutil.lua`): an "Open this
//! file?" question before a tapped book opens from a list.
use primitive_app::Change;
use primitive_ui::{Canvas, Input, Rect, Sheet, SheetAction};

use super::{Reader, Screen};
use crate::Result;
use crate::library::LibraryBook;

impl Reader {
    /// Open a book tapped in a list, asking first when the setting is on.
    pub(super) fn open_from_list(&mut self, entry: LibraryBook) -> Result<()> {
        if self.controls.ask_to_open && matches!(self.screen, Screen::Library | Screen::BookList) {
            self.pending_open = Some(entry);
            self.notice = None;
            return Ok(());
        }
        self.open_book(entry)
    }

    fn open_confirmation_sheet(&self) -> Option<Sheet<'_>> {
        let entry = self.pending_open.as_ref()?;
        let (width, height) = self.reading_viewport().dimensions();
        let name = entry
            .path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or(&entry.title);
        let language = self.controls.interface_language;
        Some(Sheet::centered(
            Rect::new(0, 0, width as i32, height as i32),
            language.library_view_text("Open this file?"),
            name,
            language.library_view_text("Open"),
        ))
    }

    pub(super) fn draw_open_confirmation(&self, canvas: &mut Canvas) {
        if let Some(sheet) = self.open_confirmation_sheet() {
            sheet.draw(canvas, None);
        }
    }

    pub(super) fn open_confirmation_press(&self, input: Input) -> Option<Option<(f32, f32)>> {
        let sheet = self.open_confirmation_sheet()?;
        Some(match input {
            Input::Tap(x, y) if sheet.hit(x, y).is_some() => Some((x, y)),
            _ => None,
        })
    }

    pub(super) fn open_confirmation_input(&mut self, input: Input) -> Option<Change> {
        let sheet = self.open_confirmation_sheet()?;
        let action = match input {
            Input::PageBack => Some(SheetAction::Cancel),
            Input::Tap(x, y) => sheet.hit(x, y),
            Input::Sleep => {
                self.pending_open = None;
                return None;
            }
            _ => None,
        };
        let action = action?;
        let entry = self.pending_open.take()?;
        Some(match action {
            SheetAction::Cancel => Change::Partial,
            SheetAction::Confirm => match self.open_book(entry) {
                Ok(()) => self.applied_change(),
                Err(error) => self.report(error),
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::app::tests::Fixture;
    use crate::app::{Action, Screen};
    use primitive_app::App;
    use primitive_ui::{Input, Sheet, SheetAction};

    #[test]
    fn opening_a_file_can_ask_first_like_koreader() {
        let fixture = Fixture::new();
        let mut app = fixture.app();
        let entry = app.library.resolve(&fixture.book).unwrap();
        app.controls.ask_to_open = true;
        app.show(Screen::Library);
        app.activate(Action::Open(entry.clone())).unwrap();
        assert!(app.open_book_id().is_none());
        assert!(app.pending_open.is_some());
        assert_eq!(app.input(Input::PageBack), primitive_app::Change::Partial);
        assert!(app.pending_open.is_none() && app.open_book_id().is_none());
        app.activate(Action::Open(entry)).unwrap();
        let (width, height) = app.reading_viewport().dimensions();
        let sheet = Sheet::centered(
            primitive_ui::Rect::new(0, 0, width as i32, height as i32),
            "",
            "",
            "",
        );
        let confirm = sheet.button(SheetAction::Confirm);
        app.input(Input::Tap(
            (confirm.x + confirm.w / 2) as f32,
            (confirm.y + confirm.h / 2) as f32,
        ));
        assert!(app.open_book_id().is_some());
    }
}
