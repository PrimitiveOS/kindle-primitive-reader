//! Edit a book's personal rating and short review from Book details.
use super::{Change, Reader, Rect, Screen, read_import_file};
use crate::library::MAX_NOTE_BYTES;
use primitive_app::App;
use primitive_ui::{CAPTION, Canvas, Input, TextStyle, editor::Multiline, keyboard_key};
use std::fs;

const COLUMNS: usize = 40;
const LINE_HEIGHT: i32 = 48;
const STAR_Y: i32 = 170;
const INSTRUCTIONS: Rect = Rect::new(40, 266, 1184, 50);
const CANCEL: Rect = Rect::new(40, 320, 566, 82);
const SAVE: Rect = Rect::new(658, 320, 566, 82);
const LABEL: Rect = Rect::new(40, 366, 1184, 52);

pub(super) struct Draft {
    book: u64,
    rating: Option<u8>,
    editor: Multiline,
}

impl Reader {
    pub(super) fn open_book_review(&mut self) -> crate::Result<()> {
        let book = self.book_details.as_ref().ok_or("Choose a book first")?.id;
        let state = self.library.state(book);
        let rating = state.and_then(|state| state.rating);
        let review = state
            .and_then(|state| state.review.as_deref())
            .unwrap_or("")
            .to_owned();
        let mut editor = Multiline::new(&review, MAX_NOTE_BYTES);
        editor.editor.caret = editor.editor.text.len();
        let keyboard_y = self.navigation_layout().keyboard().keyboard_area().y;
        let rows = ((keyboard_y - 478) / LINE_HEIGHT).max(1) as usize;
        editor.show_caret(COLUMNS, rows);
        self.book_review_draft = Some(Draft {
            book,
            rating,
            editor,
        });
        self.show(Screen::BookReviewEdit);
        Ok(())
    }

    pub(super) fn draw_book_review(&self, canvas: &mut Canvas) {
        if self.screen != Screen::BookReviewEdit {
            return;
        }
        let Some(draft) = &self.book_review_draft else {
            return;
        };
        let layout = self.navigation_layout();
        let keyboard = layout.keyboard();
        let keyboard_y = keyboard.keyboard_area().y;
        canvas.popup(Rect::new(24, 24, layout.width - 48, keyboard_y - 36));
        layout.header_action(
            canvas,
            self.controls
                .interface_language
                .book_review_text("Book rating and review"),
            self.controls.interface_language.book_review_text("Back"),
        );

        let gap = 12;
        let width = ((layout.width - 80 - gap * 4) / 5).max(1);
        for rating in 1..=5 {
            let index = i32::from(rating - 1);
            let rect =
                layout.chrome_horizontal(Rect::new(40 + index * (width + gap), STAR_Y, width, 78));
            let selected = draft.rating == Some(rating);
            canvas.button(rect, &format!("{rating} ★"), selected, false);
        }
        canvas.text(
            layout.chrome_horizontal(INSTRUCTIONS),
            self.controls
                .interface_language
                .book_review_text("Tap a selected star again to clear the rating."),
            if layout.chrome_is_rtl() {
                CAPTION.right()
            } else {
                CAPTION
            },
        );
        canvas.button(
            layout.chrome_horizontal(CANCEL),
            self.controls.interface_language.book_review_text("Cancel"),
            false,
            false,
        );
        canvas.button(
            layout.chrome_horizontal(SAVE),
            self.controls.interface_language.book_review_text("Save"),
            true,
            false,
        );
        canvas.text(
            layout.chrome_horizontal(LABEL),
            self.controls.interface_language.book_review_text("Review"),
            if layout.chrome_is_rtl() {
                TextStyle::new(34).bold().right()
            } else {
                TextStyle::new(34).bold()
            },
        );
        let area = review_area(layout.width, keyboard_y);
        canvas.panel(area.inset(-6), 8, 1, 255);
        draft.editor.draw(canvas, area, COLUMNS, LINE_HEIGHT, 28);
        canvas.keyboard(
            draft.editor.editor.layer,
            self.controls.interface_language.bookmark_text("New line"),
            None,
        );
    }

