//! Named profiles share the normal document-specific reading settings.
use primitive_ui::{Sheet, SheetAction};

use super::{navigation_layout::NavigationLayout, *};
use crate::reading_profiles::opening::MetadataField;
use crate::reading_profiles::{Field, FixedProfile};
use opening_rules::{Event, Page};

pub(super) mod on_close;
pub(super) mod on_open;
pub(super) mod opening_execution;
mod opening_metadata;
pub(super) mod opening_rules;
pub(super) mod opening_shortcuts;
pub(super) mod opening_time;
pub(super) mod rendering_choices;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Name {
    Create,
    Rename(usize),
    Duplicate(usize),
    OpeningPath(usize),
    OpeningFolderPath(usize),
    OpeningMetadata(usize, MetadataField),
    OpeningTime(usize, opening_time::Endpoint, opening_time::Part),
    ClosingPath(usize),
    ClosingMetadata(usize, MetadataField),
    ClosingTime(usize, opening_time::Endpoint, opening_time::Part),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Confirm {
    Replace,
    Delete,
}

impl Name {
    fn rule_event(self) -> Event {
        match self {
            Self::ClosingPath(_) | Self::ClosingMetadata(..) | Self::ClosingTime(..) => {
                Event::Closing
            }
            _ => Event::Opening,
        }
    }

    pub(super) fn back(self) -> Screen {
        let event = self.rule_event();
        match self {
            Self::Create => Screen::ReadingProfiles,
            Self::Rename(index) | Self::Duplicate(index) => Screen::ReadingProfile(index),
            Self::OpeningPath(index) => event.screen(index, Page::Overview),
            Self::OpeningFolderPath(index) => event.screen(index, Page::Overview),
            Self::ClosingPath(index) => event.screen(index, Page::Conditions),
            Self::OpeningMetadata(index, _) | Self::ClosingMetadata(index, _) => {
                event.screen(index, Page::Metadata)
            }
            Self::OpeningTime(index, endpoint, _) | Self::ClosingTime(index, endpoint, _) => {
                event.screen(index, Page::TimeEdit(endpoint))
            }
        }
    }
}

impl Reader {
    pub(super) fn fixed_profiles_available(&self) -> bool {
        self.fixed
            .as_ref()
            .and_then(|book| book.reading.profile_provider())
            .is_some()
    }

    fn profile_supported(&self, profile: &Profile) -> bool {
        match profile {
            Profile::Text { .. } => self.active.is_some(),
            Profile::Fixed { fixed, .. } => {
                self.fixed
                    .as_ref()
                    .and_then(|book| book.reading.profile_provider())
                    == Some(fixed.provider)
            }
        }
    }

    pub(super) fn reading_profile_items(&self) -> Vec<Item> {
        let language = self.controls.interface_language;
        if self.screen == Screen::ReadingProfiles {
            let mut items = Vec::new();
            if self.fixed_profiles_available() || self.active.is_some() {
                items.push(
                    Item::new(
                        language.reading_profile_text("Save current settings"),
                        Action::Show(Screen::ProfileName(Name::Create)),
                    )
                    .detail(
                        self.fixed
                            .as_ref()
                            .and_then(|book| book.reading.profile_provider())
                            .map_or_else(
                                || language.reading_profile_text("Reflowable books"),
                                |provider| provider.label(),
                            ),
                    ),
                );
            }
            let mut ordered: Vec<_> = self.profiles.iter().enumerate().collect();
            ordered.sort_by_cached_key(|(_, profile)| profile.name().to_lowercase());
            items.extend(ordered.into_iter().map(|(index, profile)| {
                Item::new(profile.name(), Action::Show(Screen::ReadingProfile(index)))
                    .detail(profile_format(profile))
            }));
            return items;
        }
        if let Screen::ReadingProfileValues(index)
        | Screen::ReadingProfileMargins(index)
        | Screen::ReadingProfileFontRendering(index) = self.screen
        {
            return self.profile_value_items(index);
        }
        if let Screen::ReadingProfileZoom(index) = self.screen {
            return self.profile_zoom_items(index);
        }
        if let Screen::ReadingProfileFonts(index) = self.screen {
            return self.profile_font_items(index);
        }
        if let Screen::ReadingProfileBookRendering(index) = self.screen {
            return self.profile_rendering_items(index, &rendering_choices::BOOK);
        }
        if let Screen::ReadingProfileChoice(index, field) = self.screen {
            return self.profile_rendering_choices(index, field);
        }
        if let Screen::ReadingProfileRotation(index) = self.screen {
            return self.profile_rotation_items(index);
        }
        if let Screen::ReadingProfileActions(index) = self.screen {
            return self.profile_action_items(index);
        }
        if let Screen::ReadingProfileOpening(index, page) = self.screen {
            return self.profile_rule_items(Event::Opening, index, page);
        }
        if let Screen::ReadingProfileClosing(index, page) = self.screen {
            return self.profile_rule_items(Event::Closing, index, page);
        }
        if let Screen::ReadingProfileFields(index) = self.screen {
            return self.profile_field_items(index);
        }
        let (Screen::ReadingProfile(index) | Screen::ConfirmProfile(index, _)) = self.screen else {
            return Vec::new();
        };
        let Some(profile) = self.profiles.get(index) else {
            return Vec::new();
        };
        let mut items =
            vec![Item::new(profile.name(), Action::Heading).detail(profile_format(profile))];
        if self.profile_supported(profile) {
            items.extend([
                Item::new(
                    language.reading_profile_text("Apply to this book"),
                    Action::ApplyProfile(index),
                ),
                Item::new(
                    language.reading_profile_text("Show as QuickMenu"),
                    Action::ShowProfileQuickMenu(index),
                )
                .detail(if profile.actions().is_empty() {
                    language
                        .reading_profile_text("Apply saved settings or choose an action")
                        .into()
                } else {
                    format!(
                        "{} {}",
                        profile.actions().len(),
                        language.reading_profile_text("available actions")
                    )
                }),
                Item::new(
                    language.reading_profile_text("Replace with current settings"),
                    Action::Show(Screen::ConfirmProfile(index, Confirm::Replace)),
                ),
            ]);
        } else {
            items.push(
                Item::new(
                    language.reading_profile_text("Apply to this book"),
                    Action::Heading,
                )
                .detail(match profile {
                    Profile::Text { .. } => {
                        language.reading_profile_text("Open a reflowable book to use this profile")
                    }
                    Profile::Fixed { .. } => language
                        .reading_profile_text("Open a matching document to use this profile"),
                }),
            );
        }
        items.extend([
            Item::new(
                language.reading_profile_text("Included settings"),
                Action::EditReadingProfileFields(index),
            )
            .detail(if language.uses_english_fallback() {
                format!(
                    "{} of {}",
                    profile.selection().len(),
                    profile.available().len()
                )
            } else {
                format!(
                    "{} trên {}",
                    profile.selection().len(),
                    profile.available().len()
                )
            }),
            Item::new(
                language.reading_profile_text("Edit actions"),
                Action::Show(Screen::ReadingProfileActions(index)),
            )
            .detail(format!(
                "{} {}",
                profile.actions().len(),
                language.reading_profile_text("selected")
            )),
            Item::new(
                language.reading_profile_text("Apply on book opening"),
                Action::Show(Screen::ReadingProfileOpening(
                    index,
                    opening_rules::Page::Overview,
                )),
            )
            .detail(language.reading_profile_text(opening_rules::summary(profile))),
            Item::new(
                language.reading_profile_text("Apply on Reader start"),
                Action::SetStartProfile(index, !profile.applies_on_start()),
            )
            .detail(
                language.reading_profile_text(if profile.applies_on_start() {
                    "On"
                } else {
                    "Off"
                }),
            ),
            Item::new(
                language.reading_profile_text("Apply on book closing"),
                Action::Show(Event::Closing.screen(index, Page::Overview)),
            )
            .detail(language.reading_profile_text(on_close::summary(profile))),
            Item::new(
                language.reading_profile_text("Apply on read timer expiry"),
                Action::SetTimerExpiryProfile(index, !profile.applies_on_timer_expiry()),
            )
            .detail(language.reading_profile_text(
                if profile.applies_on_timer_expiry() {
                    "On"
                } else {
                    "Off"
                },
            )),
            Item::new(
                language.reading_profile_text("Apply on wake"),
                Action::SetWakeProfile(index, !profile.applies_on_wake()),
            )
            .detail(language.reading_profile_text(if profile.applies_on_wake() {
                "On"
            } else {
                "Off"
            })),
            Item::new(
                language.reading_profile_text("Show notification on executing"),
                Action::SetProfileNotify(index, !profile.notifies()),
            )
            .detail(language.reading_profile_text(if profile.notifies() {
                "On"
            } else {
                "Off"
            })),
            Item::new(
                language.reading_profile_text("Apply on rotation"),
                Action::Show(Screen::ReadingProfileRotation(index)),
            )
            .detail(if profile.rotation_modes().is_empty() {
                language.reading_profile_text("Off").into()
            } else {
                format!(
                    "{} {}",
                    profile.rotation_modes().len(),
                    language.reading_profile_text("selected")
                )
            }),
            Item::new(
                language.reading_profile_text("Rename"),
                Action::Show(Screen::ProfileName(Name::Rename(index))),
            ),
            Item::new(
                language.reading_profile_text("Duplicate"),
                Action::Show(Screen::ProfileName(Name::Duplicate(index))),
            ),
            Item::new(
                language.reading_profile_text("Delete"),
                Action::Show(Screen::ConfirmProfile(index, Confirm::Delete)),
            ),
        ]);
        items
    }

