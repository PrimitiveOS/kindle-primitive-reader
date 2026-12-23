//! Reader-wide reading font defaults: a default font, used by books that have no font choice,
//! and one font for each generic family. KOReader keeps the same kinds of choices as
//! `fallback_font`, `monospace_font` and `cre_font_family_fonts`.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::Path;

use primitive_app::with_storage;
use serde::{Deserialize, Serialize};

use crate::reading_fonts;

const MAX_BYTES: u64 = 64 * 1024;
const MAX_ADDITIONAL_FALLBACKS: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Role {
    Default,
    Monospace,
    Serif,
    SansSerif,
    Cursive,
    Fantasy,
    Emoji,
    FangSong,
    Math,
}

impl Role {
    pub(crate) const ALL: [Role; 9] = [
        Role::Default,
        Role::Monospace,
        Role::Serif,
        Role::SansSerif,
        Role::Cursive,
        Role::Fantasy,
        Role::Emoji,
        Role::FangSong,
        Role::Math,
    ];

    /// The key in the saved file, which follows KOReader's family tags.
    pub(crate) fn key(self) -> &'static str {
        match self {
            Role::Default => "default",
            Role::Monospace => "monospace",
            Role::Serif => "serif",
            Role::SansSerif => "sans-serif",
            Role::Cursive => "cursive",
            Role::Fantasy => "fantasy",
            Role::Emoji => "emoji",
            Role::FangSong => "fangsong",
            Role::Math => "math",
        }
    }

    pub(crate) fn title(self) -> &'static str {
        match self {
            Role::Default => "Default font",
            Role::Monospace => "Monospace font",
            Role::Serif => "Serif font",
            Role::SansSerif => "Sans-serif font",
            Role::Cursive => "Cursive font",
            Role::Fantasy => "Fantasy font",
            Role::Emoji => "Emoji font",
            Role::FangSong => "Fangsong font",
            Role::Math => "Math font",
        }
    }

    /// The generic family a file serves. The default font has none: it is the book's primary font.
    pub(crate) fn generic(self) -> Option<parley::GenericFamily> {
        use parley::GenericFamily as G;
        Some(match self {
            Role::Default => return None,
            Role::Monospace => G::Monospace,
            Role::Serif => G::Serif,
            Role::SansSerif => G::SansSerif,
            Role::Cursive => G::Cursive,
            Role::Fantasy => G::Fantasy,
            Role::Emoji => G::Emoji,
            Role::FangSong => G::FangSong,
            Role::Math => G::Math,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct FontDefaults {
    files: BTreeMap<String, String>,
    /// Font files most recently chosen in the chooser, newest first.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    recent: Vec<String>,
    /// Every font installed when the list was last read, so fonts added since
    /// can be shown first and marked new (KOReader's newly added fonts).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    known: Vec<String>,
    /// Optional fallback faces in user-selected priority order.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    additional_fallbacks: Vec<String>,
    additional_fallbacks_enabled: bool,
    ignore_publisher_font_names: bool,
    font_menu_sort_by_recent: bool,
    font_menu_use_font_face: bool,
    /// Match each fallback face's x-height to the primary reading face.
    fallback_size_adjust: bool,
    /// Scale fixed-pitch font runs, from 30 to 150 percent.
    monospace_scaling: u8,
}

impl Default for FontDefaults {
    fn default() -> Self {
        Self {
            files: BTreeMap::new(),
            recent: Vec::new(),
            known: Vec::new(),
            additional_fallbacks: Vec::new(),
            additional_fallbacks_enabled: true,
            ignore_publisher_font_names: false,
            font_menu_sort_by_recent: false,
            font_menu_use_font_face: true,
            // KOReader enables its x-height adjustment for new and migrated settings.
            fallback_size_adjust: true,
            monospace_scaling: 100,
        }
    }
}

/// KOReader keeps the whole selection history; this bounds the saved file.
const MAX_RECENT: usize = 256;

/// Newly installed fonts first, keeping the order otherwise (KOReader's sortFaceList).
pub(crate) fn new_first(
    mut fonts: Vec<String>,
    new: &std::collections::BTreeSet<String>,
) -> Vec<String> {
    fonts.sort_by_key(|font| !new.contains(font));
    fonts
}

/// The chooser's order: recently chosen fonts first, newest first, then the rest by name.
pub(crate) fn ordered(names: &[String], recent: &[String], sort_by_recent: bool) -> Vec<String> {
    if !sort_by_recent {
        return names.to_vec();
    }
    let mut ordered: Vec<String> = recent
        .iter()
        .filter(|name| names.contains(name))
        .cloned()
        .collect();
    ordered.extend(names.iter().filter(|name| !recent.contains(name)).cloned());
    ordered
}

impl FontDefaults {
    pub(crate) fn get(&self, role: Role) -> Option<&str> {
        self.files.get(role.key()).map(String::as_str)
    }

    pub(crate) fn recent(&self) -> &[String] {
        &self.recent
    }

    pub(crate) fn additional_fallbacks(&self) -> &[String] {
        &self.additional_fallbacks
    }

    pub(crate) fn additional_fallbacks_enabled(&self) -> bool {
        self.additional_fallbacks_enabled
    }

    pub(crate) fn ignore_publisher_font_names(&self) -> bool {
        self.ignore_publisher_font_names
    }

    pub(crate) fn font_menu_sort_by_recent(&self) -> bool {
        self.font_menu_sort_by_recent
    }

    pub(crate) fn font_menu_use_font_face(&self) -> bool {
        self.font_menu_use_font_face
    }

    pub(crate) fn fallback_size_adjust(&self) -> bool {
        self.fallback_size_adjust
    }

    pub(crate) fn monospace_scaling(&self) -> u8 {
        self.monospace_scaling
    }

    pub(crate) fn set_fallback_size_adjust(&mut self, enabled: bool) {
        self.fallback_size_adjust = enabled;
    }

    pub(crate) fn toggle_additional_fallback(&mut self, file: &str) -> Option<bool> {
        if let Some(index) = self
            .additional_fallbacks
            .iter()
            .position(|known| known == file)
        {
            self.additional_fallbacks.remove(index);
            Some(false)
        } else if self.additional_fallbacks.len() < MAX_ADDITIONAL_FALLBACKS {
            self.additional_fallbacks.push(file.to_owned());
            Some(true)
        } else {
            None
        }
    }

    pub(crate) fn toggle_additional_fallbacks_enabled(&mut self) {
        self.additional_fallbacks_enabled = !self.additional_fallbacks_enabled;
    }

    pub(crate) fn toggle_ignore_publisher_font_names(&mut self) {
        self.ignore_publisher_font_names = !self.ignore_publisher_font_names;
    }

    pub(crate) fn toggle_font_menu_sort_by_recent(&mut self) {
        self.font_menu_sort_by_recent = !self.font_menu_sort_by_recent;
    }

    pub(crate) fn toggle_font_menu_use_font_face(&mut self) {
        self.font_menu_use_font_face = !self.font_menu_use_font_face;
    }

    pub(crate) fn set_monospace_scaling(&mut self, percent: u8) -> bool {
        if !(30..=150).contains(&percent) {
            return false;
        }
        self.monospace_scaling = percent;
        true
    }

    /// Record the installed fonts and return those not seen before. The first
    /// run knows no earlier list, so nothing is new (as in KOReader).
    pub(crate) fn note_installed(
        &mut self,
        names: &[String],
    ) -> std::collections::BTreeSet<String> {
        let first_run = self.known.is_empty();
        let new = if first_run {
            std::collections::BTreeSet::new()
        } else {
            names
                .iter()
                .filter(|name| !self.known.contains(name))
                .cloned()
                .collect()
        };
        self.known = names.to_vec();
        new
    }

    /// KOReader's "clear the recently selected fonts history".
    pub(crate) fn clear_recent(&mut self) {
        self.recent.clear();
    }

    /// Put a font at the front of the recent list.
    pub(crate) fn remember(&mut self, file: &str) {
        self.recent.retain(|name| name != file);
        self.recent.insert(0, file.to_owned());
        self.recent.truncate(MAX_RECENT);
    }

    pub(crate) fn set(&mut self, role: Role, file: Option<String>) {
        match file {
            Some(file) => {
                self.files.insert(role.key().to_owned(), file);
            }
            None => {
                self.files.remove(role.key());
            }
        }
    }

    /// The font files for every family role that has one. Files that no longer exist are left out.
    pub(crate) fn roles(&self, fonts_directory: &Path) -> crate::FontRoles {
        self.roles_for_book(fonts_directory, &BTreeMap::new())
    }

    /// The roles with one book's font-family choices over the Reader-wide ones
    /// (a role mapped to nothing is off for that book).
    pub(crate) fn roles_for_book(
        &self,
        fonts_directory: &Path,
        book: &BTreeMap<String, Option<String>>,
    ) -> crate::FontRoles {
        let mut entries = Vec::new();
        let mut faces = Vec::new();
        for role in Role::ALL {
            let file = match book.get(role.key()) {
                Some(choice) => choice.as_deref(),
                None => self.get(role),
            };
            if let Some(file) = file
                && let Ok(path) = reading_fonts::resolve(fonts_directory, file)
            {
                if let Some(generic) = role.generic() {
                    entries.push((generic, path.clone()));
                }
                if let Some(index) = reading_fonts::face_index(file) {
                    faces.push((path, index));
                }
            }
        }
        let mut roles = crate::FontRoles::new(entries)
            .with_size_adjustments(self.fallback_size_adjust, self.monospace_scaling)
            .with_ignore_publisher_font_names(self.ignore_publisher_font_names);
        for (path, index) in faces {
            roles = roles.with_font_face_selection(path, index);
        }
        roles
    }
}

pub(crate) fn load(path: &Path, fonts_directory: &Path) -> FontDefaults {
    let mut defaults = with_storage(|| {
        let metadata = fs::symlink_metadata(path)?;
        if !metadata.is_file() || metadata.len() > MAX_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Invalid font defaults",
            ));
        }
        serde_json::from_slice::<FontDefaults>(&fs::read(path)?).map_err(io::Error::other)
    })
    .unwrap_or_default();
    let monospace_faces = reading_fonts::available_monospace(fonts_directory).unwrap_or_default();
    defaults.files.retain(|key, file| {
        known_key(key)
            && reading_fonts::resolve(fonts_directory, file).is_ok()
            && (key != Role::Monospace.key() || monospace_faces.contains(file))
    });
    let mut recent = std::collections::HashSet::new();
    defaults.recent.retain(|file| {
        recent.insert(file.clone()) && reading_fonts::resolve(fonts_directory, file).is_ok()
    });
    defaults.recent.truncate(MAX_RECENT);
    let mut seen = std::collections::HashSet::new();
    defaults.additional_fallbacks.retain(|file| {
        seen.insert(file.clone()) && reading_fonts::resolve(fonts_directory, file).is_ok()
    });
    defaults
        .additional_fallbacks
        .truncate(MAX_ADDITIONAL_FALLBACKS);
    if !(30..=150).contains(&defaults.monospace_scaling) {
        defaults.monospace_scaling = 100;
    }
    defaults
}