    pub(super) fn book_review_input(&mut self, input: Input) -> Option<Change> {
        if self.screen != Screen::BookReviewEdit {
            return None;
        }
        if matches!(input, Input::Sleep | Input::Wake) {
            return None;
        }
        let layout = self.navigation_layout();
        let keyboard = layout.keyboard();
        let area = review_area(layout.width, keyboard.keyboard_area().y);
        let rows = (area.h / LINE_HEIGHT).max(1) as usize;
        if let Input::Tap(x, y) = input {
            if layout.back().contains(x, y) || layout.chrome_horizontal(CANCEL).contains(x, y) {
                self.book_review_draft = None;
                self.show(Screen::BookDetails);
                return Some(Change::Partial);
            }
            if layout.chrome_horizontal(SAVE).contains(x, y) {
                return Some(self.save_book_review());
            }
        }
        let draft = self.book_review_draft.as_mut()?;
        match input {
            Input::PageForward => draft.editor.page(1, COLUMNS, rows),
            Input::PageBack => draft.editor.page(-1, COLUMNS, rows),
            Input::Swipe { dy, .. } if dy.abs() > 60. => {
                draft
                    .editor
                    .page(if dy < 0. { 1 } else { -1 }, COLUMNS, rows)
            }
            Input::Tap(x, y) => {
                let gap = 12;
                let width = ((layout.width - 80 - gap * 4) / 5).max(1);
                for rating in 1..=5 {
                    let index = i32::from(rating - 1);
                    let rect = layout.chrome_horizontal(Rect::new(
                        40 + index * (width + gap),
                        STAR_Y,
                        width,
                        78,
                    ));
                    if rect.contains(x, y) {
                        draft.rating = (draft.rating != Some(rating)).then_some(rating);
                        return Some(Change::Partial);
                    }
                }
                if area.contains(x, y) {
                    draft.editor.place(
                        ((y - area.y as f32) / LINE_HEIGHT as f32) as usize,
                        ((x - area.x as f32) / 18.) as usize,
                        COLUMNS,
                    );
                } else if let Some(key) = keyboard_key(
                    &keyboard,
                    &draft.editor.editor,
                    self.controls.interface_language.bookmark_text("New line"),
                    x,
                    y,
                ) {
                    draft.editor.press(key);
                    draft.editor.show_caret(COLUMNS, rows);
                } else {
                    return Some(Change::None);
                }
            }
            _ => return Some(Change::None),
        }
        Some(Change::Partial)
    }

    fn save_book_review(&mut self) -> Change {
        let Some(draft) = self.book_review_draft.take() else {
            return self.report(
                self.controls
                    .interface_language
                    .book_review_text("Open the book review editor first"),
            );
        };
        let review = draft.editor.editor.string();
        if review.len() > MAX_NOTE_BYTES {
            self.book_review_draft = Some(draft);
            return self.report(
                self.controls
                    .interface_language
                    .book_review_text("The review exceeds the saved note size limit"),
            );
        }
        let review = (!review.trim().is_empty()).then_some(review);
        if self.library.state(draft.book).is_none() {
            let Some(entry) = self
                .book_details
                .as_ref()
                .filter(|details| details.id == draft.book)
                .map(|details| details.entry.clone())
            else {
                self.book_review_draft = Some(draft);
                return self.report(
                    self.controls
                        .interface_language
                        .book_review_text("Book details are no longer available"),
                );
            };
            self.library.track(&entry, draft.book);
        }
        let Some(state) = self.library.state_mut(draft.book) else {
            self.book_review_draft = Some(draft);
            return self.report(
                self.controls
                    .interface_language
                    .book_review_text("Book state unavailable"),
            );
        };
        state.rating = draft.rating;
        state.review = review;
        self.mark_dirty();
        self.show(Screen::BookDetails);
        Change::Partial
    }