    fn profile_field_items(&self, index: usize) -> Vec<Item> {
        let Some(profile) = self.profiles.get(index) else {
            return Vec::new();
        };
        let language = self.controls.interface_language;
        let mut items = vec![
            Item::new(
                language.reading_profile_text("Select all"),
                Action::SetReadingProfileFields(true),
            ),
            Item::new(
                language.reading_profile_text("Clear all"),
                Action::SetReadingProfileFields(false),
            ),
        ];
        items.extend(profile.available().into_iter().map(|field| {
            Item::new(
                language.reading_profile_text(field.label()),
                Action::ToggleReadingProfileField(field),
            )
        }));
        items
    }

    fn profile_font_items(&self, index: usize) -> Vec<Item> {
        let Some(Profile::Text { preferences, .. }) = self.profiles.get(index) else {
            return Vec::new();
        };
        let language = self.controls.interface_language;
        let selected = preferences.font_file.as_deref();
        let mut items = vec![Item::new(
            language.reading_font_text("Device fonts"),
            Action::SetProfileFont(index, None),
        )];
        if selected.is_none() {
            items[0].detail = Some(language.reading_profile_text("Selected").into());
        }
        items.extend(self.available_fonts.iter().map(|filename| {
            let item = Item::new(
                crate::reading_fonts::label(&self.fonts_directory, filename),
                Action::SetProfileFont(index, Some(filename.clone())),
            );
            if selected == Some(filename.as_str()) {
                item.detail(language.reading_profile_text("Selected"))
            } else {
                item
            }
        }));
        items.push(
            Item::new(
                language.reading_font_text("Add more fonts"),
                Action::Heading,
            )
            .detail(language.reading_font_text("Copy fonts to reader/data/fonts or a subfolder")),
        );
        items
    }

    pub(super) fn edit_profile_fields(&mut self, index: usize) -> Result<()> {
        let selection = self
            .profiles
            .get(index)
            .ok_or("That profile is unavailable")?
            .selection();
        self.show(Screen::ReadingProfileFields(index));
        self.profile_fields = selection;
        Ok(())
    }

    fn fields_profile(&self) -> Result<&Profile> {
        let Screen::ReadingProfileFields(index) = self.screen else {
            return Err("Open included settings first".into());
        };
        self.profiles
            .get(index)
            .ok_or_else(|| "That profile is unavailable".into())
    }

    pub(super) fn toggle_profile_field(&mut self, field: Field) -> Result<()> {
        if !self.fields_profile()?.available().contains(&field) {
            return Err("That setting is unavailable".into());
        }
        if let Some(index) = self.profile_fields.iter().position(|&entry| entry == field) {
            self.profile_fields.remove(index);
        } else {
            self.profile_fields.push(field);
        }
        self.notice = None;
        Ok(())
    }

