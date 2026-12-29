//! The current book's font chooser and its source-font samples.
use super::font_defaults;
use super::font_test_document;
use super::{
    Action, BODY, BarPanel, CAPTION, Canvas, Item, Reader, Rect, Result, Rows, Screen, SystemTheme,
    TopGroup, WIDTH,
};
use primitive_app::with_storage;
use primitive_ui::{BLACK, GrayImage, HAIRLINE, PAPER};
use skrifa::{FontRef, MetadataProvider, string::StringId};
use std::fs;

const SPECIMEN_SIZE: (u32, u32) = (220, 68);
const SPECIMEN_TEXT: [&str; 12] = [
    "Aa 123",
    "أبجد",
    "日本語",
    "简体中文",
    "繁體中文",
    "가나다",
    "Аа",
    "Αα",
    "अआइ",
    "אבג",
    "ภาษาไทย",
    "Tiếng Việt",
];

#[derive(Clone, Copy)]
pub(super) struct FontChooserReturn {
    screen: Screen,
    top: bool,
    bottom: bool,
    panel: Option<BarPanel>,
    group: Option<TopGroup>,
}

impl Reader {
    pub(super) fn refresh_reading_font_choices(&mut self) -> Result<()> {
        with_storage(|| fs::create_dir_all(&self.fonts_directory))?;
        let names = crate::reading_fonts::available(&self.fonts_directory)?;
        if self.new_fonts.is_none() {
            let previous = self.font_defaults.clone();
            let new = self.font_defaults.note_installed(&names);
            if self.font_defaults != previous && self.save_font_defaults().is_err() {
                self.font_defaults = previous;
            }
            self.new_fonts = Some(new);
        }
        self.available_fonts = self.ordered_fonts(&names);
        Ok(())
    }

    /// The chooser's order with newly installed fonts first.
    pub(super) fn ordered_fonts(&self, names: &[String]) -> Vec<String> {
        let ordered = font_defaults::ordered(
            names,
            self.font_defaults.recent(),
            self.font_defaults.font_menu_sort_by_recent(),
        );
        match &self.new_fonts {
            Some(new) if !new.is_empty() => font_defaults::new_first(ordered, new),
            _ => ordered,
        }
    }

    pub(super) fn open_font_chooser(&mut self) -> Result<()> {
        self.refresh_reading_font_choices()?;
        let origin = self.font_chooser_return.unwrap_or(FontChooserReturn {
            screen: self.screen,
            top: self.reading_top,
            bottom: self.reading_bottom,
            panel: self.reading_panel,
            group: self.top_group,
        });
        self.show(Screen::ReadingFonts);
        self.font_chooser_return = Some(origin);
        let selected = self
            .selected_reading_font()
            .and_then(|selected| {
                self.available_fonts
                    .iter()
                    .position(|file| file == selected)
            })
            .map_or(0, |index| index + 1);
        self.focus_reading_list(selected);
        Ok(())
    }

    pub(super) fn close_font_chooser(&mut self) {
        if let Some(origin) = self.font_chooser_return.take() {
            self.show(origin.screen);
            self.reading_top = origin.top;
            self.reading_bottom = origin.bottom;
            self.reading_panel = origin.panel;
            self.top_group = origin.group;
        } else {
            self.show(Screen::Typography);
        }
    }

    pub(super) fn selected_reading_font(&self) -> Option<&str> {
        self.library
            .state(self.open_book_id()?)?
            .preferences
            .font_file
            .as_deref()
    }

    fn font_label(&self, reference: &str) -> String {
        let label = crate::reading_fonts::label(&self.fonts_directory, reference);
        if self
            .new_fonts
            .as_ref()
            .is_some_and(|new| new.contains(reference))
        {
            let new = self.controls.interface_language.reading_font_text("New");
            format!("{label} · {new}")
        } else {
            label
        }
    }