    pub(super) fn export_koreader_metadata(&mut self) -> crate::Result<()> {
        let book = self.book_details.as_ref().ok_or("Choose a book first")?;
        let id = book.id;
        let source = book.entry.path.clone();
        let format = book.entry.format;
        let extension = source
            .extension()
            .and_then(|extension| extension.to_str())
            .filter(|extension| !extension.is_empty() && extension.len() <= 16)
            .ok_or("This book has no supported sidecar extension")?;
        let stem = source
            .file_stem()
            .and_then(|stem| stem.to_str())
            .filter(|stem| {
                !stem.is_empty()
                    && stem.len() <= 200
                    && !stem.chars().any(char::is_control)
                    && !matches!(*stem, "." | "..")
            })
            .ok_or("This book has no safe sidecar name")?;
        let state = self
            .library
            .state(id)
            .cloned()
            .ok_or("Book data is unavailable")?;
        let summary = crate::koreader_sidecar::SidecarSummary {
            rating: state.rating,
            note: state.review.clone(),
            status: state.explicit_status(),
        };
        let properties = state.imported_document_properties.clone();
        let absolute = self.library.absolute_path(&source)?;
        let checksum = primitive_app::with_storage(|| {
            let mut file = fs::File::open(&absolute)?;
            crate::koreader_sidecar::partial_md5(&mut file).map_err(std::io::Error::other)
        })?;
        let needs_epub_pointer = format == crate::library::DocumentFormat::Epub
            && (state
                .custom_contents
                .entries()
                .iter()
                .any(|entry| entry.position.anchor.is_some())
                || state
                    .hidden_flows
                    .points()
                    .iter()
                    .any(|point| point.position.anchor.is_some()));
        let mut epub_book = if needs_epub_pointer {
            Some(primitive_app::with_storage(|| {
                crate::epub::Book::open(&absolute).map_err(std::io::Error::other)
            })?)
        } else {
            None
        };
        let device_settings = self.device_reading_settings();
        let reading_settings = state.preferences.apply_to(device_settings);
        let fixed = state.fixed_preferences;
        let (fixed_zoom_mode, fixed_zoom_factor) = if is_fixed_format(format) {
            if let Some(tile) = fixed.tile_zoom {
                (
                    Some(match tile.axis {
                        crate::library::FixedTileAxis::Columns => {
                            crate::koreader_sidecar::SidecarZoomMode::Columns
                        }
                        crate::library::FixedTileAxis::Rows => {
                            crate::koreader_sidecar::SidecarZoomMode::Rows
                        }
                    }),
                    Some(f64::from(tile.width_factor)),
                )
            } else if fixed.manual_zoom {
                (
                    Some(crate::koreader_sidecar::SidecarZoomMode::Manual),
                    Some(f64::from(fixed.zoom_factor_hundredths.unwrap_or(150)) / 100.0),
                )
            } else if let Some(fit) = fixed.content_fit {
                (
                    Some(match fit {
                        crate::library::FixedContentFit::Full => {
                            crate::koreader_sidecar::SidecarZoomMode::Content
                        }
                        crate::library::FixedContentFit::Width => {
                            crate::koreader_sidecar::SidecarZoomMode::ContentWidth
                        }
                        crate::library::FixedContentFit::Height => {
                            crate::koreader_sidecar::SidecarZoomMode::ContentHeight
                        }
                    }),
                    None,
                )
            } else if fixed.width_fit {
                (
                    Some(crate::koreader_sidecar::SidecarZoomMode::PageWidth),
                    None,
                )
            } else if fixed.height_fit {
                (
                    Some(crate::koreader_sidecar::SidecarZoomMode::PageHeight),
                    None,
                )
            } else {
                (None, None)
            }
        } else {
            (None, None)
        };
        let short_edge = device_settings.width.min(device_settings.height);
        let horizontal_margins_configured = state.preferences.margin.is_some()
            || state.preferences.margin_sides.is_some()
            || state.preferences.margin_left.is_some()
            || state.preferences.margin_right.is_some();
        let vertical_margins_configured =
            state.preferences.margin_top.is_some() || state.preferences.margin_bottom.is_some();
        let mut settings = crate::koreader_sidecar::SidecarReaderSettings {
            partial_md5_checksum: Some(checksum),
            handmade_toc: Some(
                state
                    .custom_contents
                    .entries()
                    .iter()
                    .map(|entry| {
                        let (page, xpointer) =
                            export_sidecar_position(format, &entry.position, &mut epub_book)?;
                        Ok(crate::koreader_sidecar::HandmadeTocEntry {
                            title: entry.label.clone(),
                            page,
                            xpointer,
                        })
                    })
                    .collect::<crate::Result<Vec<_>>>()?,
            ),
            handmade_flow_points: Some(
                state
                    .hidden_flows
                    .points()
                    .iter()
                    .map(|point| {
                        let (page, xpointer) =
                            export_sidecar_position(format, &point.position, &mut epub_book)?;
                        Ok(crate::koreader_sidecar::HandmadeFlowPoint {
                            hidden: point.hidden,
                            page,
                            xpointer,
                        })
                    })
                    .collect::<crate::Result<Vec<_>>>()?,
            ),
            handmade_toc_enabled: Some(state.custom_contents.enabled),
            handmade_toc_edit_enabled: Some(state.custom_contents.editing),
            handmade_flows_enabled: Some(state.hidden_flows.enabled),
            handmade_flows_edit_enabled: Some(state.hidden_flows.editing),
            disable_fuzzy_search: match state.dictionary_fuzzy_search {
                crate::library::DictionaryFuzzySearch::Enabled => Some(false),
                crate::library::DictionaryFuzzySearch::Disabled => Some(true),
                crate::library::DictionaryFuzzySearch::Legacy
                | crate::library::DictionaryFuzzySearch::Inherit => None,
            },
            wikipedia_language: state.wikipedia_language.clone(),
            font_size: state.preferences.logical_font_size,
            line_spacing: state.preferences.line_spacing_percent,
            font_base_weight: state.preferences.font_weight_delta.map(f64::from),
            font_kerning: state.preferences.saved_font_kerning_mode(),
            font_hinting: (state.preferences.font_hinting != crate::FontHinting::Off)
                .then_some(state.preferences.font_hinting),
            word_spacing: state.preferences.percent_word_spacing,
            word_expansion: state.preferences.word_expansion,
            cjk_width_scaling: state
                .preferences
                .cjk_width_percent
                .filter(|&scaling| scaling != 100),
            font_gamma: state.preferences.font_gamma_index,
            publisher_styles: state.preferences.publisher_styles,
            embedded_fonts: state.preferences.embedded_fonts,
            smooth_images: state.preferences.smooth_images,
            invert_night_images: Some(state.preferences.invert_night_images),
            scroll: if is_fixed_format(format) {
                fixed.continuous.then_some(true)
            } else {
                state.preferences.scroll.then_some(true)
            },
            visible_pages: state.preferences.facing_pages.then_some(2),
            render_dpi: state.preferences.render_dpi,
            publisher_render_mode: state
                .preferences
                .publisher_render_mode
                .filter(|mode| *mode != crate::PublisherRenderMode::Reader),
            horizontal_margins: if horizontal_margins_configured {
                Some([
                    crate::koreader_sidecar::pixels_to_koreader_margin_units(
                        reading_settings.left_margin(),
                        short_edge,
                    )
                    .ok_or("The book's horizontal margins exceed KOReader's 140-unit limit")?,
                    crate::koreader_sidecar::pixels_to_koreader_margin_units(
                        reading_settings.right_margin(),
                        short_edge,
                    )
                    .ok_or("The book's horizontal margins exceed KOReader's 140-unit limit")?,
                ])
            } else {
                None
            },
            top_margin: if state.preferences.margin_top.is_some() {
                Some(
                    crate::koreader_sidecar::pixels_to_koreader_margin_units(
                        reading_settings
                            .margin_top
                            .unwrap_or(reading_settings.margin),
                        short_edge,
                    )
                    .ok_or("The book's top margin exceeds KOReader's 140-unit limit")?,
                )
            } else {
                None
            },
            bottom_margin: if state.preferences.margin_bottom.is_some() {
                Some(
                    crate::koreader_sidecar::pixels_to_koreader_margin_units(
                        reading_settings
                            .margin_bottom
                            .unwrap_or(reading_settings.margin),
                        short_edge,
                    )
                    .ok_or("The book's bottom margin exceeds KOReader's 140-unit limit")?,
                )
            } else {
                None
            },
            sync_vertical_margins: (vertical_margins_configured
                || state.preferences.link_vertical_margins)
                .then_some(state.preferences.link_vertical_margins),
            top_status_header: state.top_status_header,
            txt_auto_detect_layout: (format == crate::library::DocumentFormat::Text)
                .then_some(state.preferences.auto_detect_txt_layout)
                .flatten(),
            legacy_base_stylesheet: state.preferences.base_stylesheet.filter(|style| {
                matches!(
                    style,
                    crate::BaseStylesheet::LegacyChm
                        | crate::BaseStylesheet::LegacyCr3
                        | crate::BaseStylesheet::LegacyDoc
                        | crate::BaseStylesheet::LegacyDictionary
                        | crate::BaseStylesheet::LegacyHtml
                        | crate::BaseStylesheet::LegacyRtf
                        | crate::BaseStylesheet::LegacyTxt
                )
            }),
            text_lang: state.preferences.typography_language.clone().map(Some),
            text_lang_embedded_langs: state.preferences.respect_embedded_languages,
            hyphenation: (state.preferences.automatic_hyphenation.is_some()
                || state.preferences.disable_soft_hyphens
                || state.preferences.algorithmic_hyphenation == Some(true))
            .then_some(!state.preferences.disable_soft_hyphens),
            hyph_trust_soft_hyphens: state.preferences.trust_soft_hyphens,
            hyph_soft_hyphens_only: state.preferences.automatic_hyphenation.map(|automatic| {
                !state.preferences.disable_soft_hyphens
                    && !automatic
                    && !state.preferences.algorithmic_hyphenation.unwrap_or(false)
            }),
            hyph_force_algorithmic: state.preferences.algorithmic_hyphenation,
            floating_punctuation: state.preferences.hanging_punctuation,
            show_overlap_enable: state.preferences.page_overlap_enabled,
            page_overlap_style: state.preferences.page_overlap_style,
            ..Default::default()
        };
        if format == crate::library::DocumentFormat::Epub
            && (!state.custom_contents.entries().is_empty()
                || !state.hidden_flows.points().is_empty())
        {
            settings.cre_dom_version = Some(crate::cre_pointer::DOM_VERSION);
        }
        settings.zoom_mode = fixed_zoom_mode;
        settings.kopt_zoom_factor = fixed_zoom_factor;
        if is_fixed_format(format) {
            settings.zoom_overlap_h = fixed.zoom_overlap_h;
            settings.zoom_overlap_v = fixed.zoom_overlap_v;
            if fixed.zoom_direction_vertical.is_some()
                || fixed.zoom_bottom_to_top.is_some()
                || fixed.right_to_left
            {
                settings.zoom_direction = Some(koreader_zoom_direction(fixed));
            }
        }
        if !state.preferred_dictionaries.is_empty() || !state.excluded_dictionaries.is_empty() {
            self.refresh_installed_dictionaries()?;
        }
        settings.preferred_dictionary_names = Some(export_dictionary_names(
            &state.preferred_dictionaries,
            &self.installed_dictionaries,
        )?);
        settings.disabled_dictionary_names = Some(export_dictionary_names(
            &state.excluded_dictionaries,
            &self.installed_dictionaries,
        )?);
        let has_reader_settings = !state.custom_contents.is_default()
            || !state.hidden_flows.is_default()
            || fixed_zoom_mode.is_some()
            || settings.zoom_overlap_h.is_some()
            || settings.zoom_overlap_v.is_some()
            || settings.zoom_direction.is_some()
            || state.dictionary_fuzzy_search != crate::library::DictionaryFuzzySearch::Legacy
            || state.wikipedia_language.is_some()
            || !state.preferred_dictionaries.is_empty()
            || !state.excluded_dictionaries.is_empty()
            || is_fixed_format(format) && fixed.continuous
            || state.preferences.logical_font_size.is_some()
            || state.preferences.line_spacing_percent.is_some()
            || state.preferences.font_weight_delta.is_some()
            || state.preferences.saved_font_kerning_mode().is_some()
            || state.preferences.font_hinting != crate::FontHinting::Off
            || state.preferences.percent_word_spacing.is_some()
            || state.preferences.word_expansion.is_some()
            || state
                .preferences
                .cjk_width_percent
                .is_some_and(|scaling| scaling != 100)
            || state.preferences.font_gamma_index.is_some()
            || state.preferences.publisher_styles.is_some()
            || state.preferences.embedded_fonts.is_some()
            || state.preferences.smooth_images.is_some()
            || state.preferences.invert_night_images
            || state.preferences.scroll
            || state.preferences.facing_pages
            || state.preferences.render_dpi.is_some()
            || state
                .preferences
                .publisher_render_mode
                .is_some_and(|mode| mode != crate::PublisherRenderMode::Reader)
            || state.preferences.typography_language.is_some()
            || state.preferences.respect_embedded_languages.is_some()
            || state.preferences.automatic_hyphenation.is_some()
            || state.preferences.disable_soft_hyphens
            || state.preferences.algorithmic_hyphenation.is_some()
            || state.preferences.trust_soft_hyphens.is_some()
            || state.preferences.hanging_punctuation.is_some()
            || state.preferences.page_overlap_enabled.is_some()
            || state.preferences.page_overlap_style.is_some();
        if summary.rating.is_none()
            && summary.note.is_none()
            && summary.status.is_none()
            && properties.is_empty()
            && !has_reader_settings
        {
            return Err(
                "Add a reading status, book metadata or per-book reading settings before exporting"
                    .into(),
            );
        }
        let generated = crate::koreader_sidecar::encode_metadata_with_settings(
            &summary,
            &properties,
            &settings,
        )?;
        let source_sidecar = absolute
            .with_extension("sdr")
            .join(format!("metadata.{extension}.lua"));
        let contents = match read_import_file(
            &source_sidecar,
            crate::koreader_sidecar::MAX_SIDECAR_BYTES as u64,
        ) {
            Ok(existing) => crate::koreader_sidecar::merge_metadata_copy(&existing, &generated)?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => generated,
            Err(error) => return Err(error.into()),
        };
        let relative_folder = format!("koreader/{id:016x}/{stem}.sdr");
        let folder = self.exports.join(&relative_folder);
        primitive_app::with_storage(|| fs::create_dir_all(&folder))?;
        let filename = format!("metadata.{extension}.lua");
        primitive_app::save(&folder.join(&filename), &contents)?;
        self.notice = Some(format!(
            "Saved merged sidecar copy to Reader exports/{relative_folder}/{filename}; unknown literal fields were preserved, and the book and its existing sidecar were left unchanged."
        ));
        Ok(())
    }
}