    pub(super) fn set_profile_fields(&mut self, all: bool) -> Result<()> {
        let profile = self.fields_profile()?;
        self.profile_fields = if all { profile.available() } else { Vec::new() };
        self.notice = None;
        Ok(())
    }

    pub(super) fn draw_profile_field_controls(&self, canvas: &mut Canvas) {
        if matches!(self.screen, Screen::ReadingProfileFields(_)) {
            let (_, cancel) = field_buttons(self.navigation_layout());
            canvas.button(
                cancel,
                self.controls
                    .interface_language
                    .reading_profile_text("Cancel"),
                false,
                false,
            );
        }
    }

    pub(super) fn profile_field_controls_input(&mut self, input: Input) -> Option<Change> {
        let Screen::ReadingProfileFields(index) = self.screen else {
            return None;
        };
        let Input::Tap(x, y) = input else { return None };
        let (save, cancel) = field_buttons(self.navigation_layout());
        if cancel.contains(x, y) {
            self.show(Screen::ReadingProfile(index));
            return Some(Change::Partial);
        }
        if save.contains(x, y) {
            return Some(match self.save_profile_fields(index) {
                Ok(()) => Change::Partial,
                Err(error) => self.report(error),
            });
        }
        None
    }

    fn save_profile_fields(&mut self, index: usize) -> Result<()> {
        let mut profiles = self.profiles.clone();
        profiles
            .get_mut(index)
            .ok_or("That profile is unavailable")?
            .set_fields(self.profile_fields.clone())?;
        self.commit_profiles(profiles)?;
        self.show(Screen::ReadingProfile(index));
        Ok(())
    }

    fn capture_profile(&self, name: &str) -> Result<Profile> {
        if let Some(book) = &self.fixed
            && let Some(provider) = book.reading.profile_provider()
        {
            if book.reading.preferences().precise_scale.is_some() {
                return Err("Choose a standard fit or zoom before saving a reading profile".into());
            }
            return Ok(Profile::Fixed {
                name: name.into(),
                notify: false,
                fixed: FixedProfile::from_view(provider, book.reading.preferences()),
                fields: None,
                apply_on_open: false,
                apply_on_start: false,
                apply_on_timer_expiry: false,
                apply_on_wake: false,
                rotation_modes: vec![],
                actions: vec![],
                opening: None,
                opening_time: None,
                opening_execution: None,
                apply_on_close: None,
                closing: None,
            });
        }
        let mut preferences = self.current_text_preferences()?;
        // Distinguish a newly captured Reader default from legacy profiles that
        // never stored a render mode and must leave the target book unchanged.
        if preferences.publisher_render_mode.is_none() {
            preferences.publisher_render_mode = Some(crate::PublisherRenderMode::Reader);
        }
        Ok(Profile::Text {
            name: name.into(),
            notify: false,
            preferences,
            fields: None,
            apply_on_open: false,
            apply_on_start: false,
            apply_on_timer_expiry: false,
            apply_on_wake: false,
            rotation_modes: vec![],
            actions: vec![],
            opening: None,
            opening_time: None,
            opening_execution: None,
            apply_on_close: None,
            closing: None,
        })
    }

    pub(super) fn commit_profiles(&mut self, profiles: Vec<Profile>) -> Result<()> {
        reading_profiles::save(&self.profiles_path, &self.profiles, &profiles)?;
        self.profiles = profiles;
        Ok(())
    }

    pub(super) fn save_reading_profile(&mut self, name: &str) -> Result<()> {
        let mut profiles = self.profiles.clone();
        profiles.push(self.capture_profile(name)?);
        self.commit_profiles(profiles)?;
        self.show(Screen::ReadingProfiles);
        self.notice = Some("Reading profile saved".into());
        Ok(())
    }

    pub(super) fn edit_reading_profile_name(&mut self, mode: Name, name: &str) -> Result<()> {
        let event = mode.rule_event();
        let index = match mode {
            Name::Create => return self.save_reading_profile(name),
            Name::OpeningPath(index) | Name::ClosingPath(index) => {
                return self.save_profile_path(event, index, name);
            }
            Name::OpeningFolderPath(index) => {
                return self.save_profile_folder_path(index, name);
            }
            Name::OpeningMetadata(index, field) | Name::ClosingMetadata(index, field) => {
                return self.save_profile_metadata(event, index, field, name);
            }
            Name::OpeningTime(.., part) | Name::ClosingTime(.., part) => {
                return self.set_opening_time_value(mode, part, name);
            }
            Name::Rename(index) | Name::Duplicate(index) => index,
        };
        let renamed = if let Name::Rename(index) = mode {
            Some(
                self.profiles
                    .get(index)
                    .ok_or("That profile is unavailable")?
                    .name()
                    .to_owned(),
            )
        } else {
            None
        };
        let mut profiles = self.profiles.clone();
        let profile = profiles
            .get_mut(index)
            .ok_or("That profile is unavailable")?;
        match mode {
            Name::Rename(_) => profile.set_name(name),
            Name::Duplicate(_) => {
                let mut copy = profile.clone();
                copy.set_name(name);
                copy.set_opening_conditions(Default::default());
                copy.set_apply_on_start(false);
                copy.set_apply_on_wake(false);
                for mode in reading_profiles::RotationMode::ALL {
                    copy.set_rotation_mode(mode, false);
                }
                copy.set_apply_on_close(None);
                copy.set_closing_options(Default::default());
                profiles.push(copy);
            }
            Name::Create
            | Name::OpeningPath(_)
            | Name::OpeningFolderPath(_)
            | Name::OpeningMetadata(..)
            | Name::OpeningTime(..)
            | Name::ClosingPath(_)
            | Name::ClosingMetadata(..)
            | Name::ClosingTime(..) => unreachable!(),
        }
        self.commit_profiles(profiles)?;
        self.show(match mode {
            Name::Rename(_) => Screen::ReadingProfile(index),
            _ => Screen::ReadingProfiles,
        });
        Ok(())
    }