    pub(super) fn reading_font_rows(&self) -> Vec<Item> {
        let language = self.controls.interface_language;
        let mut items = vec![Item::new(
            language.reading_font_text("Device fonts"),
            Action::SetFont(None),
        )];
        items.extend(self.available_fonts.iter().map(|filename| {
            Item::new(
                self.font_label(filename),
                Action::SetFont(Some(filename.clone())),
            )
        }));
        items.push(
            Item::new(language.reading_font_text("Fallback font"), Action::Heading)
                .detail(language.reading_font_text("Used for characters the book's font lacks")),
        );
        items.push(
            Item::new(
                language.reading_font_text("Off"),
                Action::SetFallbackFont(None),
            )
            .detail(if self.fallback_font_file.is_none() {
                "Selected"
            } else {
                ""
            }),
        );
        items.extend(self.available_fonts.iter().map(|filename| {
            Item::new(
                self.font_label(filename),
                Action::SetFallbackFont(Some(filename.clone())),
            )
            .detail(if self.fallback_font_file.as_deref() == Some(filename) {
                "Selected"
            } else {
                ""
            })
        }));
        items.push(
            Item::new(language.reading_font_text("Font roles"), Action::Heading)
                .detail(language.reading_font_text("Tap to choose the next font")),
        );
        for role in font_defaults::Role::ALL {
            let current = self
                .font_defaults
                .get(role)
                .map(|file| self.font_label(file))
                .unwrap_or_else(|| "Off".to_owned());
            items.push(
                Item::new(
                    language.reading_font_text(role.title()),
                    Action::CycleFontRole(role),
                )
                .detail(current),
            );
            // KOReader's per-book choice (Font-family fonts, tap for this book).
            if let Some(state) = self.open_book_id().and_then(|id| self.library.state(id)) {
                let detail = match state.font_family_fonts.get(role.key()) {
                    None => language.reading_font_text("Default").to_owned(),
                    Some(None) => language.reading_font_text("Off for this book").to_owned(),
                    Some(Some(file)) => self.font_label(file),
                };
                items.push(
                    Item::new(
                        format!(
                            "{} · {}",
                            language.reading_font_text(role.title()),
                            language.reading_font_text("this book")
                        ),
                        Action::CycleBookFontRole(role),
                    )
                    .detail(detail),
                );
            }
        }
        items.push(
            Item::new(
                language.reading_font_text("Adjust fallback font sizes"),
                Action::ToggleFallbackFontSizeAdjust,
            )
            .detail(if self.font_defaults.fallback_size_adjust() {
                language.reading_font_text("On · match lowercase x-height")
            } else {
                language.reading_font_text("Off")
            }),
        );
        items.push(
            Item::new(
                language.reading_font_text("Monospace font scaling"),
                Action::Show(Screen::NumberingValue(
                    super::character_page_settings::NumberField::MonospaceScaling,
                )),
            )
            .detail(format!("{}%", self.font_defaults.monospace_scaling())),
        );
        items.push(
            Item::new(
                language.reading_font_text("Ignore publisher font names"),
                Action::ToggleIgnorePublisherFontNames,
            )
            .detail(if self.font_defaults.ignore_publisher_font_names() {
                language.reading_font_text("On · use generic family choices")
            } else {
                language.reading_font_text("Off")
            }),
        );
        items.push(
            Item::new(
                language.reading_font_text("Use additional fallback fonts"),
                Action::ToggleAdditionalFallbacks,
            )
            .detail(if self.font_defaults.additional_fallbacks_enabled() {
                language.reading_font_text("On")
            } else {
                language.reading_font_text("Off")
            }),
        );
        items.push(
            Item::new(
                language.reading_font_text("Additional fallback fonts"),
                Action::Heading,
            )
            .detail(
                language.reading_font_text("Tap to add or remove. Selected order sets priority."),
            ),
        );
        items.extend(self.available_fonts.iter().map(|filename| {
            let index = self
                .font_defaults
                .additional_fallbacks()
                .iter()
                .position(|selected| selected == filename);
            Item::new(
                self.font_label(filename),
                Action::ToggleAdditionalFallbackFont(filename.clone()),
            )
            .detail(if self.font_defaults.additional_fallbacks_enabled() {
                index.map_or_else(
                    || language.reading_font_text("Off").to_owned(),
                    |index| format!("{} {}", language.reading_font_text("Fallback"), index + 1),
                )
            } else {
                index.map_or_else(
                    || language.reading_font_text("Off").to_owned(),
                    |index| {
                        format!(
                            "{} {} · paused",
                            language.reading_font_text("Fallback"),
                            index + 1
                        )
                    },
                )
            })
        }));
        items.push(Item::new(
            language.reading_font_text("Font menu preferences"),
            Action::Heading,
        ));
        items.push(
            Item::new(
                language.reading_font_text("Sort by recently selected"),
                Action::ToggleFontMenuSortByRecent,
            )
            .detail(if self.font_defaults.font_menu_sort_by_recent() {
                language.reading_font_text("On")
            } else {
                language.reading_font_text("Off · alphabetical")
            }),
        );
        if self.font_defaults.font_menu_sort_by_recent() {
            items.push(Item::new(
                language.reading_font_text("Clear recently selected fonts"),
                Action::ClearRecentFonts,
            ));
        }
        items.push(
            Item::new(
                language.reading_font_text("Show font names in their own face"),
                Action::ToggleFontMenuUseFontFace,
            )
            .detail(if self.font_defaults.font_menu_use_font_face() {
                language.reading_font_text("On")
            } else {
                language.reading_font_text("Off")
            }),
        );
        items.push(
            Item::new(
                language.reading_font_text("Font test"),
                Action::Show(Screen::FontTest),
            )
            .detail(language.reading_font_text("Check script coverage and glyph shape")),
        );
        items.push(
            Item::new(
                language.reading_font_text("Generate and open font test document"),
                Action::GenerateFontTestDocument,
            )
            .detail(
                language.reading_font_text("Uses reader/data/font-test-sample.html when present"),
            ),
        );
        items.push(
            Item::new(
                language.reading_font_text("Add more fonts"),
                Action::Heading,
            )
            .detail(language.reading_font_text("Copy fonts to reader/data/fonts or a subfolder")),
        );
        items
    }