fn export_sidecar_position(
    format: crate::library::DocumentFormat,
    position: &crate::library::ReadingPosition,
    epub_book: &mut Option<crate::epub::Book>,
) -> crate::Result<(Option<u32>, Option<String>)> {
    if let Some(anchor) = &position.anchor {
        if format != crate::library::DocumentFormat::Epub {
            return Err("Only EPUB source anchors can be exported as KOReader XPointers".into());
        }
        let book = epub_book
            .as_mut()
            .ok_or("The EPUB is unavailable for exact XPointer export")?;
        let pointer =
            crate::cre_pointer::encode(book, anchor, false).map_err(std::io::Error::other)?;
        return Ok((None, Some(pointer)));
    }
    if position.chapter != 0 || !is_fixed_format(format) {
        return Err("This reading location has no portable KOReader page or EPUB anchor".into());
    }
    let page = position
        .page
        .checked_add(1)
        .and_then(|page| u32::try_from(page).ok())
        .ok_or("The reading location exceeds KOReader's page range")?;
    Ok((Some(page), None))
}

fn is_fixed_format(format: crate::library::DocumentFormat) -> bool {
    use crate::library::DocumentFormat::*;
    matches!(
        format,
        Pdf | Djvu
            | Xps
            | Cbz
            | Cbt
            | Cbr
            | Jpeg
            | Jpeg2000
            | Png
            | Gif
            | Bmp
            | Pnm
            | Svg
            | WebP
            | Tiff
    )
}