    pub(super) fn update_reading_profile(&mut self, index: usize) -> Result<()> {
        let previous = self
            .profiles
            .get(index)
            .ok_or("That profile is unavailable")?;
        if !self.profile_supported(previous) {
            return Err("Open a book that matches this profile's format".into());
        }
        let snapshot = self.capture_profile(previous.name())?;
        let mut profiles = self.profiles.clone();
        profiles[index].update_from(snapshot)?;
        self.commit_profiles(profiles)?;
        self.show(Screen::ReadingProfile(index));
        self.notice = Some("Reading profile updated".into());
        Ok(())
    }

    pub(super) fn remove_reading_profile(&mut self, index: usize) -> Result<()> {
        let mut profiles = self.profiles.clone();
        if index >= profiles.len() {
            return Err("That profile is unavailable".into());
        }
        profiles.remove(index);
        self.commit_profiles(profiles)?;
        self.show(Screen::ReadingProfiles);
        Ok(())
    }

    pub(super) fn set_timer_expiry_profile(&mut self, index: usize, enabled: bool) -> Result<()> {
        let mut profiles = self.profiles.clone();
        profiles
            .get_mut(index)
            .ok_or("That profile is unavailable")?
            .set_apply_on_timer_expiry(enabled);
        self.commit_profiles(profiles)
    }

    pub(super) fn set_start_profile(&mut self, index: usize, enabled: bool) -> Result<()> {
        let mut profiles = self.profiles.clone();
        profiles
            .get_mut(index)
            .ok_or("That profile is unavailable")?
            .set_apply_on_start(enabled);
        self.commit_profiles(profiles)
    }

    pub(super) fn set_profile_notify(&mut self, index: usize, enabled: bool) -> Result<()> {
        let mut profiles = self.profiles.clone();
        profiles
            .get_mut(index)
            .ok_or("That profile is unavailable")?
            .set_notifies(enabled);
        self.commit_profiles(profiles)
    }

    pub(super) fn set_wake_profile(&mut self, index: usize, enabled: bool) -> Result<()> {
        let mut profiles = self.profiles.clone();
        profiles
            .get_mut(index)
            .ok_or("That profile is unavailable")?
            .set_apply_on_wake(enabled);
        self.commit_profiles(profiles)
    }

    pub(super) fn profile_rotation_items(&self, index: usize) -> Vec<Item> {
        let Some(profile) = self.profiles.get(index) else {
            return Vec::new();
        };
        let language = self.controls.interface_language;
        reading_profiles::RotationMode::ALL
            .into_iter()
            .map(|mode| {
                Item::new(
                    language.reading_profile_text(mode.label()),
                    Action::ToggleProfileRotation(index, mode),
                )
                .detail(language.reading_profile_text(
                    if profile.rotation_modes().contains(&mode) {
                        "On"
                    } else {
                        "Off"
                    },
                ))
            })
            .collect()
    }

    pub(super) fn toggle_profile_rotation(
        &mut self,
        index: usize,
        mode: reading_profiles::RotationMode,
    ) -> Result<()> {
        let mut profiles = self.profiles.clone();
        let profile = profiles
            .get_mut(index)
            .ok_or("That profile is unavailable")?;
        let enabled = !profile.rotation_modes().contains(&mode);
        profile.set_rotation_mode(mode, enabled);
        self.commit_profiles(profiles)?;
        self.show(Screen::ReadingProfileRotation(index));
        Ok(())
    }

    fn profile_action_label(&self, action: Binding) -> String {
        match action {
            Binding::SetReadingFont(id) => self
                .available_fonts
                .iter()
                .find(|font| crate::reading_fonts::dispatcher_binding_id(font) == id)
                .map_or_else(
                    || "Set unavailable font".into(),
                    |font| format!("Set font: {font}"),
                ),
            Binding::SetTypographyLanguage(id) => crate::typography_language::binding_entry(id)
                .map_or_else(
                    || "Set unavailable typography language".into(),
                    |entry| format!("Set typography language: {}", entry.title),
                ),
            Binding::ApplyProfile(id) => self
                .profiles
                .iter()
                .find(|profile| crate::reading_profiles::binding_id(profile.name()) == id)
                .map_or_else(
                    || "Unavailable reading profile".into(),
                    |profile| format!("Profile: {}", profile.name()),
                ),
            Binding::FooterPreset(id) => self
                .footer_presets
                .iter()
                .find(|preset| preset.id == id)
                .map_or_else(
                    || "Unavailable status bar preset".into(),
                    |preset| format!("Apply status bar: {}", preset.name),
                ),
            Binding::SetDictionaryPreset(id) => self
                .dictionary_settings
                .presets
                .binding_name(id)
                .map_or_else(
                    || "Unavailable dictionary preset".into(),
                    |name| format!("Load dictionary preset: {name}"),
                ),
            Binding::SetLineSpacing(percent) => format!("Set line spacing: {percent}%"),
            Binding::SetFontSize(tenths) => {
                format!("Set font size: {}.{}", tenths / 10, tenths % 10)
            }
            Binding::SetWordSpacing(value) => {
                format!("Set word spacing: {}% / {}%", value.scaling, value.minimum)
            }
            Binding::SetWordExpansion(value) => format!("Set word expansion: {value}%"),
            _ => action.label(&self.book_shortcuts),
        }
    }

