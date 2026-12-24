//! KOReader's home folder (`filemanagermenu.lua` "Home folder settings"): a folder below Documents where the file
//! browser starts, shown as "Home" in the path ("Shorten home folder"), and optionally locked so Up stops there.
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use primitive_app::with_storage;
use serde::{Deserialize, Serialize};

use super::{Action, Item, Reader, Result};

const MAX_BYTES: u64 = 4096;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct HomeFolder {
    /// Documents-relative; empty is Documents itself.
    pub(super) path: PathBuf,
    /// KOReader's "Shorten home folder" is on by default.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(super) full_path: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(super) lock: bool,
}

#[derive(Clone, Copy)]
pub(super) enum Command {
    SetCurrent,
    Reset,
    ToggleShorten,
    ToggleLock,
}

/// A Documents-relative folder with plain names only.
fn relative_folder(path: &Path) -> bool {
    path.components()
        .all(|component| matches!(component, Component::Normal(_)))
}

impl HomeFolder {
    pub(super) fn load(file: &Path, documents: &Path) -> Self {
        let home: Self = with_storage(|| {
            let metadata = fs::symlink_metadata(file)?;
            if !metadata.is_file() || metadata.len() > MAX_BYTES {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Invalid home folder preference",
                ));
            }
            serde_json::from_slice(&fs::read(file)?).map_err(io::Error::other)
        })
        .unwrap_or_default();
        // A home that went away falls back to Documents, like KOReader's missing home_dir.
        if relative_folder(&home.path) && documents.join(&home.path).is_dir() {
            home
        } else {
            Self {
                path: PathBuf::new(),
                lock: false,
                ..home
            }
        }
    }

    fn save(&self, file: &Path) -> io::Result<()> {
        let bytes = serde_json::to_vec(self).map_err(io::Error::other)?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "The home folder path is too long",
            ));
        }
        primitive_app::save(file, &bytes)
    }

    pub(super) fn is_set(&self) -> bool {
        !self.path.as_os_str().is_empty()
    }

    /// Up stops at a locked home folder.
    pub(super) fn stops_up(&self, directory: &Path) -> bool {
        self.lock && self.is_set() && directory == self.path
    }
}

impl Reader {
    /// The file browser's path title, with the home folder shown as "Home".
    pub(super) fn library_path_title(&self, directory: &Path) -> String {
        let language = self.controls.interface_language;
        let home = &self.home_folder;
        let (mut title, rest) = match directory.strip_prefix(&home.path) {
            Ok(rest) if home.is_set() && !home.full_path => (
                language.library_view_text("Home").to_owned(),
                rest.to_owned(),
            ),
            _ => (
                language.library_view_text("Documents").to_owned(),
                directory.to_owned(),
            ),
        };
        for part in &rest {
            title.push_str(" / ");
            title.push_str(&crate::library::display_filename(&part.to_string_lossy()));
        }
        title
    }

    /// KOReader's title-bar home button, as a row above the other folders.
    pub(super) fn home_folder_item(&self) -> Option<Item> {
        let home = &self.home_folder;
        (home.is_set()
            && self.archive_contents.is_none()
            && self.library_query.is_empty()
            && self.browser.directory() != home.path)
            .then(|| {
                Item::new(
                    self.controls
                        .interface_language
                        .library_view_text("Home folder"),
                    Action::Browse(home.path.clone()),
                )
                .detail(home.path.to_string_lossy().into_owned())
            })
    }

    pub(super) fn home_folder_items(&self) -> Vec<Item> {
        let language = self.controls.interface_language;
        let home = &self.home_folder;
        let current = self.browser.directory();
        let mut items = Vec::new();
        if self.archive_contents.is_none() && current != home.path {
            items.push(
                Item::new(
                    language.library_view_text("Set as home folder"),
                    Action::HomeFolder(Command::SetCurrent),
                )
                .detail(if current.as_os_str().is_empty() {
                    language.library_view_text("Documents").to_owned()
                } else {
                    current.to_string_lossy().into_owned()
                }),
            );
        }
        if home.is_set() {
            items.push(
                Item::new(
                    language.library_view_text("Reset home folder"),
                    Action::HomeFolder(Command::Reset),
                )
                .detail(
                    language
                        .library_view_text("Home is {folder}; use Documents")
                        .replace("{folder}", &home.path.to_string_lossy()),
                ),
            );
        }
        items.push(Item::new(
            language.library_view_text("Shorten home folder"),
            Action::HomeFolder(Command::ToggleShorten),
        ));
        if home.is_set() {
            items.push(Item::new(
                language.library_view_text("Lock home folder"),
                Action::HomeFolder(Command::ToggleLock),
            ));
        }
        items
    }

    pub(super) fn home_folder_command(&mut self, command: Command) -> Result<()> {
        let mut next = self.home_folder.clone();
        match command {
            Command::SetCurrent => {
                if self.archive_contents.is_some() {
                    return Err("Leave the archive to choose a home folder".into());
                }
                next.path = self.browser.directory().to_owned();
            }
            Command::Reset => {
                next.path = PathBuf::new();
                next.lock = false;
            }
            Command::ToggleShorten => next.full_path = !next.full_path,
            Command::ToggleLock => next.lock = !next.lock,
        }
        with_storage(|| next.save(&self.home_folder_file))?;
        self.home_folder = next;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