    pub(super) fn generate_font_test_document(&mut self) -> Result<()> {
        self.refresh_reading_font_choices()?;
        let mut faces = self
            .fonts
            .iter()
            .filter_map(|path| font_test_document::FontFace::from_path(None, path, 0))
            .collect::<Vec<_>>();
        faces.extend(self.available_fonts.iter().filter_map(|reference| {
            font_test_document::FontFace::from_reference(
                &self.fonts_directory,
                reference,
                self.font_label(reference),
            )
        }));
        let data = self
            .font_defaults_path
            .parent()
            .unwrap_or_else(|| self.library.documents_path());
        let generated = font_test_document::generate(self.library.documents_path(), data, &faces)?;
        self.open_path(&generated)
    }

    pub(super) fn font_test_rows(&self) -> Vec<Item> {
        if self.font_test_font.is_none() {
            let language = self.controls.interface_language;
            let mut items = vec![
                Item::new(
                    language.reading_font_text("Device fonts"),
                    Action::PreviewFontTest(usize::MAX),
                )
                .detail(language.reading_font_text("Check script coverage and glyph shape")),
            ];
            items.extend(
                self.available_fonts
                    .iter()
                    .enumerate()
                    .map(|(index, filename)| {
                        Item::new(self.font_label(filename), Action::PreviewFontTest(index)).detail(
                            language.reading_font_text("Check script coverage and glyph shape"),
                        )
                    }),
            );
            return items;
        }

        self.font_test_sample_rows()
    }