    fn profile_action_items(&self, index: usize) -> Vec<Item> {
        let Some(profile) = self.profiles.get(index) else {
            return Vec::new();
        };
        let language = self.controls.interface_language;
        let supports_reflow = matches!(profile, Profile::Text { .. });
        let supports_pdf_djvu_scan_controls = matches!(
            profile,
            Profile::Fixed { fixed, .. }
                if matches!(
                    fixed.provider,
                    crate::reading_profiles::FixedProvider::Pdf
                        | crate::reading_profiles::FixedProvider::Djvu
                )
        );
        let selected = profile.actions();
        let mut items = vec![
            Item::new(
                language.reading_profile_text("Selected actions"),
                Action::Heading,
            )
            .detail(language.reading_profile_text("Actions run in this order")),
        ];
        for (position, action) in selected.iter().copied().enumerate() {
            items.push(
                Item::new(
                    format!(
                        "{}. {}",
                        position + 1,
                        language.reading_profile_text(&self.profile_action_label(action))
                    ),
                    Action::ToggleProfileAction(index, action),
                )
                .detail(language.reading_profile_text("Tap to remove")),
            );
            if position > 0 {
                items.push(Item::new(
                    format!(
                        "Move earlier · {}",
                        language.reading_profile_text(&self.profile_action_label(action))
                    ),
                    Action::MoveProfileAction(index, position, position - 1),
                ));
            }
            if position + 1 < selected.len() {
                items.push(Item::new(
                    format!(
                        "Move later · {}",
                        language.reading_profile_text(&self.profile_action_label(action))
                    ),
                    Action::MoveProfileAction(index, position, position + 1),
                ));
            }
            if matches!(profile, Profile::Text { .. })
                && let Binding::SetLineSpacing(percent) = action
            {
                items.push(
                    Item::new(
                        format!("Change line spacing · {percent}%…"),
                        Action::Show(Screen::NumberingValue(
                            super::NumberField::ProfileLineSpacing(index, Some(position)),
                        )),
                    )
                    .detail("Set an exact percentage from 50 to 200"),
                );
            }
            if matches!(profile, Profile::Text { .. })
                && let Binding::SetFontSize(tenths) = action
            {
                items.push(
                    Item::new(
                        format!("Change font size · {}.{}…", tenths / 10, tenths % 10),
                        Action::Show(Screen::NumberingValue(super::NumberField::ProfileFontSize(
                            index,
                            Some(position),
                        ))),
                    )
                    .detail("Set an exact logical size from 12 to 255"),
                );
            }
            if let Some((control, action_kind)) = action.display_level_editor() {
                let (title, detail) = match (control, action_kind) {
                    (super::DisplayLevel::FrontLight, super::DisplayLevelAction::Set) => (
                        "Change front light brightness…",
                        format!(
                            "Current value: {}",
                            action
                                .display_level_argument(control, action_kind)
                                .unwrap_or_default()
                        ),
                    ),
                    (super::DisplayLevel::FrontLight, super::DisplayLevelAction::Adjust) => (
                        "Change brightness step…",
                        format!(
                            "Current step: {:+}",
                            action
                                .display_level_argument(control, action_kind)
                                .unwrap_or_default()
                        ),
                    ),
                    (super::DisplayLevel::Warmth, super::DisplayLevelAction::Set) => (
                        "Change front light warmth…",
                        format!(
                            "Current value: {}",
                            action
                                .display_level_argument(control, action_kind)
                                .unwrap_or_default()
                        ),
                    ),
                    (super::DisplayLevel::Warmth, super::DisplayLevelAction::Adjust) => (
                        "Change warmth step…",
                        format!(
                            "Current step: {:+}",
                            action
                                .display_level_argument(control, action_kind)
                                .unwrap_or_default()
                        ),
                    ),
                };
                items.push(
                    Item::new(
                        title,
                        Action::Show(Screen::NumberingValue(
                            super::NumberField::ProfileDisplayLevel(
                                index,
                                Some(position),
                                control,
                                action_kind,
                            ),
                        )),
                    )
                    .detail(detail),
                );
            }
            if matches!(profile, Profile::Fixed { .. })
                && let Binding::SetZoomOverlapHorizontal(percent) = action
            {
                items.push(
                    Item::new(
                        format!("Change horizontal zoom overlap · {percent}%…"),
                        Action::Show(Screen::NumberingValue(
                            super::NumberField::ProfileZoomOverlap(
                                index,
                                Some(position),
                                super::ZoomOverlapAxis::Horizontal,
                            ),
                        )),
                    )
                    .detail("Set any whole percentage from 0 to 84"),
                );
            }
            if matches!(profile, Profile::Fixed { .. })
                && let Binding::SetZoomOverlapVertical(percent) = action
            {
                items.push(
                    Item::new(
                        format!("Change vertical zoom overlap · {percent}%…"),
                        Action::Show(Screen::NumberingValue(
                            super::NumberField::ProfileZoomOverlap(
                                index,
                                Some(position),
                                super::ZoomOverlapAxis::Vertical,
                            ),
                        )),
                    )
                    .detail("Set any whole percentage from 0 to 84"),
                );
            }
            if matches!(profile, Profile::Text { .. })
                && let Binding::SetWordSpacing(value) = action
            {
                items.push(
                    Item::new(
                        format!(
                            "Change word spacing · {}% / {}%…",
                            value.scaling, value.minimum
                        ),
                        Action::Show(Screen::NumberingValue(super::NumberField::WordSpacing(
                            self.profile_word_spacing_action_draft(index, Some(position)),
                        ))),
                    )
                    .detail("Set exact scaling and minimum percentages"),
                );
            }
        }
        items.push(Item::new(
            language.reading_profile_text("Available actions"),
            Action::Heading,
        ));
        items.extend(
            Binding::ALL
                .iter()
                .map(|(action, _)| *action)
                .filter(|action| {
                    action.profile_eligible()
                        && !selected.contains(action)
                        && (supports_pdf_djvu_scan_controls
                            || !matches!(
                                action,
                                Binding::SetForceOcr(_) | Binding::SetScanStraighten(_)
                            ))
                        && (supports_reflow
                            || !matches!(
                                action,
                                Binding::SetFontWeight(_)
                                    | Binding::SetFontContrast(_)
                                    | Binding::SetFontHinting(_)
                                    | Binding::SetFontKerning(_)
                                    | Binding::SetPublisherStyles(_)
                                    | Binding::SetEmbeddedFonts(_)
                                    | Binding::SetRenderDpi(_)
                                    | Binding::SetSmoothImages(_)
                                    | Binding::SetNightImagesInverted(_)
                                    | Binding::SetPageScroll(_)
                                    | Binding::SetTopStatusHeader(_)
                                    | Binding::SetPublisherRenderMode(_)
                                    | Binding::SetWordSpacing(_)
                                    | Binding::SetWordExpansion(_)
                                    | Binding::EditBookTweak
                                    | Binding::SetVisiblePages(_)
                                    | Binding::SetHorizontalMargins(_)
                                    | Binding::SetTopMargin(_)
                                    | Binding::SetBottomMargin(_)
                                    | Binding::SetVerticalMarginsLinked(_)
                            ))
                        // Zoom overlap steps through a zoomed fixed page; reflow has none.
                        && (!supports_reflow
                            || !matches!(
                                action,
                                Binding::SetZoomOverlapHorizontal(_)
                                    | Binding::SetZoomOverlapVertical(_)
                            ))
                })
                .map(|action| {
                    Item::new(
                        language.reading_profile_text(&action.label(&self.book_shortcuts)),
                        Action::ToggleProfileAction(index, action),
                    )
                    .detail(language.reading_profile_text("Tap to add"))
                }),
        );
        items.extend(self.dictionary_settings.presets.names().filter_map(|name| {
            let id = super::dictionary_presets::dispatcher_binding_id(name);
            if self.dictionary_settings.presets.binding_name(id) != Some(name) {
                return None;
            }
            let action = Binding::SetDictionaryPreset(id);
            (!selected.contains(&action)).then(|| {
                Item::new(
                    self.profile_action_label(action),
                    Action::ToggleProfileAction(index, action),
                )
                .detail(language.reading_profile_text("Tap to add"))
            })
        }));
        let mut shortcut_items = self
            .book_shortcuts
            .binding_items(Binding::Default, |action| {
                Action::ToggleProfileAction(index, action)
            });
        shortcut_items.retain(|item| {
            !matches!(&item.action, Action::ToggleProfileAction(_, action) if selected.contains(action))
        });
        if !shortcut_items.is_empty() {
            items.push(Item::new(
                language.reading_profile_text("Book shortcuts"),
                Action::Heading,
            ));
            items.extend(shortcut_items);
        }

        if supports_reflow {
            if !selected
                .iter()
                .any(|action| matches!(action, Binding::SetLineSpacing(_)))
            {
                items.push(
                    Item::new(
                        "Set line spacing…",
                        Action::Show(Screen::NumberingValue(
                            super::NumberField::ProfileLineSpacing(index, None),
                        )),
                    )
                    .detail("Add a 50–200% action to this profile"),
                );
            }
            if !selected
                .iter()
                .any(|action| matches!(action, Binding::SetFontSize(_)))
            {
                items.push(
                    Item::new(
                        "Set font size…",
                        Action::Show(Screen::NumberingValue(super::NumberField::ProfileFontSize(
                            index, None,
                        ))),
                    )
                    .detail("Add a 12–255 logical font-size action"),
                );
            }
            if !selected
                .iter()
                .any(|action| matches!(action, Binding::SetWordSpacing(_)))
            {
                items.push(
                    Item::new(
                        "Set word spacing…",
                        Action::Show(Screen::NumberingValue(super::NumberField::WordSpacing(
                            self.profile_word_spacing_action_draft(index, None),
                        ))),
                    )
                    .detail("Add exact scaling and minimum percentages to this profile"),
                );
            }
            let mut font_items = Vec::new();
            super::gestures::multiswipes::append_font_bindings(
                &mut font_items,
                &self.available_fonts,
                None,
                self.selected_reading_font(),
                |action| Action::ToggleProfileAction(index, action),
            );
            font_items.retain(|item| {
                !matches!(&item.action, Action::ToggleProfileAction(_, action) if selected.contains(action))
            });
            if !font_items.is_empty() {
                items.push(Item::new(
                    language.reading_profile_text("Installed fonts"),
                    Action::Heading,
                ));
                items.extend(font_items);
            }

            let mut language_items = Vec::new();
            super::gestures::multiswipes::append_typography_language_bindings(
                &mut language_items,
                None,
                self.current_text_preferences()
                    .ok()
                    .and_then(|preferences| preferences.typography_language)
                    .as_deref(),
                |action| Action::ToggleProfileAction(index, action),
            );
            language_items.retain(|item| {
                !matches!(&item.action, Action::ToggleProfileAction(_, action) if selected.contains(action))
            });
            if !language_items.is_empty() {
                items.push(Item::new(
                    language.reading_profile_text("Typography languages"),
                    Action::Heading,
                ));
                items.extend(language_items);
            }

            let mut preset_items = Vec::new();
            for preset in crate::user_styles::PRESETS {
                let tweak = Binding::StyleTweak(super::gestures::TweakId::new(preset));
                let toggle = Binding::ToggleBookTweak(super::gestures::TweakId::new(preset));
                for action in [tweak, toggle] {
                    if !selected.contains(&action) {
                        preset_items.push(
                            Item::new(
                                self.profile_action_label(action),
                                Action::ToggleProfileAction(index, action),
                            )
                            .detail(language.reading_profile_text("Tap to add")),
                        );
                    }
                }
            }
            if !preset_items.is_empty() {
                items.push(Item::new(
                    language.reading_profile_text("Style tweak presets"),
                    Action::Heading,
                ));
                items.extend(preset_items);
            }
        }

        for (control, action_kind, title, help) in [
            (
                super::DisplayLevel::FrontLight,
                super::DisplayLevelAction::Set,
                "Set front light brightness…",
                "Add a brightness action from 0 to 24",
            ),
            (
                super::DisplayLevel::FrontLight,
                super::DisplayLevelAction::Adjust,
                "Adjust front light brightness…",
                "Add a relative brightness action from -24 to 24",
            ),
            (
                super::DisplayLevel::Warmth,
                super::DisplayLevelAction::Set,
                "Set front light warmth…",
                "Add a warmth action from 0 to 24",
            ),
            (
                super::DisplayLevel::Warmth,
                super::DisplayLevelAction::Adjust,
                "Adjust front light warmth…",
                "Add a relative warmth action from -24 to 24",
            ),
        ] {
            if !selected
                .iter()
                .any(|action| action.display_level_editor() == Some((control, action_kind)))
            {
                items.push(
                    Item::new(
                        title,
                        Action::Show(Screen::NumberingValue(
                            super::NumberField::ProfileDisplayLevel(
                                index,
                                None,
                                control,
                                action_kind,
                            ),
                        )),
                    )
                    .detail(help),
                );
            }
        }

        let mut highlight_items: Vec<_> = crate::reading_controls::SelectionLongPressAction::ALL
            .into_iter()
            .map(Binding::SetHighlightAction)
            .filter(|action| !selected.contains(action))
            .map(|action| {
                Item::new(
                    self.profile_action_label(action),
                    Action::ToggleProfileAction(index, action),
                )
                .detail(language.reading_profile_text("Tap to add"))
            })
            .collect();
        if !highlight_items.is_empty() {
            items.push(Item::new(
                language.reading_profile_text("Highlight outcomes"),
                Action::Heading,
            ));
            items.append(&mut highlight_items);
        }

        let mut overlap_items: Vec<_> = crate::PageOverlapStyle::ALL
            .into_iter()
            .map(Binding::SetPageOverlapStyle)
            .filter(|action| !selected.contains(action))
            .map(|action| {
                Item::new(
                    self.profile_action_label(action),
                    Action::ToggleProfileAction(index, action),
                )
                .detail(language.reading_profile_text("Tap to add"))
            })
            .collect();
        if !overlap_items.is_empty() {
            items.push(Item::new(
                language.reading_profile_text("Page overlap styles"),
                Action::Heading,
            ));
            items.append(&mut overlap_items);
        }

        let mut footer_items: Vec<_> = self
            .footer_presets
            .iter()
            .map(|preset| Binding::FooterPreset(preset.id))
            .filter(|action| !selected.contains(action))
            .map(|action| {
                Item::new(
                    self.profile_action_label(action),
                    Action::ToggleProfileAction(index, action),
                )
                .detail(language.reading_profile_text("Tap to add"))
            })
            .collect();
        if !footer_items.is_empty() {
            items.push(Item::new(
                language.reading_profile_text("Status bar presets"),
                Action::Heading,
            ));
            items.append(&mut footer_items);
        }
        items
    }