pub(crate) fn save(path: &Path, fonts_directory: &Path, defaults: &FontDefaults) -> io::Result<()> {
    for (key, file) in &defaults.files {
        if !known_key(key) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Unknown font role",
            ));
        }
        reading_fonts::resolve(fonts_directory, file)?;
        if key == Role::Monospace.key()
            && !reading_fonts::available_monospace(fonts_directory)?.contains(file)
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Choose a fixed-pitch face for the monospace font role",
            ));
        }
    }
    if defaults.additional_fallbacks.len() > MAX_ADDITIONAL_FALLBACKS {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Too many additional fallback fonts",
        ));
    }
    let mut seen = std::collections::HashSet::new();
    for file in &defaults.additional_fallbacks {
        if !seen.insert(file) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Duplicate additional fallback font",
            ));
        }
        reading_fonts::resolve(fonts_directory, file)?;
    }
    if !(30..=150).contains(&defaults.monospace_scaling) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Monospace scaling must be from 30 to 150 percent",
        ));
    }
    let bytes = serde_json::to_vec(defaults).map_err(io::Error::other)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Font defaults are too long",
        ));
    }
    primitive_app::save(path, &bytes)
}

fn known_key(key: &str) -> bool {
    Role::ALL.iter().any(|role| role.key() == key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_fonts_lead_the_chooser_in_recency_order() {
        let names: Vec<String> = ["A.ttf", "B.ttf", "C.ttf", "D.ttf"]
            .map(String::from)
            .to_vec();
        let mut defaults = FontDefaults::default();
        defaults.remember("C.ttf");
        defaults.remember("A.ttf");
        defaults.remember("C.ttf");
        assert_eq!(defaults.recent(), ["C.ttf", "A.ttf"]);
        assert_eq!(
            ordered(&names, defaults.recent(), true),
            ["C.ttf", "A.ttf", "B.ttf", "D.ttf"]
        );
        assert_eq!(ordered(&names, defaults.recent(), false), names);
        // A recent font that is gone is skipped, not shown.
        defaults.remember("Gone.ttf");
        assert_eq!(ordered(&names, defaults.recent(), true)[0], "C.ttf");
        for index in 0..MAX_RECENT + 20 {
            defaults.remember(&format!("F{index}.ttf"));
        }
        assert_eq!(defaults.recent().len(), MAX_RECENT);
    }

    #[test]
    fn every_role_has_a_distinct_key_and_only_families_have_a_generic() {
        let mut keys: Vec<_> = Role::ALL.iter().map(|role| role.key()).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), Role::ALL.len());
        assert_eq!(Role::Default.generic(), None);
        assert!(
            Role::ALL
                .iter()
                .skip(1)
                .all(|role| role.generic().is_some())
        );
    }

    #[test]
    fn new_and_legacy_defaults_match_koreaders_font_size_controls() {
        let defaults = FontDefaults::default();
        assert!(defaults.fallback_size_adjust());
        assert_eq!(defaults.monospace_scaling(), 100);

        let migrated: FontDefaults = serde_json::from_str(r#"{"files":{},"recent":[]}"#).unwrap();
        assert!(migrated.fallback_size_adjust());
        assert_eq!(migrated.monospace_scaling(), 100);

        let explicit: FontDefaults = serde_json::from_str(
            r#"{"files":{},"recent":[],"fallback_size_adjust":false,"monospace_scaling":72}"#,
        )
        .unwrap();
        assert!(!explicit.fallback_size_adjust());
        assert_eq!(explicit.monospace_scaling(), 72);
    }

    #[test]
    fn monospace_scaling_rejects_values_outside_the_koreader_range() {
        let mut defaults = FontDefaults::default();
        assert!(!defaults.set_monospace_scaling(29));
        assert_eq!(defaults.monospace_scaling(), 100);
        assert!(defaults.set_monospace_scaling(150));
        assert_eq!(defaults.monospace_scaling(), 150);
    }
}
