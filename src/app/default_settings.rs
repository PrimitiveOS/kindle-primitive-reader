//! Save format defaults separately from source-specific progress and geometry.
use super::*;
use crate::document_defaults::{self, FixedDefaults};
use crate::session::DONE;
use std::path::PathBuf;

#[derive(Clone, Copy)]
pub(super) enum Command {
    SaveReflow,
    ResetReflow,
    ClearReflow,
    SaveFixed,
    ResetFixed,
    ClearFixed,
    SaveFolder,
    ClearFolder,
}

impl Reader {
    pub(super) fn current_text_preferences(&self) -> Result<BookPreferences> {
        let active = self.active.as_ref().ok_or("Open a book first")?;
        self.text_preferences_for(active.reading.config.settings)
    }

    /// The book preferences the open book would keep with these text settings.
    pub(super) fn text_preferences_for(&self, settings: Settings) -> Result<BookPreferences> {
        let active = self.active.as_ref().ok_or("Open a book first")?;
        let config = &active.reading.config;
        let saved = self
            .library
            .state(active.id)
            .map(|state| &state.preferences);
        let font_file = saved.and_then(|preferences| preferences.font_file.clone());
        Ok(BookPreferences {
            reflow_engine_choice: saved.and_then(|preferences| preferences.reflow_engine_choice),
            font_size: if settings.logical_font_size.is_some() {
                self.library
                    .state(active.id)
                    .and_then(|state| state.preferences.font_size)
            } else {
                Some(settings.font_size)
            },
            logical_font_size: settings.logical_font_size,
            render_dpi: Some(settings.render_dpi),
            margin: Some(settings.margin),
            margin_sides: settings.margin_sides,
            margin_left: settings.margin_left,
            margin_right: settings.margin_right,
            link_vertical_margins: settings.link_vertical_margins,
            margin_top: settings.margin_top,
            margin_bottom: settings.margin_bottom,
            line_height: Some(settings.line_height),
            line_spacing_percent: settings.line_spacing_percent,
            word_spacing: settings.word_spacing,
            percent_word_spacing: settings.percent_word_spacing,
            word_expansion: Some(settings.word_expansion),
            letter_spacing: settings.letter_spacing,
            cjk_width_percent: (settings.cjk_width_percent != 100)
                .then_some(settings.cjk_width_percent),
            scroll: config.scroll,
            facing_pages: config.facing_pages,
            alignment: settings.alignment,
            auto_detect_txt_layout: Some(settings.auto_detect_txt_layout),
            bold_text: settings.bold_text,
            text_contrast: settings.text_contrast,
            font_gamma_index: Some(settings.font_gamma_index),
            font_weight_delta: Some(settings.font_weight_delta),
            publisher_styles: Some(settings.publisher_styles),
            embedded_fonts: Some(settings.embedded_fonts),
            base_stylesheet: Some(settings.base_stylesheet),
            publisher_render_mode: saved.and_then(|preferences| preferences.publisher_render_mode),
            font_kerning: Some(settings.font_kerning),
            font_kerning_mode: Some(settings.effective_font_kerning_mode()),
            font_hinting: settings.font_hinting,
            smooth_images: Some(settings.smooth_images),
            invert_night_images: settings.invert_night_images,
            override_fonts: settings.override_fonts,
            disable_soft_hyphens: settings.disable_soft_hyphens,
            automatic_hyphenation: Some(settings.automatic_hyphenation),
            algorithmic_hyphenation: Some(settings.algorithmic_hyphenation),
            trust_soft_hyphens: Some(settings.trust_soft_hyphens),
            typography_language: active
                .reading
                .probe
                .main_language
                .map(|language| language.as_str().to_owned()),
            respect_embedded_languages: Some(settings.typography.respect_embedded),
            hanging_punctuation: Some(settings.hanging_punctuation),
            page_overlap_enabled: Some(settings.page_overlap_enabled),
            page_overlap_lines: Some(settings.page_overlap_lines.clamp(1, 10)),
            page_overlap_style: Some(settings.page_overlap_style),
            font_file,
        })
    }
}