    pub(super) fn toggle_profile_action(&mut self, index: usize, action: Binding) -> Result<()> {
        let mut profiles = self.profiles.clone();
        let profile = profiles
            .get_mut(index)
            .ok_or("That profile is unavailable")?;
        let mut actions = profile.actions().to_vec();
        if actions.contains(&action) {
            actions.retain(|saved| *saved != action);
        } else {
            actions.push(action);
        }
        profile.set_actions(actions)?;
        self.commit_profiles(profiles)?;
        self.show(Screen::ReadingProfileActions(index));
        Ok(())
    }

    pub(super) fn move_profile_action(
        &mut self,
        index: usize,
        from: usize,
        to: usize,
    ) -> Result<()> {
        let mut profiles = self.profiles.clone();
        profiles
            .get_mut(index)
            .ok_or("That profile is unavailable")?
            .move_action(from, to)?;
        self.commit_profiles(profiles)?;
        self.show(Screen::ReadingProfileActions(index));
        Ok(())
    }

    pub(super) fn apply_profiles_on_wake(&mut self) -> Result<()> {
        let matching: Vec<_> = self
            .profiles
            .iter()
            .filter(|profile| profile.applies_on_wake() && self.profile_supported(profile))
            .cloned()
            .collect();
        if matching.is_empty() {
            return Ok(());
        }
        self.apply_profile_batch(&matching)
    }

