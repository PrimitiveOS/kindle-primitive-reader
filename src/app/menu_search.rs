//! Search the settings available from the current book or Documents without applying a match.
use std::io::Read;
use std::path::{Path, PathBuf};

use primitive_ui::{Canvas, Rect, Sheet, SheetAction};

use super::menu_tree::Branch;
use super::top_config::TopGroup;
use super::{Action, Change, Editor, Input, Item, Reader, Screen};
use crate::Result;

const QUERY_LIMIT: usize = 96;

#[derive(Clone, Copy)]
struct Destination {
    screen: Screen,
    ordinal: usize,
}

struct Hit {
    destination: Destination,
    title: String,
    breadcrumb: String,
    branch: Option<Branch>,
    // Preserve the actual route so opening a result also restores its Back path.
    settings_path: Vec<Screen>,
}

#[derive(Clone, Copy)]
struct Origin {
    book: Option<u64>,
    languages: bool,
}

pub(super) struct Search {
    path: PathBuf,
    query: String,
    language_query: String,
    origin: Option<Origin>,
    hits: Vec<Hit>,
    preview: Option<usize>,
    focus: Option<Destination>,
}

impl Search {
    pub(super) fn open(state: &Path) -> Self {
        let path = state.with_file_name("menu-search.txt");
        let mut query = String::new();
        if let Ok(file) = std::fs::File::open(&path) {
            let mut data = file.take((QUERY_LIMIT * 4) as u64 + 1);
            if data.read_to_string(&mut query).is_err()
                || query.chars().count() > QUERY_LIMIT
                || query.chars().any(char::is_control)
            {
                query.clear();
            }
        }
        Self {
            path,
            query,
            language_query: String::new(),
            origin: None,
            hits: Vec::new(),
            preview: None,
            focus: None,
        }
    }

    pub(super) fn clear_overlays(&mut self) {
        self.preview = None;
        self.focus = None;
    }

    pub(super) fn items(&self) -> Vec<Item> {
        self.hits
            .iter()
            .enumerate()
            .map(|(index, hit)| {
                Item::new(&hit.title, Action::PreviewReadingMenu(index)).detail(&hit.breadcrumb)
            })
            .collect()
    }

    pub(super) fn query(&self) -> &str {
        if self.origin.is_some_and(|origin| origin.languages) {
            &self.language_query
        } else {
            &self.query
        }
    }

    pub(super) fn preview(&mut self, index: usize) -> Result<()> {
        self.hits.get(index).ok_or("That setting is unavailable")?;
        self.preview = Some(index);
        Ok(())
    }

    pub(super) fn focused_list(&self, screen: Screen) -> Option<usize> {
        self.focus
            .filter(|focus| focus.screen == screen)
            .map(|focus| focus.ordinal)
    }
}

pub(super) fn mark_control(canvas: &mut Canvas, rect: Rect) {
    // Mark the control's edge without repainting its label, icon or touch target.
    canvas.fill(Rect::new(rect.x + 5, rect.y + 12, 6, rect.h - 24), 0);
}

/// List screens that represent control submenus and can be generated from the
/// active context. Exclude book actions, editors and individual gesture assignments.
fn child_menu(action: &Action) -> Option<Screen> {
    match *action {
        Action::Show(
            screen @ (Screen::ReadingNotifications
            | Screen::InterfaceLanguage
            | Screen::DurationFormatSettings
            | Screen::MemoryAlertSettings
            | Screen::MenuActivationSettings
            | Screen::PanelZoomOptions
            | Screen::NavigationSettings
            | Screen::BackOptions(_)
            | Screen::PageTurns
            | Screen::PageTurnZones
            | Screen::PageTurnDefaults
            | Screen::ReadingGuides
            | Screen::Typography
            | Screen::FixedViewSettings
            | Screen::HiddenFlows
            | Screen::OcrLanguage
            | Screen::ContentsSettings
            | Screen::ChapterNavigation
            | Screen::PageNumbering
            | Screen::NumberingDefaults
            | Screen::AutoTurn
            | Screen::AutoTurnDistance
            | Screen::AutoTurnPan
            | Screen::Gestures
            | Screen::Scrolling
            | Screen::BookmarkListSettings
            | Screen::AnnotationListSettings
            | Screen::AnnotationExchange
            | Screen::SelectionPosition
            | Screen::LongPressSettings
            | Screen::VeryLongPressSettings
            | Screen::HighlightPromptSettings
            | Screen::FooterSettings
            | Screen::FooterItemWidths
            | Screen::HeaderBatterySettings
            | Screen::FooterPresets
            | Screen::EndActionSettings
            | Screen::MetadataSaveSettings
            | Screen::LinkSettings
            | Screen::StyleTweaks
            | Screen::ParagraphSpacing
            | Screen::LinkStyles
            | Screen::FootnoteTweaks
            | Screen::InPageFootnoteSize(_)
            | Screen::ImageStyles
            | Screen::TableStyles
            | Screen::PseudoElementStyles
            | Screen::ListItemStyles
            | Screen::NormalLineHeightStyles
            | Screen::TypographyRules
            | Screen::TypographyLanguages(_)
            | Screen::FontRendering(_)
            | Screen::PublisherRenderDefaults
            | Screen::HyphenationOptions
            | Screen::HyphenationDefaults
            | Screen::SearchSettings
            | Screen::TranslationSettings
            | Screen::WikipediaSettings),
        ) => Some(screen),
        Action::ShowDictionaries => Some(Screen::Dictionaries),
        _ => None,
    }
}