impl Reader {
    pub(super) fn default_reflow_preferences(&self) -> (BookPreferences, bool) {
        let mut prefs = self
            .active
            .as_ref()
            .and_then(|book| self.document_defaults.reflow_for(book.entry.library_path()))
            .cloned()
            .unwrap_or_else(BookPreferences::for_new_reflow);
        let missing =
            prefs.font_file.is_some() && self.fonts_for(prefs.font_file.as_deref()).is_err();
        if missing {
            prefs.font_file = None;
        }
        (prefs, missing)
    }
    pub(super) fn activate_document_defaults(&mut self, command: Command) -> Result<()> {
        let mut templates = self.document_defaults.templates.clone();
        let message = match command {
            Command::SaveReflow => {
                let mut prefs = self.current_text_preferences()?;
                prefs.typography_language = None;
                prefs.respect_embedded_languages = None;
                prefs.hanging_punctuation = None;
                prefs.publisher_render_mode = None;
                document_defaults::validate_preferences(&prefs)?;
                templates.reflow = Some(prefs);
                self.document_defaults.save(templates)?;
                "Text settings saved for new books"
            }
            Command::SaveFixed => {
                let fixed = self
                    .fixed
                    .as_ref()
                    .ok_or("Open a fixed-page document first")?;
                if fixed.reading.preferences().precise_scale.is_some() {
                    return Err("Choose a standard fit or zoom before saving page defaults".into());
                }
                templates.fixed = Some(FixedDefaults::from_view(fixed.reading.preferences()));
                self.document_defaults.save(templates)?;
                "Page settings saved for new documents; crop and view offset excluded"
            }
            Command::ClearReflow => {
                templates.reflow = None;
                let folder_override_remains = templates
                    .directories
                    .iter()
                    .any(|defaults| defaults.reflow.is_some());
                self.document_defaults.save(templates)?;
                if folder_override_remains {
                    "Global text defaults cleared; folder defaults remain"
                } else {
                    "New reflowable books will use device defaults"
                }
            }
            Command::ClearFixed => {
                templates.fixed = None;
                let folder_override_remains = templates
                    .directories
                    .iter()
                    .any(|defaults| defaults.fixed.is_some());
                self.document_defaults.save(templates)?;
                if folder_override_remains {
                    "Global page defaults cleared; folder defaults remain"
                } else {
                    "New fixed-page documents will use device defaults"
                }
            }
            Command::SaveFolder => {
                let directory = self.current_default_directory()?;
                if self.active.is_some() {
                    let mut preferences = self.current_text_preferences()?;
                    preferences.typography_language = None;
                    preferences.respect_embedded_languages = None;
                    preferences.hanging_punctuation = None;
                    preferences.publisher_render_mode = None;
                    document_defaults::validate_preferences(&preferences)?;
                    self.document_defaults
                        .save_directory_reflow(&directory, preferences)?;
                } else {
                    let fixed = self.fixed.as_ref().ok_or("Open a document first")?;
                    if fixed.reading.preferences().precise_scale.is_some() {
                        return Err(
                            "Choose a standard fit or zoom before saving page defaults".into()
                        );
                    }
                    self.document_defaults.save_directory_fixed(
                        &directory,
                        FixedDefaults::from_view(fixed.reading.preferences()),
                    )?;
                }
                "Current settings saved for new books in this folder and its subfolders"
            }
            Command::ClearFolder => {
                let directory = self.current_default_directory()?;
                self.document_defaults.clear_directory(&directory)?;
                "Folder-specific defaults cleared; existing book settings were kept"
            }
            Command::ResetReflow => return self.reset_reflow_defaults(),
            Command::ResetFixed => return self.reset_fixed_defaults(),
        };
        self.show(Screen::DocumentDefaults);
        self.notice = Some(message.into());
        Ok(())
    }