    pub(super) fn apply_profiles_on_start(&mut self) -> Result<()> {
        let matching: Vec<_> = self
            .profiles
            .iter()
            .filter(|profile| profile.applies_on_start() && self.profile_supported(profile))
            .cloned()
            .collect();
        if matching.is_empty() {
            return Ok(());
        }
        self.apply_profile_batch(&matching)
    }

    pub(super) fn apply_profiles_on_rotation(
        &mut self,
        turn: primitive_app::viewport::LogicalTurn,
    ) -> Result<()> {
        let mode = reading_profiles::RotationMode::from_turn(turn);
        let matching: Vec<_> = self
            .profiles
            .iter()
            .filter(|profile| {
                profile.rotation_modes().contains(&mode) && self.profile_supported(profile)
            })
            .cloned()
            .collect();
        if matching.is_empty() {
            return Ok(());
        }
        self.apply_profile_batch(&matching)
    }

    pub(super) fn apply_profiles_on_timer_expiry(&mut self) -> Result<()> {
        let matching: Vec<_> = self
            .profiles
            .iter()
            .filter(|profile| profile.applies_on_timer_expiry() && self.profile_supported(profile))
            .cloned()
            .collect();
        if matching.is_empty() {
            return Ok(());
        }
        self.apply_profile_batch(&matching)
    }

    pub(super) fn apply_reading_profile(&mut self, index: usize) -> Result<()> {
        let profile = self
            .profiles
            .get(index)
            .cloned()
            .ok_or("That profile is unavailable")?;
        if !self.profile_supported(&profile) {
            return Err("Open a book that matches this profile's format".into());
        }
        let name = profile.name().to_owned();
        self.apply_profile_batch(std::slice::from_ref(&profile))?;
        // KOReader notifies only for profiles with "Show notification on executing".
        if profile.notifies() {
            self.notify_reading(
                super::reading_notifications::Source::Dispatcher,
                format!("Applied profile · {name}"),
            );
        }
        Ok(())
    }

    pub(super) fn show_profile_quick_menu(&mut self, index: usize) -> Result<()> {
        let profile = self
            .profiles
            .get(index)
            .cloned()
            .ok_or("That profile is unavailable")?;
        if !self.profile_supported(&profile) {
            return Err("Open a book that matches this profile's format".into());
        }
        let (width, height) = self.reading_viewport().dimensions();
        let action_labels: Vec<_> = profile
            .actions()
            .iter()
            .copied()
            .map(|action| (action, self.profile_action_label(action)))
            .collect();
        let menu = super::gestures::multiswipes::QuickMenu::for_profile(
            index,
            profile.name(),
            &action_labels,
            width as i32,
            height as i32,
            self.controls
                .interface_language
                .reading_profile_text("Apply profile"),
        );
        self.show(if self.fixed.is_some() {
            Screen::Fixed
        } else {
            Screen::Book
        });
        self.multiswipe_menu = Some(menu);
        Ok(())
    }