struct Catalog<'a> {
    reader: &'a Reader,
    term: &'a str,
    hits: Vec<Hit>,
}

impl Catalog<'_> {
    fn walk(&mut self, screen: Screen, breadcrumb: &str, visited: &mut Vec<Screen>) {
        let items = self.reader.items_for(screen);
        let mut indexed = Vec::new();
        for (ordinal, item) in items.into_iter().enumerate() {
            if item.title.is_empty()
                || matches!(
                    item.action,
                    Action::SearchReadingMenus | Action::Show(Screen::ReadingActions(_))
                )
            {
                continue;
            }
            let path = if screen == Screen::ReadingControls {
                let category = self.reader.settings_category(&item);
                let section = format!("{breadcrumb} › {category}");
                let refresh = Branch::Refresh;
                if super::menu_tree::branch(TopGroup::Settings, &item.action, &self.reader.controls)
                    == Some(refresh)
                {
                    let label = refresh.label(self.reader.controls.interface_language);
                    if !indexed.contains(&refresh)
                        && (label.to_lowercase().contains(self.term)
                            || refresh
                                .label(super::interface_language::InterfaceLanguage::English)
                                .to_lowercase()
                                .contains(self.term))
                    {
                        indexed.push(refresh);
                        self.hits.push(Hit {
                            destination: Destination { screen, ordinal },
                            title: label.to_owned(),
                            breadcrumb: format!("{section} › {label}"),
                            branch: Some(refresh),
                            settings_path: Vec::new(),
                        });
                    }
                    format!("{section} › {label} › {}", item.title)
                } else {
                    format!("{section} › {}", item.title)
                }
            } else {
                format!("{breadcrumb} › {}", item.title)
            };
            // Localized top actions and configuration rows retain English
            // aliases without duplicate hits or altered destination ordinals.
            let english_alias: std::borrow::Cow<'_, str> = match screen {
                Screen::AutoTurn | Screen::AutoTurnDistance | Screen::AutoTurnPan => self
                    .reader
                    .controls
                    .interface_language
                    .auto_turn_english(&item.title)
                    .into(),
                Screen::FooterSettings => self
                    .reader
                    .controls
                    .interface_language
                    .footer_settings_english(&item.title)
                    .into(),
                Screen::HeaderBatterySettings => self
                    .reader
                    .controls
                    .interface_language
                    .status_bar_settings_english(&item.title)
                    .into(),
                Screen::FooterPresets if ordinal == 0 => self
                    .reader
                    .controls
                    .interface_language
                    .status_bar_settings_english(&item.title)
                    .into(),
                Screen::SelectionPosition
                | Screen::LongPressSettings
                | Screen::VeryLongPressSettings
                | Screen::HighlightPromptSettings => self
                    .reader
                    .controls
                    .interface_language
                    .selection_settings_english(&item.title)
                    .into(),
                Screen::BookmarkListSettings | Screen::AnnotationListSettings => self
                    .reader
                    .controls
                    .interface_language
                    .bookmark_list_settings_english(&item.title)
                    .into(),
                Screen::StyleTweaks => self
                    .reader
                    .controls
                    .interface_language
                    .bottom_typography_english(&item.title)
                    .into(),
                Screen::MetadataSaveSettings => self
                    .reader
                    .controls
                    .interface_language
                    .metadata_settings_english(&item.title)
                    .into(),
                Screen::AnnotationExchange => self
                    .reader
                    .controls
                    .interface_language
                    .annotation_exchange_english(&item.title)
                    .into(),
                Screen::FontRendering(_) | Screen::PublisherRenderDefaults => self
                    .reader
                    .controls
                    .interface_language
                    .typography_settings_english(&item.title)
                    .into(),
                Screen::Scrolling => self
                    .reader
                    .controls
                    .interface_language
                    .scrolling_settings_english(&item.title)
                    .into(),
                Screen::NavigationSettings | Screen::BackOptions(_) => self
                    .reader
                    .controls
                    .interface_language
                    .navigation_settings_english(&item.title)
                    .into(),
                Screen::PageTurns | Screen::PageTurnZones | Screen::PageTurnDefaults => self
                    .reader
                    .controls
                    .interface_language
                    .page_turn_settings_english(&item.title)
                    .into(),
                Screen::LinkSettings => self
                    .reader
                    .controls
                    .interface_language
                    .link_settings_english(&item.title)
                    .into(),
                Screen::ReadingNotifications => self
                    .reader
                    .controls
                    .interface_language
                    .notification_settings_english(&item.title)
                    .into(),
                Screen::ReadingGuides | Screen::ReadingGuidesAbout => self
                    .reader
                    .controls
                    .interface_language
                    .reading_guide_english(&item.title)
                    .into(),
                Screen::PageNumbering | Screen::NumberingDefaults => self
                    .reader
                    .controls
                    .interface_language
                    .numbering_english(&item.title)
                    .into(),
                Screen::ContentsSettings => self
                    .reader
                    .controls
                    .interface_language
                    .contents_settings_english(&item.title)
                    .into(),
                Screen::ChapterNavigation => self
                    .reader
                    .controls
                    .interface_language
                    .chapter_navigation_english(&item.title)
                    .into(),
                Screen::SearchSettings => self
                    .reader
                    .controls
                    .interface_language
                    .search_settings_english(&item.title)
                    .into(),
                Screen::EndActionSettings => self
                    .reader
                    .controls
                    .interface_language
                    .end_document_english(&item.title)
                    .into(),
                Screen::ReadingControls => {
                    // Navigation and Lookup rows are localized in their source
                    // groups, before Settings sorts the merged list.
                    let language = self.reader.controls.interface_language;
                    let title = language.top_control_english(&item.title);
                    language
                        .navigation_english(language.search_english(title))
                        .into()
                }
                Screen::FixedViewSettings => self
                    .reader
                    .controls
                    .interface_language
                    .top_control_english(&item.title)
                    .into(),
                _ => item.title.as_str().into(),
            };
            if item.title.to_lowercase().contains(self.term)
                || english_alias.to_lowercase().contains(self.term)
            {
                self.hits.push(Hit {
                    destination: Destination { screen, ordinal },
                    title: item.title,
                    breadcrumb: path.clone(),
                    branch: None,
                    settings_path: visited.clone(),
                });
            }
            if let Some(screen) = child_menu(&item.action)
                && visited.len() < 9
                && !visited.contains(&screen)
            {
                visited.push(screen);
                self.walk(screen, &path, visited);
                visited.pop();
            }
        }
    }
}