    fn reset_reflow_defaults(&mut self) -> Result<()> {
        let (mut prefs, missing_font) = self.default_reflow_preferences();
        let fonts = self.fonts_for(prefs.font_file.as_deref())?;
        let active = self.active.as_ref().ok_or("Open a reflowable book first")?;
        prefs.record_typography(&active.reading.probe);
        prefs.publisher_render_mode = self
            .library
            .state(active.id)
            .and_then(|state| state.preferences.publisher_render_mode);

        let location = position(&active.reading);
        let mut config = active.reading.config.clone();
        config.settings = prefs.apply_to(self.device_reading_settings_for(config.viewport));
        let top_status_header = self.top_header_for_book(active.id);
        config.settings.status_header_height =
            crate::reading_controls::TopHeader::height(top_status_header, prefs.scroll);
        config.scroll = prefs.scroll;
        config.facing_pages = prefs.facing_pages;
        config.fonts = fonts;
        config.prepare_page_layout(&active.reading.config);
        // Keep the old reading object/frame until both preparation and the
        // atomic library write succeed. A failed reflow cannot alter the view.
        let mut candidate = Reading::restore(
            config,
            location.chapter,
            location.page,
            location.anchor.as_ref(),
        )?;
        candidate.set_status_header_height(crate::reading_controls::TopHeader::height(
            top_status_header,
            candidate.is_continuous(),
        ))?;
        let id = active.id;
        let old = self
            .library
            .state(id)
            .cloned()
            .ok_or("Reading state unavailable")?;
        prefs.record_hyphenation(candidate.config.settings);
        self.library.state_mut(id).unwrap().preferences = prefs;
        if let Err(error) = self.library.persist() {
            *self.library.state_mut(id).unwrap() = old;
            return Err(error.into());
        }
        self.eager_typography.cancel();
        self.active.as_mut().unwrap().reading = candidate;
        self.record_position();
        self.show(Screen::DocumentDefaults);
        self.notice = Some(
            if missing_font {
                "Book reset; default font unavailable, using device fonts"
            } else {
                "Book reset to text defaults; reading position and annotations kept"
            }
            .into(),
        );
        Ok(())
    }

    fn reset_fixed_defaults(&mut self) -> Result<()> {
        let template = self
            .fixed
            .as_ref()
            .and_then(|book| self.document_defaults.fixed_for(book.entry.library_path()))
            .unwrap_or_default();
        let fixed = self
            .fixed
            .as_mut()
            .ok_or("Open a fixed-page document first")?;
        let view = template.apply(fixed.reading.preferences());
        let id = fixed.id;
        let library = &mut self.library;
        let old = library
            .state(id)
            .cloned()
            .ok_or("Reading state unavailable")?;
        let result = fixed.reading.restore_view_with(view, |page, effective| {
            let state = library
                .state_mut(id)
                .ok_or_else(|| io::Error::other("Reading state unavailable"))?;
            state.fixed_preferences = effective;
            state.position = Some(ReadingPosition {
                chapter: 0,
                page,
                anchor: None,
            });
            library.persist()
        });
        if let Err(error) = result {
            *library.state_mut(id).unwrap() = old;
            return Err(error);
        }
        self.record_position();
        self.show(Screen::DocumentDefaults);
        self.notice =
            Some("Document reset to page defaults; crop and annotations kept; pan kept within page bounds".into());
        Ok(())
    }

