//! KOReader's collection tools (`filemanagercollection.lua`): sorting inside a
//! collection, arranging its books and the collection list by hand, bulk
//! remove, copy and move, adding a folder's books, and connected folders.
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use primitive_app::with_storage;

use super::book_archive::FolderPicker;
use super::{Action, BookList, Item, Reader, Screen};
use crate::Result;
use crate::library::CollectionSort;

#[cfg(test)]
mod tests;

/// The file types a connected folder can be limited to.
const FOLDER_TYPES: [&str; 8] = ["epub", "pdf", "djvu", "cbz", "fb2", "mobi", "azw3", "txt"];

/// Books checked in one folder pass, to keep a large folder responsive.
const MAX_FOLDER_BOOKS: usize = 512;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Page {
    Options,
    Arrange,
    Select,
    CopyTo,
    MoveTo,
    Folders,
    ChooseFolder,
    ArrangeCollections,
}

impl Page {
    pub(super) fn title(self) -> &'static str {
        match self {
            Self::Options => "Collection options",
            Self::Arrange => "Arrange books",
            Self::Select => "Select books",
            Self::CopyTo => "Copy to collection",
            Self::MoveTo => "Move to collection",
            Self::Folders => "Connected folders",
            Self::ChooseFolder => "Choose a folder",
            Self::ArrangeCollections => "Arrange collections",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FolderUse {
    AddOnce,
    Connect,
}

pub(super) enum Command {
    Open,
    CycleSort,
    Pick(u64),
    PickCollection(String),
    Toggle(u64),
    SelectAll,
    RemoveSelected,
    CopySelected(String),
    MoveSelected(String),
    AddFolder,
    ConnectFolder,
    Browse(PathBuf),
    UseFolder,
    Disconnect(PathBuf),
    ToggleDefault,
    /// The one file type connected folders add, or all.
    CycleFolderType,
    /// KOReader's collection filters.
    ToggleStatus(usize),
    CycleAuthor,
    /// Series (0), language (1) or keyword (2).
    CycleProperty(u8),
    ResetFilters,
}

#[derive(Default)]
pub(super) struct State {
    picked_book: Option<u64>,
    picked_collection: Option<String>,
    selected: BTreeSet<u64>,
    picker: Option<FolderPicker>,
    folder_use: Option<FolderUse>,
}

impl Reader {
    fn current_collection(&self) -> Result<String> {
        match &self.book_list {
            Some(BookList::Collection(name)) if self.library.collection(name).is_some() => {
                Ok(name.clone())
            }
            _ => Err("Open a collection first".into()),
        }
    }

    pub(super) fn collection_tool_items(&self, page: Page) -> Vec<Item> {
        let language = self.controls.interface_language;
        let text = |english: &'static str| language.collection_text(english);
        let row = |title: &str, command| Item::new(title, Action::CollectionTools(command));
        if page == Page::ArrangeCollections {
            let picked = self.collection_tools.picked_collection.as_deref();
            return self
                .library
                .collections()
                .iter()
                .map(|collection| {
                    let item = row(
                        &collection.name,
                        Command::PickCollection(collection.name.clone()),
                    );
                    if picked == Some(collection.name.as_str()) {
                        item.detail(text("Moving · tap where it goes"))
                    } else {
                        item
                    }
                })
                .collect();
        }
        let Ok(name) = self.current_collection() else {
            return Vec::new();
        };
        let Some(collection) = self.library.collection(&name) else {
            return Vec::new();
        };
        let title = |id: u64| {
            self.library
                .state(id)
                .map_or_else(|| format!("{id:016x}"), |book| book.title.clone())
        };
        match page {
            Page::Options => {
                let mut items = vec![
                    row(text("Sort books"), Command::CycleSort)
                        .detail(text(collection.sort.label())),
                ];
                if collection.book_ids().len() > 1 {
                    items.push(Item::new(
                        text("Arrange books"),
                        Action::Show(Screen::CollectionTools(Page::Arrange)),
                    ));
                }
                if !collection.book_ids().is_empty() {
                    items.push(Item::new(
                        text("Select books"),
                        Action::Show(Screen::CollectionTools(Page::Select)),
                    ));
                }
                items.push(
                    row(text("Open by default"), Command::ToggleDefault).detail(text(
                        if collection.default {
                            "On · Open collections shows this collection"
                        } else {
                            "Off"
                        },
                    )),
                );
                // KOReader's filters inside the collection, saved with it.
                items.extend(
                    crate::library::ReadingStatus::ALL
                        .into_iter()
                        .enumerate()
                        .map(|(index, status)| {
                            let shown = collection.hidden_statuses & (1 << index) == 0;
                            row(
                                &format!(
                                    "{} · {}",
                                    text("Show books"),
                                    language.text(status.label())
                                ),
                                Command::ToggleStatus(index),
                            )
                            .detail(text(if shown {
                                "On"
                            } else {
                                "Off"
                            }))
                        }),
                );
                items.push(
                    row(text("Author filter"), Command::CycleAuthor).detail(
                        collection
                            .author
                            .clone()
                            .unwrap_or_else(|| text("All authors").to_owned()),
                    ),
                );
                for (which, label, value) in [
                    (0u8, "Series filter", &collection.series),
                    (1, "Language filter", &collection.language),
                    (2, "Keyword filter", &collection.keyword),
                ] {
                    items.push(
                        row(text(label), Command::CycleProperty(which))
                            .detail(value.clone().unwrap_or_else(|| text("All").to_owned())),
                    );
                }
                if collection.hidden_statuses != 0
                    || collection.author.is_some()
                    || collection.series.is_some()
                    || collection.language.is_some()
                    || collection.keyword.is_some()
                {
                    items.push(row(text("Reset all filters"), Command::ResetFilters));
                }
                items.push(row(text("Add books from a folder"), Command::AddFolder));
                items.push(
                    Item::new(
                        text("Connected folders"),
                        Action::Show(Screen::CollectionTools(Page::Folders)),
                    )
                    .detail(collection.folders.len().to_string()),
                );
                items
            }
            Page::Arrange => collection
                .book_ids()
                .iter()
                .map(|&id| {
                    let item = row(&title(id), Command::Pick(id));
                    if self.collection_tools.picked_book == Some(id) {
                        item.detail(text("Moving · tap where it goes"))
                    } else {
                        item
                    }
                })
                .collect(),
            Page::Select => {
                let selected = &self.collection_tools.selected;
                let mut items =
                    vec![
                        row(text("Select all or none"), Command::SelectAll).detail(format!(
                            "{} / {}",
                            selected.len(),
                            collection.book_ids().len()
                        )),
                    ];
                if !selected.is_empty() {
                    items.extend([
                        row(
                            text("Remove selected from collection"),
                            Command::RemoveSelected,
                        ),
                        Item::new(
                            text("Copy selected to a collection"),
                            Action::Show(Screen::CollectionTools(Page::CopyTo)),
                        ),
                        Item::new(
                            text("Move selected to a collection"),
                            Action::Show(Screen::CollectionTools(Page::MoveTo)),
                        ),
                    ]);
                }
                items.extend(
                    self.library
                        .collection_books(&name)
                        .into_iter()
                        .map(|book| {
                            let item = row(&book.title, Command::Toggle(book.id));
                            if selected.contains(&book.id) {
                                item.detail(text("Selected"))
                            } else {
                                item
                            }
                        }),
                );
                items
            }
            Page::CopyTo | Page::MoveTo => self
                .library
                .collections()
                .iter()
                .filter(|other| other.name != name)
                .map(|other| {
                    let command = if page == Page::CopyTo {
                        Command::CopySelected(other.name.clone())
                    } else {
                        Command::MoveSelected(other.name.clone())
                    };
                    row(&other.name, command).detail(format!("{} books", other.book_ids().len()))
                })
                .collect(),
            Page::Folders => {
                let mut items = vec![
                    row(text("Connect a folder"), Command::ConnectFolder),
                    row(text("File type to add"), Command::CycleFolderType).detail(
                        collection
                            .folder_type
                            .as_deref()
                            .map_or_else(|| text("All books").to_owned(), str::to_uppercase),
                    ),
                ];
                items.extend(collection.folders.iter().map(|folder| {
                    row(
                        &super::book_archive::folder_title(folder),
                        Command::Disconnect(folder.clone()),
                    )
                    .detail(text("Tap to disconnect"))
                }));
                items
            }
            Page::ChooseFolder => self
                .collection_tools
                .picker
                .as_ref()
                .map(|picker| {
                    picker.items(
                        language,
                        Action::CollectionTools(Command::UseFolder),
                        |path| Action::CollectionTools(Command::Browse(path)),
                    )
                })
                .unwrap_or_default(),
            Page::ArrangeCollections => unreachable!(),
        }
    }

    pub(super) fn collection_tool_command(&mut self, command: Command) -> Result<()> {
        match command {
            Command::Open => {
                self.current_collection()?;
                self.collection_tools = State::default();
                self.show(Screen::CollectionTools(Page::Options));
            }
            Command::CycleSort => {
                let name = self.current_collection()?;
                let current = self
                    .library
                    .collection(&name)
                    .map(|c| c.sort)
                    .unwrap_or_default();
                let index = CollectionSort::ALL
                    .iter()
                    .position(|sort| *sort == current)
                    .unwrap_or(0);
                let next = CollectionSort::ALL[(index + 1) % CollectionSort::ALL.len()];
                self.library.set_collection_sort(&name, next)?;
                self.mark_dirty();
            }
            Command::Pick(id) => {
                let name = self.current_collection()?;
                match self.collection_tools.picked_book.take() {
                    None => self.collection_tools.picked_book = Some(id),
                    Some(picked) if picked == id => {}
                    Some(picked) => {
                        self.library.move_collection_book(&name, picked, id)?;
                        self.mark_dirty();
                    }
                }
            }
            Command::PickCollection(name) => match self.collection_tools.picked_collection.take() {
                None => self.collection_tools.picked_collection = Some(name),
                Some(picked) if picked == name => {}
                Some(picked) => {
                    self.library.move_collection(&picked, &name)?;
                    self.mark_dirty();
                }
            },
            Command::Toggle(id) => {
                if !self.collection_tools.selected.remove(&id) {
                    self.collection_tools.selected.insert(id);
                }
            }
            Command::SelectAll => {
                let name = self.current_collection()?;
                let all: BTreeSet<u64> = self
                    .library
                    .collection(&name)
                    .map(|collection| collection.book_ids().iter().copied().collect())
                    .unwrap_or_default();
                self.collection_tools.selected = if self.collection_tools.selected == all {
                    BTreeSet::new()
                } else {
                    all
                };
            }
            Command::RemoveSelected => {
                let name = self.current_collection()?;
                let count = self.collection_tools.selected.len();
                for id in std::mem::take(&mut self.collection_tools.selected) {
                    self.library.set_collection_membership(&name, id, false)?;
                }
                self.mark_dirty();
                self.show(Screen::CollectionTools(Page::Select));
                self.notice = Some(format!("Removed {count} books from {name}"));
            }
            command @ (Command::CopySelected(_) | Command::MoveSelected(_)) => {
                let (target, moving) = match command {
                    Command::MoveSelected(target) => (target, true),
                    Command::CopySelected(target) => (target, false),
                    _ => unreachable!(),
                };
                let name = self.current_collection()?;
                let ids = std::mem::take(&mut self.collection_tools.selected);
                let mut added = 0;
                for &id in &ids {
                    if self.library.set_collection_membership(&target, id, true)? {
                        added += 1;
                    }
                    if moving {
                        self.library.set_collection_membership(&name, id, false)?;
                    }
                }
                self.mark_dirty();
                self.show(Screen::CollectionTools(Page::Select));
                self.notice = Some(if moving {
                    format!("Moved {} books to {target}", ids.len())
                } else {
                    format!("Added {added} books to {target}")
                });
            }
            Command::AddFolder | Command::ConnectFolder => {
                self.current_collection()?;
                self.collection_tools.folder_use = Some(if matches!(command, Command::AddFolder) {
                    FolderUse::AddOnce
                } else {
                    FolderUse::Connect
                });
                self.browse_collection_folders(PathBuf::new())?;
            }
            Command::Browse(path) => self.browse_collection_folders(path)?,
            Command::UseFolder => {
                let name = self.current_collection()?;
                let folder = self
                    .collection_tools
                    .picker
                    .as_ref()
                    .ok_or("Choose a folder")?
                    .directory
                    .clone();
                let connect = self.collection_tools.folder_use == Some(FolderUse::Connect);
                if connect {
                    self.library.set_collection_folder(&name, &folder, true)?;
                }
                let added = self.add_folder_to_collection(&name, &folder)?;
                self.collection_tools.picker = None;
                self.mark_dirty();
                self.show(Screen::CollectionTools(if connect {
                    Page::Folders
                } else {
                    Page::Options
                }));
                self.notice = Some(format!("Added {added} books to {name}"));
            }
            Command::CycleProperty(which) => {
                let name = self.current_collection()?;
                let collection = self
                    .library
                    .collection(&name)
                    .ok_or("Open a collection first")?;
                let current = match which {
                    0 => collection.series.clone(),
                    1 => collection.language.clone(),
                    _ => collection.keyword.clone(),
                };
                let mut values = BTreeSet::new();
                for book in collection
                    .book_ids()
                    .iter()
                    .filter_map(|id| self.library.state(*id))
                {
                    let properties = &book.imported_document_properties;
                    match which {
                        0 => values.extend(properties.series.clone()),
                        1 => values.extend(properties.language.clone()),
                        _ => values.extend(crate::library::book_keywords(book).map(str::to_owned)),
                    }
                }
                let values: Vec<_> = values.into_iter().collect();
                let next = match current.and_then(|value| values.iter().position(|v| *v == value)) {
                    None => values.first().cloned(),
                    Some(index) => values.get(index + 1).cloned(),
                };
                self.library
                    .set_collection_property_filter(&name, which, next)?;
                self.mark_dirty();
            }
            Command::ToggleStatus(_) | Command::CycleAuthor | Command::ResetFilters => {
                let name = self.current_collection()?;
                let collection = self
                    .library
                    .collection(&name)
                    .ok_or("Open a collection first")?;
                let (mut hidden, mut author) =
                    (collection.hidden_statuses, collection.author.clone());
                match command {
                    Command::ToggleStatus(index) => hidden ^= 1 << index,
                    Command::CycleAuthor => {
                        let authors: BTreeSet<String> = collection
                            .book_ids()
                            .iter()
                            .filter_map(|id| self.library.state(*id)?.author.clone())
                            .collect();
                        let authors: Vec<_> = authors.into_iter().collect();
                        author = match author
                            .as_ref()
                            .and_then(|current| authors.iter().position(|a| a == current))
                        {
                            None => authors.first().cloned(),
                            Some(index) => authors.get(index + 1).cloned(),
                        };
                    }
                    _ => {
                        hidden = 0;
                        author = None;
                        for which in 0..3 {
                            self.library
                                .set_collection_property_filter(&name, which, None)?;
                        }
                    }
                }
                self.library.set_collection_filters(&name, hidden, author)?;
                self.mark_dirty();
            }
            Command::CycleFolderType => {
                let name = self.current_collection()?;
                let current = self
                    .library
                    .collection(&name)
                    .and_then(|collection| collection.folder_type.clone());
                let next = match current.as_deref() {
                    None => Some(FOLDER_TYPES[0]),
                    Some(kind) => FOLDER_TYPES
                        .iter()
                        .position(|candidate| *candidate == kind)
                        .and_then(|index| FOLDER_TYPES.get(index + 1))
                        .copied(),
                };
                self.library
                    .set_collection_folder_type(&name, next.map(str::to_owned))?;
                self.mark_dirty();
            }
            Command::ToggleDefault => {
                let name = self.current_collection()?;
                let on = !self.library.collection(&name).is_some_and(|c| c.default);
                self.library.set_default_collection(&name, on)?;
                self.mark_dirty();
            }
            Command::Disconnect(folder) => {
                let name = self.current_collection()?;
                self.library.set_collection_folder(&name, &folder, false)?;
                self.mark_dirty();
            }
        }
        Ok(())
    }

    fn browse_collection_folders(&mut self, directory: PathBuf) -> Result<()> {
        let picker = FolderPicker::load(&self.library, directory)?;
        self.collection_tools.picker = Some(picker);
        self.show(Screen::CollectionTools(Page::ChooseFolder));
        Ok(())
    }

    /// Add every book under `folder` (with its subfolders) to the collection,
    /// tracking books Reader has not opened yet. Returns how many joined.
    fn add_folder_to_collection(&mut self, name: &str, folder: &Path) -> Result<usize> {
        let kind = self
            .library
            .collection(name)
            .and_then(|collection| collection.folder_type.clone());
        let books: Vec<_> = self
            .library
            .entries()
            .iter()
            .filter(|book| book.path.starts_with(folder))
            .filter(|book| {
                kind.as_deref().is_none_or(|kind| {
                    book.path
                        .extension()
                        .and_then(|extension| extension.to_str())
                        .is_some_and(|extension| extension.eq_ignore_ascii_case(kind))
                })
            })
            .take(MAX_FOLDER_BOOKS)
            .cloned()
            .collect();
        let mut added = 0;
        for entry in books {
            let id = match self.library.state_for_path(&entry.path, entry.size) {
                Some(state) => state.id,
                None => match with_storage(|| self.library.identify(&entry)) {
                    Ok(id) => id,
                    Err(_) => continue,
                },
            };
            self.library.track(&entry, id);
            if self.library.set_collection_membership(name, id, true)? {
                added += 1;
            }
        }
        Ok(added)
    }

    /// KOReader's connected folders: when a collection opens, books that
    /// arrived in its folders join it.
    pub(super) fn sync_connected_folders(&mut self, name: &str) {
        let folders = self
            .library
            .collection(name)
            .map(|collection| collection.folders.clone())
            .unwrap_or_default();
        let mut added = 0;
        for folder in folders {
            added += self.add_folder_to_collection(name, &folder).unwrap_or(0);
        }
        if added > 0 {
            self.mark_dirty();
        }
    }

    pub(super) fn back_from_collection_tools(&mut self, page: Page) {
        self.show(match page {
            Page::Options => Screen::BookList,
            Page::ArrangeCollections => Screen::OrganizeLibrary,
            Page::CopyTo | Page::MoveTo => Screen::CollectionTools(Page::Select),
            Page::ChooseFolder if self.collection_tools.folder_use == Some(FolderUse::Connect) => {
                Screen::CollectionTools(Page::Folders)
            }
            _ => Screen::CollectionTools(Page::Options),
        });
    }
}