fn koreader_zoom_direction(preferences: crate::library::FixedPreferences) -> u8 {
    match (
        preferences.right_to_left,
        preferences.zoom_bottom_to_top(),
        preferences.zoom_direction_vertical(),
    ) {
        (false, false, false) => 7,
        (false, false, true) => 6,
        (false, true, false) => 5,
        (false, true, true) => 4,
        (true, true, true) => 3,
        (true, true, false) => 2,
        (true, false, true) => 1,
        (true, false, false) => 0,
    }
}

fn export_dictionary_names(
    paths: &[std::path::PathBuf],
    installed: &[crate::dictionary::InstalledDictionary],
) -> crate::Result<Vec<String>> {
    let mut names = Vec::with_capacity(paths.len());
    for path in paths {
        let matches = installed
            .iter()
            .filter(|dictionary| dictionary.path == *path)
            .collect::<Vec<_>>();
        let [dictionary] = matches.as_slice() else {
            return Err("A saved dictionary is no longer installed".into());
        };
        let name = dictionary.title.as_str();
        let (resolved, unavailable) =
            super::resolve_sidecar_dictionary_names(&[name.to_owned()], installed);
        if unavailable != 0 || resolved.len() != 1 || resolved[0] != dictionary.path {
            return Err("A saved dictionary has no unique KOReader name".into());
        }
        if !names
            .iter()
            .any(|existing: &String| existing.eq_ignore_ascii_case(name))
        {
            names.push(name.to_owned());
        }
    }
    Ok(names)
}