    fn folder_default_summary(&self) -> String {
        let Ok(directory) = self.current_default_directory() else {
            return "Folder defaults are available while a book in a subfolder is open.".to_owned();
        };
        let current = self
            .document_defaults
            .templates
            .directories
            .iter()
            .find(|defaults| defaults.path == directory);
        let has_reflow = current.is_some_and(|defaults| defaults.reflow.is_some());
        let has_fixed = current.is_some_and(|defaults| defaults.fixed.is_some());
        let saved = match (has_reflow, has_fixed) {
            (true, true) => "text and page defaults saved here",
            (true, false) => "text defaults saved here",
            (false, true) => "page defaults saved here",
            (false, false) => "no defaults saved here; nearest parent may apply",
        };
        let name = directory
            .file_name()
            .and_then(|name| name.to_str())
            .map(crate::library::display_filename)
            .unwrap_or_else(|| "Documents".into());
        let mut clipped: String = name.chars().take(40).collect();
        if name.chars().count() > 40 {
            clipped.push('…');
        }
        format!("Current folder: {clipped} · {saved}")
    }

    fn current_default_directory(&self) -> Result<PathBuf> {
        self.current_document()
            .and_then(|(book, _)| book.library_path().parent().map(Path::to_owned))
            .filter(|path| document_defaults::valid_directory(path))
            .ok_or_else(|| "Open a book inside a Documents folder first".into())
    }
}