    pub(super) fn font_test_sample_rows(&self) -> Vec<Item> {
        [
            (
                "Latin",
                "The quick brown fox jumps over the lazy dog. 0123456789 Àéñ ø æ ß",
            ),
            ("Greek · Cyrillic", "Ελληνικά: Καλημέρα · Русский: Привет"),
            ("Arabic · Hebrew", "العَرَبِيَّةُ · עברית — שלום עולם"),
            ("Devanagari", "हिन्दी: नमस्ते दुनिया · क्ष त्र ज्ञ"),
            ("Japanese", "日本語：ひらがな・カタカナ・漢字"),
            ("Simplified Chinese", "简体中文：天地玄黄，宇宙洪荒。"),
            ("Traditional Chinese", "繁體中文：天地玄黃，宇宙洪荒。"),
            ("Korean", "한국어: 바른 글꼴과 한글 조합 테스트"),
            (
                "Thai · Vietnamese",
                "ภาษาไทย: ภาษาและการอ่าน · Tiếng Việt: ă â ê ô ơ ư đ",
            ),
            ("Math · punctuation", "∑ ∫ ∞ ≠ ≤ ≥ → × “quotes” — ellipsis…"),
        ]
        .into_iter()
        .map(|(title, sample)| Item::new(title, Action::Heading).detail(sample))
        .collect()
    }

    pub(super) fn draw_reading_font_rows(
        &self,
        canvas: &mut Canvas,
        group: &Rows<'_>,
        items: &[Item],
    ) {
        if items.is_empty() {
            return;
        }
        let appearance = self
            .system_theme
            .as_ref()
            .map(SystemTheme::dark)
            .or(self.controls.palette.inverted())
            .unwrap_or(false);
        let fonts: Vec<_> = self
            .fonts
            .iter()
            .map(|path| path.display().to_string())
            .collect();
        let language = self.controls.interface_language;
        let selected = self.selected_reading_font();
        canvas.fill(
            Rect::new(group.bounds.x, group.bounds.y, group.bounds.w, 2),
            primitive_ui::HAIRLINE,
        );
        for (index, item) in items.iter().enumerate() {
            let Some(rect) = group.row_rect(index) else {
                continue;
            };
            let pressed =
                !matches!(item.action, Action::Heading) && canvas.control_pressed(rect, false);
            if pressed {
                canvas.panel(rect.inset(6), 16, 2, BLACK);
            }
            let ink = if pressed { PAPER } else { BLACK };
            let detail_ink = if pressed { PAPER } else { 85 };
            let mut detail = item.detail.clone();
            let preview = match &item.action {
                Action::SetFont(Some(filename)) => {
                    let preview = self.typeface_preview(filename, &fonts, pressed, appearance);
                    let description = if preview.is_some() {
                        filename.as_str()
                    } else {
                        language.reading_font_text("Preview unavailable")
                    };
                    detail = Some(if selected == Some(filename.as_str()) {
                        format!("{} · {description}", language.reading_font_text("Selected"))
                    } else {
                        description.to_owned()
                    });
                    preview
                }
                Action::SetFont(None) if selected.is_none() => {
                    detail = Some(language.reading_font_text("Selected").into());
                    None
                }
                _ => None,
            };
            let title = preview
                .as_ref()
                .map_or(item.title.as_str(), |(title, _)| title.as_str());
            let title_width = if matches!(item.action, Action::SetFont(Some(_))) {
                rect.w - 350
            } else {
                rect.w - 64
            };
            let title_y = rect.y + if detail.is_some() { 15 } else { 33 };
            let title_rect = Rect::new(rect.x + 32, title_y, title_width, 52);
            if let Action::SetFont(Some(filename)) = &item.action
                && self.font_defaults.font_menu_use_font_face()
            {
                let _ = crate::reading_fonts::with_render_file(
                    &self.fonts_directory,
                    filename,
                    |path| {
                        if let Some(path) = path.to_str() {
                            let _ = with_storage(|| {
                                canvas.text_with_font_file(title_rect, title, BODY.ink(ink), path);
                                Ok::<(), std::io::Error>(())
                            });
                        }
                    },
                );
            } else {
                canvas.text(title_rect, title, BODY.bold().ink(ink));
            }
            if let Some(detail) = detail {
                canvas.text(
                    Rect::new(rect.x + 32, title_y + 51, title_width, 38),
                    &detail,
                    CAPTION.ink(detail_ink),
                );
            }
            if let Some((_, specimen)) = preview {
                canvas.picture(
                    Rect::new(
                        rect.right() - specimen.width as i32 - 45,
                        rect.y + 24,
                        specimen.width as i32,
                        specimen.height as i32,
                    ),
                    specimen,
                );
            }
            if index + 1 < items.len() {
                canvas.fill(
                    Rect::new(rect.x + 32, rect.bottom() - 2, rect.w - 64, 2),
                    HAIRLINE,
                );
            }
        }
    }

