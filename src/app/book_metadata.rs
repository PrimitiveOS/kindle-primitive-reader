//! Edit descriptive, per-book metadata without touching the publication.
use super::{Action, Change, Reader, Rect, Screen};
use crate::{koreader_sidecar::SidecarDocumentProperties, library::LibraryBook};
use primitive_app::App;
use primitive_ui::{Canvas, Input, TextStyle, editor::Multiline, keyboard_key};

const MAX_FIELD_BYTES: usize = 16 * 1024;
const COLUMNS: usize = 40;
const LINE_HEIGHT: i32 = 48;
const CANCEL: Rect = Rect::new(40, 342, 566, 100);
const SAVE_FIELD: Rect = Rect::new(658, 342, 566, 100);
const LABEL: Rect = Rect::new(40, 466, 1184, 54);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Field {
    Title,
    Authors,
    Series,
    SeriesIndex,
    Language,
    Keywords,
    Description,
}

impl Field {
    pub(super) const ALL: [(Self, &'static str); 7] = [
        (Self::Title, "Title"),
        (Self::Authors, "Authors"),
        (Self::Series, "Series"),
        (Self::SeriesIndex, "Series index"),
        (Self::Language, "Language"),
        (Self::Keywords, "Keywords"),
        (Self::Description, "Description"),
    ];

    pub(super) fn title(self) -> &'static str {
        match self {
            Self::Title => "Edit title",
            Self::Authors => "Edit authors",
            Self::Series => "Edit series",
            Self::SeriesIndex => "Edit series index",
            Self::Language => "Edit language",
            Self::Keywords => "Edit keywords",
            Self::Description => "Edit description",
        }
    }

    fn label(self) -> &'static str {
        Self::ALL
            .iter()
            .find_map(|(field, label)| (*field == self).then_some(*label))
            .unwrap_or("Book information")
    }

    fn value(self, properties: &SidecarDocumentProperties) -> Option<&str> {
        match self {
            Self::Title => properties.title.as_deref(),
            Self::Authors => properties.authors.as_deref(),
            Self::Series => properties.series.as_deref(),
            Self::SeriesIndex => properties.series_index.as_deref(),
            Self::Language => properties.language.as_deref(),
            Self::Keywords => properties.keywords.as_deref(),
            Self::Description => properties.description.as_deref(),
        }
    }

    fn set(self, properties: &mut SidecarDocumentProperties, value: Option<String>) {
        match self {
            Self::Title => properties.title = value,
            Self::Authors => properties.authors = value,
            Self::Series => properties.series = value,
            Self::SeriesIndex => properties.series_index = value,
            Self::Language => properties.language = value,
            Self::Keywords => properties.keywords = value,
            Self::Description => properties.description = value,
        }
    }
}

pub(super) struct Draft {
    book: u64,
    entry: LibraryBook,
    properties: SidecarDocumentProperties,
    editor: Option<Multiline>,
}

impl Draft {
    fn new(book: u64, entry: LibraryBook, properties: SidecarDocumentProperties) -> Self {
        Self {
            book,
            entry,
            properties,
            editor: None,
        }
    }

    fn open_field(&mut self, field: Field, keyboard_y: i32) {
        let text = field.value(&self.properties).unwrap_or("");
        let mut editor = Multiline::new(text, MAX_FIELD_BYTES);
        editor.editor.caret = editor.editor.text.len();
        editor.show_caret(COLUMNS, editor_rows(keyboard_y));
        self.editor = Some(editor);
    }

    fn store_field(&mut self, field: Field) {
        if let Some(editor) = self.editor.take() {
            let value = editor.editor.string();
            let value = (!value.trim().is_empty()).then(|| value.trim().to_owned());
            field.set(&mut self.properties, value);
        }
    }
}

fn editor_area(width: i32, keyboard_y: i32) -> Rect {
    Rect::new(
        40,
        LABEL.bottom() + 18,
        width - 80,
        (keyboard_y - LABEL.bottom() - 42).max(LINE_HEIGHT),
    )
}

fn editor_rows(keyboard_y: i32) -> usize {
    ((keyboard_y - LABEL.bottom() - 42) / LINE_HEIGHT).max(1) as usize
}

fn summary(value: Option<&str>) -> String {
    let Some(value) = value.filter(|value| !value.trim().is_empty()) else {
        return "Not set".to_owned();
    };
    let mut result: String = value.chars().take(100).collect();
    if value.chars().count() > 100 {
        result.push('…');
    }
    result
}

impl Reader {
    pub(super) fn open_book_metadata(&mut self) -> crate::Result<()> {
        let details = self.book_details.as_ref().ok_or("Choose a book first")?;
        let properties = self
            .library
            .state(details.id)
            .map(|state| state.imported_document_properties.clone())
            .unwrap_or_default();
        self.book_metadata_draft = Some(Draft::new(details.id, details.entry.clone(), properties));
        self.show(Screen::BookMetadataEdit);
        Ok(())
    }

    pub(super) fn open_book_metadata_field(&mut self, field: Field) -> crate::Result<()> {
        let keyboard_y = self.navigation_layout().keyboard().keyboard_area().y;
        let draft = self
            .book_metadata_draft
            .as_mut()
            .ok_or("Open book information first")?;
        draft.open_field(field, keyboard_y);
        self.show(Screen::BookMetadataFieldEdit(field));
        Ok(())
    }