fn controls(fixed: bool) -> [(Rect, Command, &'static str); 3] {
    let y = if fixed { 790 } else { 350 };
    let width = (WIDTH as i32 - 128) / 3;
    let commands = if fixed {
        [Command::SaveFixed, Command::ResetFixed, Command::ClearFixed]
    } else {
        [
            Command::SaveReflow,
            Command::ResetReflow,
            Command::ClearReflow,
        ]
    };
    std::array::from_fn(|i| {
        (
            Rect::new(48 + i as i32 * (width + 16), y, width, 108),
            commands[i],
            ["Save current", "Reset book", "Clear defaults"][i],
        )
    })
}
impl Reader {
    fn default_command_available(&self, command: Command) -> bool {
        if self.document_defaults.problem.is_some()
            && !matches!(command, Command::ResetReflow | Command::ResetFixed)
        {
            return false;
        }
        match command {
            Command::SaveReflow | Command::ResetReflow => self.active.is_some(),
            Command::SaveFixed | Command::ResetFixed => self.fixed.is_some(),
            Command::ClearReflow => self.document_defaults.templates.reflow.is_some(),
            Command::ClearFixed => self.document_defaults.templates.fixed.is_some(),
            Command::SaveFolder => {
                (self.active.is_some() || self.fixed.is_some())
                    && self.current_default_directory().is_ok()
            }
            Command::ClearFolder => {
                self.current_default_directory()
                    .ok()
                    .is_some_and(|directory| {
                        self.document_defaults
                            .templates
                            .directories
                            .iter()
                            .any(|defaults| defaults.path == directory)
                    })
            }
        }
    }
    pub(super) fn draw_document_defaults(&self, canvas: &mut Canvas) {
        canvas.fill(Rect::new(0, 0, WIDTH as i32, HEIGHT as i32), 255);
        self.navigation_layout()
            .header_action(canvas, "Document defaults", "Done");
        for fixed in [false, true] {
            let top = if fixed { 590 } else { 150 };
            canvas.text(
                Rect::new(40, top, 1184, 64),
                if fixed {
                    "Fixed-page documents"
                } else {
                    "Reflowable books"
                },
                BODY.bold(),
            );
            canvas.card(Rect::new(40, top + 80, 1184, 260));
            let summary = if fixed {
                self.document_defaults
                    .templates
                    .fixed
                    .map_or("Device page defaults".into(), |_| {
                        "Saved page defaults for new documents".into()
                    })
            } else {
                self.document_defaults
                    .templates
                    .reflow
                    .as_ref()
                    .map_or_else(
                        || "Device text defaults".into(),
                        |p| {
                            format!(
                                "Saved text defaults · {} · {}",
                                p.logical_font_size.map_or_else(
                                    || format!("{} px", p.font_size.unwrap_or(42.)),
                                    |n| format!("{n} logical")
                                ),
                                if p.scroll { "Scroll" } else { "Pages" }
                            )
                        },
                    )
            };
            canvas.text(Rect::new(64, top + 100, 1136, 80), &summary, CAPTION);
            for (rect, command, label) in controls(fixed) {
                let available = self.default_command_available(command);
                if available {
                    canvas.button(rect, label, false, false);
                } else {
                    canvas.panel(rect, 16, 2, 255);
                    canvas.text(
                        Rect::new(rect.x, rect.y + 29, rect.w, 50),
                        label,
                        BODY.center().ink(130),
                    );
                }
                let pressed = available && canvas.is_control_pressed(rect);
                canvas.icon(
                    Rect::new(rect.x + 16, rect.y + 36, 36, 36),
                    bar_icons::action_icon(&Action::DocumentDefaults(command)),
                    if pressed {
                        255
                    } else if available {
                        0
                    } else {
                        178
                    },
                );
            }
        }
        canvas.text(
            Rect::new(48, 980, 1168, 160),
            "Save current applies to new books only. Reset book applies the saved defaults to the open book. Existing reading positions and annotations stay in the book.",
            BODY.lines(3),
        );
        canvas.text(
            Rect::new(48, 1160, 1168, 126),
            "Fixed-page defaults include AutoTurn overlap and direction, but exclude crop and the current view offset. Folder defaults use the nearest parent folder and apply only to new books.",
            CAPTION.lines(3),
        );
        canvas.text(
            Rect::new(48, 1294, 1168, 48),
            &self.folder_default_summary(),
            CAPTION,
        );
        let folder_controls = [
            (
                Rect::new(48, 1352, 568, 82),
                Command::SaveFolder,
                "Save current for this folder",
            ),
            (
                Rect::new(640, 1352, 576, 82),
                Command::ClearFolder,
                "Clear this folder's defaults",
            ),
        ];
        for (rect, command, label) in folder_controls {
            let available = self.default_command_available(command);
            if available {
                canvas.button(rect, label, false, false);
            } else {
                canvas.panel(rect, 16, 2, 255);
                canvas.text(
                    Rect::new(rect.x, rect.y + 20, rect.w, 44),
                    label,
                    BODY.center().ink(130),
                );
            }
            canvas.icon(
                Rect::new(rect.x + 14, rect.y + 23, 36, 36),
                bar_icons::action_icon(&Action::DocumentDefaults(command)),
                if available { 0 } else { 178 },
            );
        }
        if let Some(message) = self
            .document_defaults
            .problem
            .as_ref()
            .or(self.notice.as_ref())
        {
            canvas.text(Rect::new(48, 1450, 1168, 150), message, CAPTION.lines(3));
        }
    }
    pub(super) fn document_defaults_input(&mut self, input: Input) -> Option<Change> {
        if self.screen != Screen::DocumentDefaults {
            return None;
        }
        let Input::Tap(x, y) = input else {
            return None;
        };
        if DONE.contains(x, y) {
            if !self.return_to_reading_menu() {
                self.show(Screen::ReadingControls);
            }
            return Some(Change::Partial);
        }
        for (rect, command, _) in [
            (
                Rect::new(48, 1352, 568, 82),
                Command::SaveFolder,
                "Save current for this folder",
            ),
            (
                Rect::new(640, 1352, 576, 82),
                Command::ClearFolder,
                "Clear this folder's defaults",
            ),
        ] {
            if rect.contains(x, y) && self.default_command_available(command) {
                return Some(match self.activate_document_defaults(command) {
                    Ok(()) => Change::Partial,
                    Err(error) => self.report(error),
                });
            }
        }
        for fixed in [false, true] {
            for (rect, command, _) in controls(fixed) {
                if rect.contains(x, y) && self.default_command_available(command) {
                    return Some(match self.activate_document_defaults(command) {
                        Ok(()) => Change::Partial,
                        Err(error) => self.report(error),
                    });
                }
            }
        }
        Some(Change::None)
    }
}
#[cfg(test)]
mod tests;