    pub(super) fn draw_font_test_rows(
        &self,
        canvas: &mut Canvas,
        group: &Rows<'_>,
        items: &[Item],
    ) {
        canvas.fill(
            Rect::new(group.bounds.x, group.bounds.y, group.bounds.w, 2),
            primitive_ui::HAIRLINE,
        );
        if self.font_test_font.is_none() {
            let appearance = self
                .system_theme
                .as_ref()
                .map(SystemTheme::dark)
                .or(self.controls.palette.inverted())
                .unwrap_or(false);
            let fonts: Vec<_> = self
                .fonts
                .iter()
                .map(|path| path.display().to_string())
                .collect();
            for (index, item) in items.iter().enumerate() {
                let Some(rect) = group.row_rect(index) else {
                    continue;
                };
                let pressed = canvas.control_pressed(rect, false);
                let ink = if pressed { PAPER } else { BLACK };
                let detail_ink = if pressed { PAPER } else { 85 };
                let title_y = rect.y + if item.detail.is_some() { 15 } else { 33 };
                canvas.text(
                    Rect::new(rect.x + 32, title_y, rect.w - 350, 52),
                    &item.title,
                    BODY.bold().ink(ink),
                );
                if let Some(detail) = &item.detail {
                    canvas.text(
                        Rect::new(rect.x + 32, title_y + 51, rect.w - 350, 38),
                        detail,
                        CAPTION.ink(detail_ink),
                    );
                }
                if let Action::PreviewFontTest(font_index) = &item.action {
                    if *font_index != usize::MAX
                        && let Some(filename) = self.available_fonts.get(*font_index)
                        && let Some((_, specimen)) =
                            self.typeface_preview(filename, &fonts, pressed, appearance)
                    {
                        canvas.picture(
                            Rect::new(
                                rect.right() - specimen.width as i32 - 45,
                                rect.y + 24,
                                specimen.width as i32,
                                specimen.height as i32,
                            ),
                            specimen,
                        );
                    }
                }
                if index + 1 < items.len() {
                    canvas.fill(
                        Rect::new(rect.x + 32, rect.bottom() - 2, rect.w - 64, 2),
                        HAIRLINE,
                    );
                }
            }
            return;
        }
        let selected = self
            .font_test_font
            .filter(|index| *index != usize::MAX)
            .and_then(|index| self.available_fonts.get(index))
            .map(String::as_str);
        let fallback = if self.font_test_font == Some(usize::MAX) {
            self.fonts_for(None)
                .ok()
                .and_then(|fonts| fonts.into_iter().next())
        } else if let Some(filename) = selected {
            crate::reading_fonts::resolve(&self.fonts_directory, filename).ok()
        } else {
            self.selected_reading_font()
                .and_then(|filename| {
                    crate::reading_fonts::resolve(&self.fonts_directory, filename).ok()
                })
                .or_else(|| {
                    self.fonts_for(None)
                        .ok()
                        .and_then(|fonts| fonts.into_iter().next())
                })
        };
        for (index, item) in items.iter().enumerate() {
            let Some(rect) = group.row_rect(index) else {
                continue;
            };
            canvas.text(
                Rect::new(rect.x + 32, rect.y + 8, rect.w - 64, 34),
                &item.title,
                CAPTION.bold().ink(85),
            );
            if let Some(sample) = item.detail.as_deref() {
                let sample_rect = Rect::new(rect.x + 32, rect.y + 42, rect.w - 64, rect.h - 48);
                if let Some(reference) = selected {
                    let _ = crate::reading_fonts::with_render_file(
                        &self.fonts_directory,
                        reference,
                        |path| {
                            if let Some(path) = path.to_str() {
                                let _ = with_storage(|| {
                                    canvas.text_with_font_file(
                                        sample_rect,
                                        sample,
                                        BODY.ink(BLACK),
                                        path,
                                    );
                                    Ok::<(), std::io::Error>(())
                                });
                            }
                        },
                    );
                } else if let Some(path) = fallback.as_deref().and_then(|path| path.to_str()) {
                    let _ = with_storage(|| {
                        canvas.text_with_font_file(sample_rect, sample, BODY.ink(BLACK), path);
                        Ok::<(), std::io::Error>(())
                    });
                } else {
                    canvas.text(sample_rect, sample, BODY.ink(BLACK));
                }
            }
            if index + 1 < items.len() {
                canvas.fill(
                    Rect::new(rect.x + 32, rect.bottom() - 2, rect.w - 64, 2),
                    HAIRLINE,
                );
            }
        }
    }