    fn apply_profile_batch(&mut self, profiles: &[Profile]) -> Result<()> {
        if profiles
            .iter()
            .any(|profile| !self.profile_supported(profile))
        {
            return Err("The book changed before profile execution".into());
        }
        let actions: Vec<_> = profiles
            .iter()
            .flat_map(|profile| profile.actions().iter().copied())
            .collect();
        if let Some(book) = &self.active {
            let current = &self
                .library
                .state(book.id)
                .ok_or("Reading state unavailable")?
                .preferences;
            let mut adjusted = current.clone();
            for profile in profiles {
                if let Some(prefs) = profile.apply_text(&adjusted) {
                    adjusted = prefs;
                }
            }
            if adjusted != *current {
                self.apply_text_profile(adjusted)?;
            }
        } else {
            let fixed: Vec<_> = profiles
                .iter()
                .filter_map(|profile| match profile {
                    Profile::Fixed { fixed, .. } => Some((*fixed, profile.selection())),
                    _ => None,
                })
                .collect();
            self.apply_fixed_profiles(
                fixed
                    .iter()
                    .map(|(profile, fields)| (*profile, fields.as_slice())),
            )?;
        }
        for action in actions {
            self.dispatch_gesture_binding(action, None);
        }
        Ok(())
    }

    fn apply_fixed_profiles<'a>(
        &mut self,
        profiles: impl IntoIterator<Item = (FixedProfile, &'a [Field])>,
    ) -> Result<()> {
        let fixed = self
            .fixed
            .as_mut()
            .ok_or("Open a fixed-page document first")?;
        let library = &mut self.library;
        let entry = &fixed.entry;
        let id = fixed.id;
        let original_page = fixed.reading.page();
        let original_view = fixed.reading.preferences();
        let prior = library
            .state(id)
            .cloned()
            .ok_or("Reading state unavailable")?;
        let page_position = fixed
            .reading
            .history_page_fraction()
            .or_else(|| prior.fixed_page_positions.get(&original_page).copied());
        let result = fixed.reading.restore_fixed_profiles_with(
            profiles,
            page_position,
            |page, effective| {
                if page != original_page {
                    return Err(io::Error::other(
                        "This profile would move to a different page",
                    ));
                }
                with_storage(|| {
                    if library.identify(entry)? != id {
                        return Err(io::Error::other(
                            "The document changed. Reopen it before applying the profile.",
                        ));
                    }
                    let state = library.state_mut(id).unwrap();
                    state.fixed_preferences = effective;
                    state.position = Some(ReadingPosition {
                        chapter: 0,
                        page,
                        anchor: None,
                    });
                    library.persist()
                })
            },
        );
        if let Err(error) = result {
            *library.state_mut(id).unwrap() = prior;
            return Err(error);
        }
        fixed.reading.pause();
        self.show(Screen::Fixed);
        self.record_position();
        self.text_flow = None;
        let reflow_enabled = self
            .fixed
            .as_ref()
            .is_some_and(|fixed| fixed.reading.preferences().fixed_text_reflow);
        if reflow_enabled && let Err(error) = self.read_fixed_text(false) {
            if let Some(fixed) = &mut self.fixed {
                fixed.reading.restore_view(original_view)?;
            }
            *self.library.state_mut(id).unwrap() = prior;
            self.library.persist()?;
            self.record_position();
            return Err(error);
        }
        Ok(())
    }

    pub(super) fn draw_profile_confirmation(&self, canvas: &mut Canvas) {
        if let Screen::ConfirmProfile(index, confirm) = self.screen
            && let Some(profile) = self.profiles.get(index)
        {
            let language = self.controls.interface_language;
            let sheet = profile_confirmation_sheet_language(
                self.navigation_layout(),
                profile.name(),
                confirm,
                language,
            );
            sheet.draw(canvas, None);
            if language.is_vietnamese() {
                canvas.button(
                    sheet.button(SheetAction::Cancel),
                    language.reading_profile_text("Cancel"),
                    false,
                    false,
                );
            }
        }
    }

    pub(super) fn profile_confirmation_input(&mut self, input: Input) -> Option<Change> {
        let Screen::ConfirmProfile(index, confirm) = self.screen else {
            return None;
        };
        if let Some(profile) = self.profiles.get(index) {
            let choice = match input {
                Input::PageBack => Some(SheetAction::Cancel),
                Input::Tap(x, y) => {
                    profile_confirmation_sheet(self.navigation_layout(), profile.name(), confirm)
                        .hit(x, y)
                }
                _ => None,
            };
            match choice {
                Some(SheetAction::Cancel) => self.show(Screen::ReadingProfile(index)),
                Some(SheetAction::Confirm) => {
                    return Some(
                        match self.activate(match confirm {
                            Confirm::Replace => Action::UpdateReadingProfile(index),
                            Confirm::Delete => Action::RemoveProfile(index),
                        }) {
                            Ok(()) => Change::Partial,
                            Err(error) => {
                                self.show(Screen::ReadingProfile(index));
                                self.report(error)
                            }
                        },
                    );
                }
                None => return Some(Change::None),
            }
        } else {
            self.show(Screen::ReadingProfiles);
        }
        Some(Change::Partial)
    }
}

fn field_buttons(layout: NavigationLayout) -> (Rect, Rect) {
    let save = layout.back();
    (
        save,
        Rect {
            x: save.x - save.w - 12,
            ..save
        },
    )
}

fn profile_confirmation_sheet(layout: NavigationLayout, name: &str, confirm: Confirm) -> Sheet<'_> {
    profile_confirmation_sheet_language(
        layout,
        name,
        confirm,
        super::interface_language::InterfaceLanguage::English,
    )
}

fn profile_confirmation_sheet_language(
    layout: NavigationLayout,
    name: &str,
    confirm: Confirm,
    language: super::interface_language::InterfaceLanguage,
) -> Sheet<'_> {
    let short_edge = layout.width.min(layout.height);
    let view = Rect::new(
        (layout.width - short_edge) / 2,
        0,
        short_edge,
        layout.height,
    );
    match confirm {
        Confirm::Replace => Sheet::centered(
            view,
            language.reading_profile_text("Replace this profile?"),
            name,
            language.reading_profile_text("Replace"),
        ),
        Confirm::Delete => Sheet::centered(
            view,
            language.reading_profile_text("Delete this profile?"),
            name,
            language.reading_profile_text("Delete profile"),
        ),
    }
}

fn profile_format(profile: &Profile) -> &'static str {
    match profile {
        Profile::Text { .. } => "Reflowable books",
        Profile::Fixed { fixed, .. } => fixed.provider.label(),
    }
}

mod values;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod viewport_tests;