    pub(super) fn book_metadata_items(&self) -> Vec<super::Item> {
        let properties = self
            .book_metadata_draft
            .as_ref()
            .map(|draft| &draft.properties);
        let mut items: Vec<_> = Field::ALL
            .into_iter()
            .map(|(field, label)| {
                let value = properties.map(|properties| field.value(properties));
                super::Item::new(label, Action::EditBookMetadataField(field))
                    .detail(summary(value.flatten()))
            })
            .collect();
        items.push(
            super::Item::new("Save book information", Action::SaveBookMetadata)
                .detail("Save these details alongside the book without changing the original file"),
        );
        items
    }

    pub(super) fn draw_book_metadata(&self, canvas: &mut Canvas) {
        let Screen::BookMetadataFieldEdit(field) = self.screen else {
            return;
        };
        let Some(draft) = &self.book_metadata_draft else {
            return;
        };
        let Some(editor) = draft.editor.as_ref() else {
            return;
        };
        let layout = self.navigation_layout();
        let keyboard = layout.keyboard();
        let keyboard_y = keyboard.keyboard_area().y;
        canvas.fill(Rect::new(0, 0, layout.width, layout.height), 255);
        canvas.popup(Rect::new(24, 24, layout.width - 48, keyboard_y - 36));
        layout.header_action(canvas, field.title(), "Back");
        canvas.text(
            layout.chrome_horizontal(LABEL),
            field.label(),
            if layout.chrome_is_rtl() {
                TextStyle::new(34).bold().right()
            } else {
                TextStyle::new(34).bold()
            },
        );
        let area = layout.chrome_horizontal(editor_area(layout.width, keyboard_y));
        canvas.panel(area.inset(-6), 8, 1, 255);
        editor.draw(canvas, area, COLUMNS, LINE_HEIGHT, 28);
        canvas.button(layout.chrome_horizontal(CANCEL), "Cancel", false, false);
        canvas.button(
            layout.chrome_horizontal(SAVE_FIELD),
            "Save field",
            true,
            false,
        );
        canvas.keyboard(
            editor.editor.layer,
            self.controls.interface_language.bookmark_text("New line"),
            None,
        );
    }

    pub(super) fn book_metadata_input(&mut self, input: Input) -> Option<Change> {
        let Screen::BookMetadataFieldEdit(field) = self.screen else {
            return None;
        };
        if matches!(input, Input::Sleep | Input::Wake) {
            return None;
        }
        let layout = self.navigation_layout();
        let keyboard = layout.keyboard();
        let keyboard_y = keyboard.keyboard_area().y;
        let area = layout.chrome_horizontal(editor_area(layout.width, keyboard_y));
        let rows = (area.h / LINE_HEIGHT).max(1) as usize;
        if let Input::Tap(x, y) = input {
            if layout.back().contains(x, y) || layout.chrome_horizontal(CANCEL).contains(x, y) {
                if let Some(draft) = &mut self.book_metadata_draft {
                    draft.editor = None;
                }
                self.show(Screen::BookMetadataEdit);
                return Some(Change::Partial);
            }
            if layout.chrome_horizontal(SAVE_FIELD).contains(x, y) {
                if let Some(draft) = &mut self.book_metadata_draft {
                    draft.store_field(field);
                }
                self.show(Screen::BookMetadataEdit);
                return Some(Change::Partial);
            }
        }
        let draft = self.book_metadata_draft.as_mut()?;
        let editor = draft.editor.as_mut()?;
        match input {
            Input::PageForward => editor.page(1, COLUMNS, rows),
            Input::PageBack => editor.page(-1, COLUMNS, rows),
            Input::Swipe { dy, .. } if dy.abs() > 60. => {
                editor.page(if dy < 0. { 1 } else { -1 }, COLUMNS, rows)
            }
            Input::Tap(x, y) => {
                if area.contains(x, y) {
                    editor.place(
                        ((y - area.y as f32) / LINE_HEIGHT as f32) as usize,
                        ((x - area.x as f32) / 18.) as usize,
                        COLUMNS,
                    );
                } else if let Some(key) = keyboard_key(
                    &keyboard,
                    &editor.editor,
                    self.controls.interface_language.bookmark_text("New line"),
                    x,
                    y,
                ) {
                    editor.press(key);
                    editor.show_caret(COLUMNS, rows);
                } else {
                    return Some(Change::None);
                }
            }
            _ => return Some(Change::None),
        }
        Some(Change::Partial)
    }

    pub(super) fn save_book_metadata(&mut self) -> crate::Result<()> {
        let Some(draft) = self.book_metadata_draft.take() else {
            return Err("Open book information first".into());
        };
        if draft.editor.is_some() {
            self.book_metadata_draft = Some(draft);
            return Err("Save or cancel the open metadata field first".into());
        }
        if !draft.properties.is_valid() {
            self.book_metadata_draft = Some(draft);
            return Err("Check the field lengths and enter a numeric series index".into());
        }
        self.library.track(&draft.entry, draft.book);
        if let Err(error) = self
            .library
            .set_document_properties(draft.book, draft.properties.clone())
        {
            self.book_metadata_draft = Some(draft);
            return Err(error.into());
        }
        self.bookmark_browser.update_imported_description(
            &self.library,
            draft.book,
            draft.properties.description.as_deref(),
        );
        let refreshed = self
            .library
            .entries()
            .iter()
            .find(|entry| entry.path == draft.entry.path)
            .cloned();
        if let (Some(details), Some(entry)) = (&mut self.book_details, refreshed)
            && details.id == draft.book
        {
            details.entry.title = entry.title;
            details.entry.author = entry.author;
        }
        self.mark_dirty();
        self.show(Screen::BookDetails);
        Ok(())
    }
}