    fn typeface_preview(
        &self,
        filename: &str,
        ui_fonts: &[String],
        pressed: bool,
        dark: bool,
    ) -> Option<(String, GrayImage)> {
        let path = crate::reading_fonts::resolve(&self.fonts_directory, filename).ok()?;
        let (title, specimen) = with_storage(|| {
            let data = fs::read(&path)?;
            let face = FontRef::from_index(
                &data,
                crate::reading_fonts::face_index(filename).unwrap_or(0),
            )
            .map_err(std::io::Error::other)?;
            let title = face
                .localized_strings(StringId::FULL_NAME)
                .english_or_first()
                .map(|name| {
                    name.to_string()
                        .chars()
                        .filter(|ch| !ch.is_control())
                        .take(128)
                        .collect::<String>()
                })
                .filter(|name| !name.trim().is_empty())
                .unwrap_or_else(|| filename.to_owned());
            let chars = face.charmap();
            let specimen = SPECIMEN_TEXT
                .into_iter()
                .find(|text| text.chars().all(|ch| ch == ' ' || chars.map(ch).is_some()))
                .map(str::to_owned)
                .unwrap_or_else(|| {
                    chars
                        .mappings()
                        .filter_map(|(codepoint, _)| char::from_u32(codepoint))
                        .filter(|ch| !ch.is_control() && !ch.is_whitespace())
                        .take(8)
                        .collect()
                });
            if specimen.is_empty() {
                return Err(std::io::Error::other("Font has no characters to preview"));
            }
            Ok((title, specimen))
        })
        .ok()?;
        // The shared canvas caches fonts it registers. A small per-file canvas
        // bounds the preview to one user font and leaves the reader canvas's cache untouched.
        let (width, height) = SPECIMEN_SIZE;
        let mut preview = Canvas::new_viewport(width, height, WIDTH, ui_fonts).ok()?;
        preview.begin();
        let rect = preview.bounds();
        if pressed {
            preview.fill(rect, BLACK);
        }
        crate::reading_fonts::with_render_file(&self.fonts_directory, filename, |path| {
            let Some(path) = path.to_str() else {
                return Err(std::io::Error::other("Font path is unavailable"));
            };
            with_storage(|| {
                preview.text_with_font_file(
                    rect,
                    &specimen,
                    BODY.center().ink(if pressed { PAPER } else { BLACK }),
                    path,
                );
                Ok(())
            })
        })
        .ok()?
        .ok()?;
        let pixels = preview.finish(dark);
        Some((
            title,
            GrayImage {
                width,
                height,
                pixels,
            },
        ))
    }
}

#[cfg(test)]
mod tests;