impl Reader {
    pub(super) fn begin_menu_search(&mut self) {
        // The translation picker reuses the editor but searches languages only.
        let languages = self.screen == Screen::TranslationSettings
            && self.translation_language_picker.is_some();
        self.menu_search.origin = Some(Origin {
            book: self.open_book_id(),
            languages,
        });
        self.menu_search.hits.clear();
        self.edit_menu_search();
    }

    pub(super) fn editing_language_search(&self) -> bool {
        self.menu_search.origin.is_some_and(|o| o.languages)
    }

    pub(super) fn edit_menu_search(&mut self) {
        self.show(Screen::MenuSearch);
        self.editor = Editor::new(QUERY_LIMIT);
        self.editor.text = self.menu_search.query().chars().collect();
        self.editor.caret = self.editor.text.len();
    }

    pub(super) fn leave_menu_search(&mut self) {
        let languages = self.editing_language_search();
        self.menu_search.origin = None;
        self.menu_search.hits.clear();
        self.show(if languages {
            Screen::TranslationSettings
        } else {
            Screen::ReadingControls
        });
    }

    pub(super) fn submit_menu_search(&mut self, query: &str) -> Result<()> {
        let query = query.trim();
        if query.is_empty()
            || query.chars().any(char::is_control)
            || query.chars().count() > QUERY_LIMIT
        {
            return Err(self
                .controls
                .interface_language
                .text(if self.editing_language_search() {
                    "Enter a language"
                } else {
                    "Enter a setting name"
                })
                .into());
        }
        let term = query.to_lowercase();
        let language = self.controls.interface_language;
        let mut catalog = Catalog {
            reader: self,
            term: &term,
            hits: Vec::new(),
        };
        if self.editing_language_search() {
            catalog.walk(
                Screen::TranslationSettings,
                language.online_popup_text("Languages"),
                &mut Vec::new(),
            );
        } else {
            catalog.walk(
                Screen::ReadingControls,
                language.text("Settings"),
                &mut Vec::new(),
            );
            primitive_app::save(&self.menu_search.path, query.as_bytes())?;
        }
        self.menu_search.hits = catalog.hits;
        if self.editing_language_search() {
            self.menu_search.language_query = query.to_owned();
        } else {
            self.menu_search.query = query.to_owned();
        }
        self.show(Screen::MenuSearchResults);
        Ok(())
    }