fn review_area(width: i32, keyboard_y: i32) -> Rect {
    Rect::new(40, 430, width - 80, (keyboard_y - 484).max(96))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{Action, tests::Fixture};
    use std::fs;

    fn tap(rect: Rect) -> Input {
        Input::Tap((rect.x + rect.w / 2) as f32, (rect.y + rect.h / 2) as f32)
    }

    #[test]
    fn book_status_details_show_saved_status_and_progress() {
        let fixture = Fixture::new();
        let mut app = fixture.app();
        let entry = app
            .library
            .resolve(std::path::Path::new("Field Notes.epub"))
            .unwrap();
        let id = app.library.identify(&entry).unwrap();
        app.organize_book(entry.clone(), Screen::Library).unwrap();

        let initial = app.items();
        assert!(initial.iter().any(|item| {
            item.title == "Reading status" && item.detail.as_deref() == Some("Unread")
        }));
        assert!(initial.iter().any(|item| {
            item.title == "Reading progress" && item.detail.as_deref() == Some("Not started")
        }));

        let state = app.library.track(&entry, id);
        state.set_status(crate::library::ReadingStatus::OnHold);
        state.reading_percent = Some(42);
        let updated = app.items();
        assert!(updated.iter().any(|item| {
            item.title == "Reading status" && item.detail.as_deref() == Some("On hold")
        }));
        assert!(updated.iter().any(|item| {
            item.title == "Reading progress" && item.detail.as_deref() == Some("42% complete")
        }));
    }

    #[test]
    fn fixed_page_zoom_and_scroll_export_to_koreader_metadata() {
        let fixture = Fixture::new();
        let pdf = fixture.root.join("Reading sample.pdf");
        fs::write(
            &pdf,
            include_bytes!("../../tests/fixtures/scan-reflow/vector.pdf"),
        )
        .unwrap();
        let mut app = fixture.app();
        let entry = app
            .library
            .resolve(std::path::Path::new("Reading sample.pdf"))
            .unwrap();
        let id = app.library.identify(&entry).unwrap();
        app.organize_book(entry.clone(), Screen::Library).unwrap();
        let state = app.library.track(&entry, id);
        state.fixed_preferences = crate::library::FixedPreferences {
            tile_zoom: Some(crate::library::FixedTileZoom {
                axis: crate::library::FixedTileAxis::Rows,
                count_tenths: 25,
                width_factor: 1.75,
            }),
            continuous: true,
            right_to_left: true,
            zoom_overlap_h: Some(63),
            zoom_overlap_v: Some(21),
            zoom_direction_vertical: Some(true),
            zoom_bottom_to_top: Some(true),
            ..Default::default()
        };
        app.save().unwrap();

        app.activate(Action::ExportKoReaderMetadata).unwrap();
        let exported = app.exports.join(format!(
            "koreader/{id:016x}/Reading sample.sdr/metadata.pdf.lua"
        ));
        let sidecar = crate::koreader_sidecar::parse(&fs::read(exported).unwrap()).unwrap();
        assert_eq!(
            sidecar.zoom_mode,
            Some(crate::koreader_sidecar::SidecarZoomMode::Rows)
        );
        assert_eq!(sidecar.kopt_zoom_factor, Some(1.75));
        assert_eq!(sidecar.reading_text.scroll, Some(true));
        assert_eq!(sidecar.zoom_overlap_h, Some(63));
        assert_eq!(sidecar.zoom_overlap_v, Some(21));
        assert_eq!(sidecar.zoom_direction, Some(3));
    }

    #[test]
    fn book_rating_review_and_koreader_metadata_export_preserve_the_source() {
        let fixture = Fixture::new();
        let book_bytes = fs::read(&fixture.book).unwrap();
        let source_sidecar = fixture.book.with_extension("sdr").join("metadata.epub.lua");
        fs::create_dir_all(source_sidecar.parent().unwrap()).unwrap();
        let source_bytes = br#"return {
            last_page=3,
            plugin_settings={reader_mode="wide", keep=true},
            summary={rating=2, note="Original", vendor_review_id="vendor-7"},
            doc_props={title="Old title", vendor_tag="retain"}
        }"#;
        fs::write(&source_sidecar, source_bytes).unwrap();
        let mut app = fixture.app();
        let entry = app
            .library
            .resolve(std::path::Path::new("Field Notes.epub"))
            .unwrap();
        let id = app.library.identify(&entry).unwrap();
        app.organize_book(entry, Screen::Library).unwrap();
        app.activate(Action::EditBookReview).unwrap();
        assert_eq!(app.screen, Screen::BookReviewEdit);

        let rating = 4_u8;
        let gap = 12;
        let width = ((app.navigation_layout().width - 80 - gap * 4) / 5).max(1);
        let rect = app.navigation_layout().chrome_horizontal(Rect::new(
            40 + i32::from(rating - 1) * (width + gap),
            STAR_Y,
            width,
            78,
        ));
        assert_eq!(app.book_review_input(tap(rect)), Some(Change::Partial));
        let draft = app.book_review_draft.as_mut().unwrap();
        draft.editor.editor.text = "Useful field notes.\nWorth reading again."
            .chars()
            .collect();
        draft.editor.editor.caret = draft.editor.editor.text.len();

        let save = app.navigation_layout().chrome_horizontal(SAVE);
        assert_eq!(app.book_review_input(tap(save)), Some(Change::Partial));
        assert_eq!(app.screen, Screen::BookDetails);
        assert_eq!(app.library.state(id).unwrap().rating, Some(4));
        assert_eq!(
            app.library.state(id).unwrap().review.as_deref(),
            Some("Useful field notes.\nWorth reading again.")
        );
        assert!(app.library.state(id).unwrap().position.is_none());
        let properties = crate::koreader_sidecar::SidecarDocumentProperties {
            title: Some("Field Notes Revised".into()),
            authors: Some("Ada Reader".into()),
            series: Some("Coastal Guides".into()),
            series_index: Some("3.5".into()),
            language: Some("en".into()),
            keywords: Some("tides, navigation".into()),
            description: Some("A useful guide.\nUpdated edition.".into()),
        };
        app.library
            .apply_imported_document_properties(id, &properties)
            .unwrap();
        let margin_scale = app.device_reading_settings();
        let to_pixels = |units: u32| {
            units
                .saturating_mul(margin_scale.width.min(margin_scale.height))
                .div_ceil(600)
        };
        {
            let state = app.library.state_mut(id).unwrap();
            state.set_status(crate::library::ReadingStatus::Finished);
            state.custom_contents.enabled = true;
            state.custom_contents.editing = false;
            state.hidden_flows.enabled = true;
            state.hidden_flows.editing = false;
            state.dictionary_fuzzy_search = crate::library::DictionaryFuzzySearch::Disabled;
            state.wikipedia_language = Some("vi".into());
            state.preferences.logical_font_size = Some(24.5);
            state.preferences.line_spacing_percent = Some(118);
            state.preferences.font_weight_delta = Some(0.5);
            state.preferences.font_kerning_mode = Some(crate::FontKerningMode::Good);
            state.preferences.font_hinting = crate::FontHinting::Auto;
            state.preferences.percent_word_spacing = Some(crate::WordSpacePercent {
                scaling: 95,
                minimum: 75,
            });
            state.preferences.word_expansion = Some(12);
            state.preferences.cjk_width_percent = Some(125);
            state.preferences.font_gamma_index = Some(15);
            state.preferences.publisher_styles = Some(false);
            state.preferences.embedded_fonts = Some(false);
            state.preferences.smooth_images = Some(true);
            state.preferences.invert_night_images = true;
            state.preferences.scroll = true;
            state.preferences.facing_pages = true;
            state.preferences.render_dpi = Some(167);
            state.preferences.publisher_render_mode = Some(crate::PublisherRenderMode::Web);
            state.preferences.typography_language = Some("vi".into());
            state.preferences.respect_embedded_languages = Some(false);
            state.preferences.automatic_hyphenation = Some(true);
            state.preferences.algorithmic_hyphenation = Some(true);
            state.preferences.trust_soft_hyphens = Some(true);
            state.preferences.hanging_punctuation = Some(true);
            state.preferences.page_overlap_enabled = Some(true);
            state.preferences.page_overlap_style = Some(crate::PageOverlapStyle::DashedLine);
            state.preferences.base_stylesheet = Some(crate::BaseStylesheet::LegacyHtml);
            state.preferences.margin_left = Some(to_pixels(12));
            state.preferences.margin_right = Some(to_pixels(24));
            state.preferences.margin_top = Some(to_pixels(30));
            state.preferences.margin_bottom = Some(to_pixels(36));
            state.preferences.link_vertical_margins = true;
            state.top_status_header = Some(true);
        }
        app.save().unwrap();

        assert!(app.items().iter().any(|item| {
            item.title == "Export KOReader metadata"
                && matches!(item.action, Action::ExportKoReaderMetadata)
        }));
        app.activate(Action::ExportKoReaderMetadata).unwrap();
        assert_eq!(fs::read(&fixture.book).unwrap(), book_bytes);
        assert_eq!(fs::read(&source_sidecar).unwrap(), source_bytes);
        let exported_path = app.exports.join(format!(
            "koreader/{id:016x}/Field Notes.sdr/metadata.epub.lua"
        ));
        let exported_bytes = fs::read(exported_path).unwrap();
        let exported = crate::koreader_sidecar::parse(&exported_bytes).unwrap();
        assert_eq!(
            exported.partial_md5_checksum,
            Some(
                crate::koreader_sidecar::partial_md5(&mut fs::File::open(&fixture.book).unwrap())
                    .unwrap()
            )
        );
        assert_eq!(exported.summary.rating, Some(4));
        assert_eq!(
            exported.summary.status,
            Some(crate::library::ReadingStatus::Finished)
        );
        assert_eq!(exported.last_page, Some(3));
        assert_eq!(
            exported.summary.note.as_deref(),
            Some("Useful field notes.\nWorth reading again.")
        );
        assert_eq!(exported.document_properties, properties);
        assert_eq!(exported.handmade_toc, Some(Vec::new()));
        let exported_text = std::str::from_utf8(&exported_bytes).unwrap();
        assert!(exported_text.contains("plugin_settings={reader_mode=\"wide\", keep=true}"));
        assert!(exported_text.contains("vendor_review_id=\"vendor-7\""));
        assert!(exported_text.contains("vendor_tag=\"retain\""));
        assert_eq!(exported.handmade_flow_points, Some(Vec::new()));
        assert_eq!(exported.handmade_toc_enabled, Some(true));
        assert_eq!(exported.handmade_toc_edit_enabled, Some(false));
        assert_eq!(exported.handmade_flows_enabled, Some(true));
        assert_eq!(exported.handmade_flows_edit_enabled, Some(false));
        assert_eq!(exported.disable_fuzzy_search, Some(true));
        assert_eq!(exported.wikipedia_language.as_deref(), Some("vi"));
        assert_eq!(exported.reading_text.font_size, Some(24.5));
        assert_eq!(exported.reading_text.horizontal_margins, Some([12, 24]));
        assert_eq!(exported.reading_text.top_margin, Some(30));
        assert_eq!(exported.reading_text.bottom_margin, Some(36));
        assert_eq!(exported.reading_text.sync_vertical_margins, Some(true));
        assert_eq!(exported.reading_text.top_status_header, Some(true));
        assert_eq!(
            exported.legacy_base_stylesheet,
            Some(crate::BaseStylesheet::LegacyHtml)
        );
        assert_eq!(exported.reading_text.line_spacing, Some(118));
        assert_eq!(exported.reading_text.font_base_weight, Some(0.5));
        assert_eq!(
            exported.reading_text.word_spacing,
            Some(crate::WordSpacePercent {
                scaling: 95,
                minimum: 75
            })
        );
        assert_eq!(exported.reading_text.word_expansion, Some(12));
        assert_eq!(exported.reading_text.cjk_width_scaling, Some(125));
        assert_eq!(exported.reading_text.font_gamma, Some(15));
        assert_eq!(exported.reading_text.publisher_styles, Some(false));
        assert_eq!(exported.reading_text.embedded_fonts, Some(false));
        assert_eq!(exported.reading_text.smooth_images, Some(true));
        assert_eq!(exported.reading_text.invert_night_images, Some(true));
        assert_eq!(exported.reading_text.scroll, Some(true));
        assert_eq!(exported.reading_text.visible_pages, Some(2));
        assert_eq!(exported.reading_text.render_dpi, Some(167));
        assert_eq!(
            exported.reading_text.publisher_render_mode,
            Some(crate::PublisherRenderMode::Web)
        );
        assert_eq!(
            exported.reading_text.font_kerning,
            Some(crate::FontKerningMode::Good)
        );
        assert_eq!(
            exported.reading_text.font_hinting,
            Some(crate::FontHinting::Auto)
        );
        assert_eq!(exported.reading_text.text_lang, Some(Some("vi".into())));
        assert_eq!(exported.reading_text.text_lang_embedded_langs, Some(false));
        assert_eq!(exported.reading_text.hyphenation, Some(true));
        assert_eq!(exported.reading_text.hyph_trust_soft_hyphens, Some(true));
        assert_eq!(exported.reading_text.hyph_soft_hyphens_only, Some(false));
        assert_eq!(exported.reading_text.hyph_force_algorithmic, Some(true));
        assert_eq!(exported.reading_text.floating_punctuation, Some(true));
        assert_eq!(exported.reading_text.show_overlap_enable, Some(true));
        assert_eq!(
            exported.reading_text.page_overlap_style,
            Some(crate::PageOverlapStyle::DashedLine)
        );

        let reopened = Reader::open(&fixture.root, &fixture.state, app.fonts.clone()).unwrap();
        let saved = reopened.library.state(id).unwrap();
        assert_eq!(saved.rating, Some(4));
        assert_eq!(
            saved.review.as_deref(),
            Some("Useful field notes.\nWorth reading again.")
        );
        assert_eq!(saved.imported_document_properties, properties);
        assert!(saved.custom_contents.enabled);
        assert!(!saved.custom_contents.editing);
        assert!(saved.hidden_flows.enabled);
        assert!(!saved.hidden_flows.editing);
        assert_eq!(
            saved.dictionary_fuzzy_search,
            crate::library::DictionaryFuzzySearch::Disabled
        );
        assert_eq!(saved.wikipedia_language.as_deref(), Some("vi"));
        assert_eq!(saved.preferences.logical_font_size, Some(24.5));
        assert_eq!(saved.preferences.line_spacing_percent, Some(118));
        assert_eq!(saved.preferences.font_weight_delta, Some(0.5));
        assert_eq!(
            saved.preferences.font_kerning_mode,
            Some(crate::FontKerningMode::Good)
        );
        assert_eq!(saved.preferences.font_hinting, crate::FontHinting::Auto);
    }
}