    fn open_menu_search_hit(&mut self, index: usize) -> Result<()> {
        let origin = self
            .menu_search
            .origin
            .filter(|origin| origin.book == self.open_book_id())
            .ok_or("The reading context changed. Search again.")?;
        let hit = self
            .menu_search
            .hits
            .get(index)
            .ok_or("That setting is unavailable")?;
        let destination = hit.destination;
        let expected_title = hit.title.clone();
        let settings_path = hit.settings_path.clone();
        let branch = hit.branch;
        let screen = destination.screen;
        if screen == Screen::Dictionaries {
            self.refresh_installed_dictionaries()?;
        }
        let rows = self.items_for(screen);
        if branch.is_none()
            && rows
                .get(destination.ordinal)
                .is_none_or(|i| i.title != expected_title)
        {
            return Err("That setting changed. Search again.".into());
        }
        if origin.languages {
            self.show(Screen::TranslationSettings);
            if self.is_settings_child() {
                self.reveal_setting(destination.ordinal, rows.len());
            } else {
                self.focus_reading_list(destination.ordinal);
            }
        } else {
            self.show(Screen::ReadingControls);
            if let Some(child) = branch {
                if !self.focus_setting_branch(child) {
                    return Err("That setting changed. Search again.".into());
                }
            } else if screen == Screen::ReadingControls {
                self.reveal_setting(destination.ordinal, rows.len());
            } else {
                // Recreate the same Settings path as a sequence of taps, without
                // activating a switch, entering an editor, or changing a profile.
                for step in settings_path {
                    let items = self.items();
                    let parent = items
                        .iter()
                        .position(|i| child_menu(&i.action) == Some(step))
                        .ok_or("That setting changed. Search again.")?;
                    self.reveal_setting_if_needed(parent, items.len());
                    if step == Screen::Dictionaries {
                        self.dictionary_origin = Screen::ReadingControls;
                    }
                    self.show(step);
                }
                if self.is_settings_child() {
                    self.reveal_setting(destination.ordinal, rows.len());
                } else {
                    self.focus_reading_list(destination.ordinal);
                }
            }
        }
        self.menu_search.focus = Some(destination);
        self.menu_search.origin = None;
        self.menu_search.hits.clear();
        Ok(())
    }

    fn menu_search_sheet(&self) -> Option<Sheet<'_>> {
        let hit = self.menu_search.hits.get(self.menu_search.preview?)?;
        let viewport = self.navigation_layout();
        Some(Sheet::centered(
            Rect::new(0, 0, viewport.width, viewport.height),
            &hit.title,
            &hit.breadcrumb,
            self.controls.interface_language.text("Open"),
        ))
    }

    pub(super) fn draw_menu_search_preview(&self, canvas: &mut Canvas) {
        if let Some(sheet) = self.menu_search_sheet() {
            sheet.draw(canvas, None);
        }
    }

    pub(super) fn menu_search_preview_press(&self, input: Input) -> Option<Option<(f32, f32)>> {
        let sheet = self.menu_search_sheet()?;
        Some(match input {
            Input::Tap(x, y)
                if [SheetAction::Cancel, SheetAction::Confirm]
                    .into_iter()
                    .any(|action| sheet.button(action).contains(x, y)) =>
            {
                Some((x, y))
            }
            _ => None,
        })
    }

    pub(super) fn menu_search_input(&mut self, input: Input) -> Option<Change> {
        if self.screen != Screen::MenuSearchResults {
            return None;
        }
        let choose = if let Some(index) = self.menu_search.preview {
            match input {
                Input::PageBack => Some(Err(())),
                Input::Tap(x, y) => match self.menu_search_sheet()?.hit(x, y) {
                    Some(SheetAction::Confirm) => Some(Ok(index)),
                    Some(SheetAction::Cancel) => Some(Err(())),
                    None => return Some(Change::None),
                },
                Input::Sleep | Input::Wake => return None,
                _ => return Some(Change::None),
            }
        } else if let Input::LongTap(x, y) = input {
            let geometry = self.list_geometry();
            (0..geometry.rows)
                .find(|row| geometry.row(*row).contains(x, y))
                .map(|row| row + self.list_page * geometry.rows)
                .filter(|index| *index < self.menu_search.hits.len())
                .map(Ok)
        } else {
            None
        };
        match choose? {
            Ok(index) => {
                self.menu_search.preview = None;
                Some(match self.open_menu_search_hit(index) {
                    Ok(()) => Change::Partial,
                    Err(error) => self.report(error),
                })
            }
            Err(()) => {
                self.menu_search.preview = None;
                Some(Change::Partial)
            }
        }
    }
}

#[cfg(test)]
mod tests;
