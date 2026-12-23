//! Small, anchored actions for the selection already painted on the reading page.

use std::time::{Duration, Instant};

use primitive_app::Change;
#[cfg(test)]
use primitive_app::WIDTH;
use primitive_ui::{CAPTION, Canvas, Editor, HAIRLINE, Rect, TextStyle};

use super::{Reader, Result, Screen, SelectionSearchOrigin};
use crate::highlight_style::{HighlightColor, HighlightStyle};
use crate::library::PdfHighlight;
use crate::reading_controls::{SelectionLongPressAction, SelectionPopupPosition};
use crate::selection::TextSelection;
use crate::session::ReadingViewport;
#[cfg(test)]
use crate::session::{DONE, PAGE_HEIGHT};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum HighlightPromptStage {
    Style,
    Color,
}

const COPIED_SELECTION_VISIBLE: Duration = Duration::from_millis(500);

pub(super) struct CopiedSelectionClear {
    deadline: Instant,
    generation: u64,
    reflow: Option<TextSelection>,
    fixed: Option<PdfHighlight>,
}

impl CopiedSelectionClear {
    fn new(
        now: Instant,
        generation: u64,
        reflow: Option<TextSelection>,
        fixed: Option<PdfHighlight>,
    ) -> Self {
        Self {
            deadline: now + COPIED_SELECTION_VISIBLE,
            generation,
            reflow,
            fixed,
        }
    }

    pub(super) fn deadline(&self) -> Instant {
        self.deadline
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SelectionAction {
    Select,
    Highlight,
    Copy,
    Note,
    Dictionary,
    Wikipedia,
    Translate,
    FollowLink,
    Find,
    Chapter,
    Html,
    Hyphenate,
    Cancel,
    PromptStyle(HighlightStyle),
    PromptColor(HighlightColor),
    CancelPrompt,
}

impl SelectionAction {
    const ALL: [Self; 13] = [
        Self::Select,
        Self::Highlight,
        Self::Copy,
        Self::Note,
        Self::Wikipedia,
        Self::Dictionary,
        Self::Translate,
        Self::Html,
        Self::Hyphenate,
        Self::FollowLink,
        Self::Find,
        Self::Chapter,
        Self::Cancel,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Select => "Select",
            Self::Highlight => "Highlight",
            Self::Copy => "Copy",
            Self::Note => "Add note",
            Self::Dictionary => "Dictionary",
            Self::Wikipedia => "Wikipedia",
            Self::Translate => "Translate",
            Self::FollowLink => "Follow link",
            Self::Find => "Search",
            Self::Chapter => "Chapter",
            Self::Html => "View HTML",
            Self::Hyphenate => "Hyphenate",
            Self::Cancel => "Cancel",
            Self::PromptStyle(style) => style.label(),
            Self::PromptColor(color) => color.label(),
            Self::CancelPrompt => "Cancel",
        }
    }
}

pub(super) struct SelectionPopup {
    rect: Rect,
    viewport: ReadingViewport,
    rtl: bool,
    large: bool,
    custom_chapters: bool,
    hyphenate: bool,
    html: bool,
    select_mode: bool,
    prompt_stage: Option<HighlightPromptStage>,
    pending_style: Option<HighlightStyle>,
    pending_color: Option<HighlightColor>,
    follow_link: bool,
    mathml_only: bool,
}

impl SelectionPopup {
    fn new(
        viewport: ReadingViewport,
        bounds: Option<Rect>,
        position: SelectionPopupPosition,
        large: bool,
        custom_chapters: bool,
        hyphenate: bool,
        html: bool,
        select_mode: bool,
        prompt_stage: Option<HighlightPromptStage>,
        pending_style: Option<HighlightStyle>,
        pending_color: Option<HighlightColor>,
    ) -> Self {
        let (width, _) = viewport.dimensions();
        let screen_width = width as i32;
        let page_bottom = viewport.page_height() as i32;
        if let Some(stage) = prompt_stage {
            let width = 1040.min(screen_width - 48);
            let height = match stage {
                HighlightPromptStage::Style => 340,
                HighlightPromptStage::Color => 520,
            };
            let edge = 16;
            let y = match position {
                SelectionPopupPosition::Top => edge,
                SelectionPopupPosition::Center => (page_bottom - height) / 2,
                SelectionPopupPosition::Bottom => page_bottom - height - edge,
                SelectionPopupPosition::Highlight => bounds
                    .and_then(|bounds| {
                        let below = bounds.bottom() + 24;
                        let above = bounds.y - height - 24;
                        if below + height <= page_bottom - edge {
                            Some(below)
                        } else if above >= edge {
                            Some(above)
                        } else {
                            None
                        }
                    })
                    .unwrap_or((page_bottom - height) / 2),
            };
            return Self {
                viewport,
                rtl: false,
                rect: Rect::new((screen_width - width) / 2, y.max(edge), width, height),
                large,
                custom_chapters,
                hyphenate,
                html,
                select_mode,
                prompt_stage,
                pending_style,
                pending_color,
                follow_link: false,
                mathml_only: false,
            };
        }
        if select_mode {
            let width = 700.min(screen_width - 72);
            let height = 180;
            return Self {
                viewport,
                rtl: false,
                rect: Rect::new(
                    (screen_width - width) / 2,
                    page_bottom - height - 16,
                    width,
                    height,
                ),
                large,
                custom_chapters,
                hyphenate,
                html,
                select_mode,
                prompt_stage,
                pending_style,
                pending_color,
                follow_link: false,
                mathml_only: false,
            };
        }
        let height = if large { 260 } else { 224 };
        let width = (screen_width - 72).min(950);
        // Leave space for the next line and for the canvas's popup border.
        let gap = 56;
        let edge = 16;
        let fixed_y = match position {
            SelectionPopupPosition::Top => Some(edge),
            SelectionPopupPosition::Center => Some((page_bottom - height) / 2),
            SelectionPopupPosition::Bottom => Some(page_bottom - height - edge),
            SelectionPopupPosition::Highlight => None,
        };
        if let Some(y) = fixed_y {
            return Self {
                viewport,
                rtl: false,
                rect: Rect::new((screen_width - width) / 2, y, width, height),
                large,
                custom_chapters,
                hyphenate,
                html,
                select_mode,
                prompt_stage,
                pending_style,
                pending_color,
                follow_link: false,
                mathml_only: false,
            };
        }
        if let Some(bounds) = bounds {
            let below = bounds.bottom() + gap;
            let above = bounds.y - height - gap;
            let y = if below + height <= page_bottom - edge {
                Some(below)
            } else if above >= edge {
                Some(above)
            } else {
                None
            };
            if let Some(y) = y {
                let x =
                    (bounds.x + bounds.w / 2 - width / 2).clamp(edge, screen_width - width - edge);
                return Self {
                    viewport,
                    rtl: false,
                    rect: Rect::new(x, y, width, height),
                    large,
                    custom_chapters,
                    hyphenate,
                    html,
                    select_mode,
                    prompt_stage,
                    pending_style,
                    pending_color,
                    follow_link: false,
                    mathml_only: false,
                };
            }
        }

        // A page-spanning selection can leave no clear location for the popup in the text.
        // Put its actions in the footer alongside Done and leave every selected word visible.
        let width = width.min(viewport.done().x - 36);
        Self {
            viewport,
            rtl: false,
            rect: Rect::new(16, page_bottom + 12, width, 50),
            large,
            custom_chapters,
            hyphenate,
            html,
            select_mode,
            prompt_stage,
            pending_style,
            pending_color,
            follow_link: false,
            mathml_only: false,
        }
    }

    fn with_follow_link(mut self, available: bool) -> Self {
        self.follow_link = available;
        self
    }

    fn with_mathml_only(mut self, mathml_only: bool) -> Self {
        self.mathml_only = mathml_only;
        self
    }

    fn with_rtl(mut self, rtl: bool) -> Self {
        self.rtl = rtl;
        self
    }

    fn done_rect(&self) -> Rect {
        self.viewport.done()
    }

    fn buttons(&self) -> impl Iterator<Item = (SelectionAction, Rect)> + '_ {
        let inner = self.rect.inset(5);
        let floating = self.rect.y < self.viewport.page_height() as i32;
        let actions: Vec<_> = if let Some(stage) = self.prompt_stage {
            match stage {
                HighlightPromptStage::Style => HighlightStyle::ALL
                    .into_iter()
                    .map(SelectionAction::PromptStyle)
                    .chain([SelectionAction::CancelPrompt])
                    .collect(),
                HighlightPromptStage::Color => HighlightColor::ALL
                    .into_iter()
                    .map(SelectionAction::PromptColor)
                    .chain([SelectionAction::CancelPrompt])
                    .collect(),
            }
        } else if self.select_mode {
            vec![
                SelectionAction::Cancel,
                SelectionAction::Copy,
                SelectionAction::Highlight,
            ]
        } else {
            SelectionAction::ALL
                .into_iter()
                .filter(|action| *action != SelectionAction::Chapter || self.custom_chapters)
                .filter(|action| *action != SelectionAction::Hyphenate || self.hyphenate)
                .filter(|action| *action != SelectionAction::Html || self.html)
                .filter(|action| *action != SelectionAction::FollowLink || self.follow_link)
                .filter(|action| {
                    !self.mathml_only
                        || !matches!(
                            *action,
                            SelectionAction::Select
                                | SelectionAction::Chapter
                                | SelectionAction::Html
                                | SelectionAction::Hyphenate
                                | SelectionAction::FollowLink
                        )
                })
                .collect()
        };
        let count = actions.len() as i32;
        let columns = if let Some(stage) = self.prompt_stage {
            match stage {
                HighlightPromptStage::Style => 3,
                HighlightPromptStage::Color => 3,
            }
        } else if self.select_mode {
            count
        } else if floating {
            (count + 1) / 2
        } else {
            count
        };
        let cell_top = if self.prompt_stage.is_some() {
            inner.y + 48
        } else if self.select_mode {
            inner.y + 44
        } else {
            inner.y
        };
        let cell_h = if self.prompt_stage.is_some() {
            (inner.bottom() - cell_top) / ((count + columns - 1) / columns)
        } else if self.select_mode {
            (inner.bottom() - cell_top).max(1)
        } else if floating {
            inner.h / 2
        } else {
            inner.h
        };
        actions.into_iter().enumerate().map(move |(index, action)| {
            let index = index as i32;
            let row = index / columns;
            let cols = (count - row * columns).min(columns);
            let col = index % columns;
            let left = inner.x + inner.w * col / cols;
            let right = inner.x + inner.w * (col + 1) / cols;
            let rect = Rect::new(left, cell_top + row * cell_h, right - left, cell_h);
            let rect = if self.rtl {
                Rect::new(
                    self.rect.x + self.rect.w - (rect.right() - self.rect.x),
                    rect.y,
                    rect.w,
                    rect.h,
                )
            } else {
                rect
            };
            (action, rect)
        })
    }

    fn action_at(&self, x: f32, y: f32) -> Option<SelectionAction> {
        self.buttons()
            .find_map(|(action, rect)| rect.contains(x, y).then_some(action))
    }

    fn draw(
        &self,
        canvas: &mut Canvas,
        notice: Option<&str>,
        language: super::interface_language::InterfaceLanguage,
    ) {
        let floating = self.rect.y < self.viewport.page_height() as i32;
        let bottom = self.viewport.page_height() as i32;
        let done = self.done_rect();
        canvas.fill(
            Rect::new(0, bottom, self.viewport.dimensions().0 as i32, 1),
            HAIRLINE,
        );
        if let Some(stage) = self.prompt_stage {
            canvas.popup(self.rect);
            canvas.text(
                Rect::new(self.rect.x + 20, self.rect.y + 6, self.rect.w - 40, 40),
                language.selection_text(match stage {
                    HighlightPromptStage::Style => "Highlight · choose style",
                    HighlightPromptStage::Color => "Highlight · choose color",
                }),
                if self.rtl {
                    CAPTION.bold().right()
                } else {
                    CAPTION.bold()
                },
            );
            for (action, rect) in self.buttons() {
                match action {
                    SelectionAction::PromptColor(color) => {
                        let selected = self.pending_color == Some(color);
                        canvas.button(rect, "", selected, false);
                        let selected = selected != canvas.is_control_pressed(rect);
                        let swatch = Rect::new(
                            if self.rtl {
                                rect.right() - 66
                            } else {
                                rect.x + 22
                            },
                            rect.y + 24,
                            44,
                            44,
                        );
                        canvas.panel(swatch, 4, 2, color.gray().unwrap_or(204));
                        let text_rect = if self.rtl {
                            Rect::new(rect.x + 12, rect.y + 12, rect.w - 88, rect.h - 24)
                        } else {
                            Rect::new(swatch.right() + 12, rect.y + 12, rect.w - 88, rect.h - 24)
                        };
                        canvas.text(
                            text_rect,
                            language.selection_text(color.label()),
                            if self.rtl {
                                TextStyle::new(26).bold().right().ink(if selected {
                                    255
                                } else {
                                    0
                                })
                            } else {
                                TextStyle::new(26).bold().center().ink(if selected {
                                    255
                                } else {
                                    0
                                })
                            },
                        );
                    }
                    SelectionAction::PromptStyle(style) => canvas.button(
                        rect,
                        language.selection_text(action.label()),
                        self.pending_style == Some(style),
                        false,
                    ),
                    _ => canvas.button(rect, language.selection_text(action.label()), false, false),
                }
            }
            canvas.button(done, language.selection_text("Done"), false, false);
            return;
        }
        if self.select_mode {
            canvas.popup(self.rect);
            canvas.text(
                Rect::new(self.rect.x + 16, self.rect.y + 6, self.rect.w - 32, 32),
                notice.unwrap_or_else(|| {
                    language.selection_text("Tap a word to extend · Highlight to save · Copy text")
                }),
                if self.rtl { CAPTION.right() } else { CAPTION },
            );
            for (action, rect) in self.buttons() {
                canvas.button(
                    rect,
                    language.selection_text(action.label()),
                    action == SelectionAction::Highlight,
                    false,
                );
            }
            canvas.button(done, language.selection_text("Done"), false, false);
            return;
        }
        if floating {
            let notice_rect = Rect::new(38, bottom + 12, self.viewport.done().x - 62, 48);
            let notice_rect = if self.rtl {
                let width = self.viewport.dimensions().0 as i32;
                Rect::new(
                    width - notice_rect.right(),
                    notice_rect.y,
                    notice_rect.w,
                    notice_rect.h,
                )
            } else {
                notice_rect
            };
            canvas.text(
                notice_rect,
                notice.unwrap_or_else(|| language.selection_text("Tap another word to extend")),
                if self.rtl { CAPTION.right() } else { CAPTION },
            );
        }
        // The balanced border also tells Canvas to cover the page raster under this popup.
        canvas.popup(self.rect);
        let size = if !floating {
            23
        } else if self.large {
            34
        } else {
            28
        };
        for (action, rect) in self.buttons() {
            if (!self.rtl && rect.x > self.rect.x + 5)
                || (self.rtl && rect.right() < self.rect.right() - 5)
            {
                let separator_x = if self.rtl { rect.right() - 1 } else { rect.x };
                canvas.fill(
                    Rect::new(separator_x, rect.y + 10, 1, rect.h - 20),
                    HAIRLINE,
                );
            }
            if floating && rect.y > self.rect.y + 5 {
                canvas.fill(Rect::new(rect.x + 10, rect.y, rect.w - 20, 1), HAIRLINE);
            }
            let pressed = canvas.control_pressed(rect, false);
            let ink = if pressed { 255 } else { 0 };
            if pressed {
                canvas.fill(rect.inset(2), 0);
            }
            let text_y = if floating {
                use super::bar_icons;
                let icon = match action {
                    SelectionAction::Select => bar_icons::SELECT_TEXT,
                    SelectionAction::Highlight => bar_icons::HIGHLIGHT,
                    SelectionAction::Copy => bar_icons::COPY,
                    SelectionAction::Note => bar_icons::PAGE,
                    SelectionAction::Dictionary | SelectionAction::Chapter => bar_icons::BOOK,
                    SelectionAction::Wikipedia => bar_icons::LINK,
                    SelectionAction::FollowLink => bar_icons::LINK,
                    SelectionAction::Hyphenate | SelectionAction::Translate => bar_icons::TEXT,
                    SelectionAction::Html => bar_icons::CODE,
                    SelectionAction::Find => bar_icons::SEARCH,
                    SelectionAction::Cancel => bar_icons::BACK,
                    SelectionAction::PromptStyle(_) | SelectionAction::PromptColor(_) => {
                        bar_icons::HIGHLIGHT
                    }
                    SelectionAction::CancelPrompt => bar_icons::BACK,
                };
                canvas.icon(
                    Rect::new(rect.x + (rect.w - 40) / 2, rect.y + 9, 40, 40),
                    icon,
                    ink,
                );
                rect.y + 55
            } else {
                rect.y + (rect.h - size) / 2
            };
            canvas.text(
                Rect::new(rect.x, text_y, rect.w, size + 9),
                language.selection_text(if floating || action != SelectionAction::Html {
                    action.label()
                } else {
                    "HTML"
                }),
                TextStyle::new(size).bold().center().ink(ink),
            );
        }
        canvas.button(done, language.selection_text("Done"), false, false);
    }
}

impl Screen {
    pub(super) fn uses_reading_text_editor(self) -> bool {
        matches!(self, Self::Note | Self::EditNote | Self::DictionaryEntry)
    }
}

impl Reader {
    pub(super) fn reading_editor_back(&self) -> Rect {
        self.navigation_layout().back()
    }

    pub(super) fn selection_requires_exact_text(&self) -> Result<bool> {
        if let (Some(selection), Some(active)) = (&self.selection, &self.active) {
            let raw = if crate::parley_layout::RAW_LAYOUT_ENABLED
                && selection.start.chapter != selection.end.chapter
            {
                true
            } else {
                active
                    .reading
                    .probe
                    .selection_uses_raw(&selection.start, &selection.end)
                    .ok_or("The selected text cannot be verified safely")?
            };
            if raw {
                let verified = active
                    .reading
                    .anchored_quote(&selection.start, &selection.end)?;
                if verified != *selection {
                    return Err("The selected text changed; select it again".into());
                }
            }
            Ok(raw)
        } else {
            Ok(false)
        }
    }

    fn copy_selection(&mut self) -> Result<()> {
        let preserve_raw = self.selection_requires_exact_text()?;
        let text = self
            .selection
            .as_ref()
            .map(|selection| selection.text.as_str())
            .or_else(|| {
                self.pdf_selection
                    .as_ref()
                    .map(|selection| selection.text())
            })
            .ok_or_else(|| std::io::Error::other("There is no selected text to copy"))?;
        let text = if preserve_raw {
            text.to_owned()
        } else {
            cleanup_selected_text(text)
        };
        if text.is_empty() {
            return Err("There is no selected text to copy".into());
        }
        self.clipboard_text = Some(text);
        self.selection_mode = false;
        self.selection_popup_suppressed = true;
        self.copied_selection_clear = Some(CopiedSelectionClear::new(
            Instant::now(),
            self.selection_generation,
            self.selection.clone(),
            self.pdf_selection
                .as_ref()
                .map(|selection| selection.highlight().clone()),
        ));
        self.notice = Some("Selection copied to clipboard".into());
        Ok(())
    }

    pub(super) fn reset_copied_selection_feedback(&mut self) {
        self.selection_generation = self.selection_generation.wrapping_add(1);
        self.selection_popup_suppressed = false;
        self.copied_selection_clear = None;
    }

    pub(super) fn poll_copied_selection_clear(&mut self, now: Instant) -> Option<Change> {
        let clear = self.copied_selection_clear.as_ref()?;
        if now < clear.deadline {
            return None;
        }
        let clear = self.copied_selection_clear.take().unwrap();
        let same_selection = clear.generation == self.selection_generation
            && self.selection.as_ref() == clear.reflow.as_ref()
            && self
                .pdf_selection
                .as_ref()
                .map(|selection| selection.highlight())
                == clear.fixed.as_ref();
        if !same_selection {
            return None;
        }
        self.selection = None;
        self.pdf_selection = None;
        self.selection_popup_suppressed = false;
        if self.notice.as_deref() == Some("Selection copied to clipboard") {
            self.notice = None;
        }
        Some(Change::Partial)
    }

    pub(super) fn handle_text_long_press(&mut self) -> Change {
        self.handle_text_long_press_with_force_ask(false)
    }

    pub(super) fn handle_text_long_press_with_force_ask(&mut self, force_ask: bool) -> Change {
        let single_word = self
            .selection
            .as_ref()
            .map(|selection| selection.text.as_str())
            .or_else(|| {
                self.pdf_selection
                    .as_ref()
                    .map(|selection| selection.text())
            })
            .is_some_and(|text| text.split_whitespace().count() == 1);
        let action = if force_ask {
            SelectionLongPressAction::Ask
        } else if single_word && self.controls.dictionary_on_single_word.unwrap_or(true) {
            SelectionLongPressAction::Dictionary
        } else {
            self.controls.selection_long_press_action
        };
        if self.cjk_selection_lookup.is_some()
            && !matches!(
                action,
                SelectionLongPressAction::Ask
                    | SelectionLongPressAction::Select
                    | SelectionLongPressAction::Nothing
            )
        {
            self.pending_selection_action = Some(action);
            return Change::Partial;
        }
        self.apply_selection_long_press_action(action)
    }

    pub(super) fn apply_selection_long_press_action(
        &mut self,
        action: SelectionLongPressAction,
    ) -> Change {
        if action == SelectionLongPressAction::Ask {
            return Change::Partial;
        }
        if action == SelectionLongPressAction::Select {
            if self.selection.as_ref().is_some_and(|selection| {
                selection.start.illustration.is_some() || selection.end.illustration.is_some()
            }) {
                self.notice = Some("Select a text word to extend a text range".into());
                return Change::Partial;
            }
            self.selection_mode = true;
            self.notice = None;
            return Change::Partial;
        }
        if action == SelectionLongPressAction::Nothing {
            self.selection = None;
            self.pdf_selection = None;
            self.selection_mode = false;
            self.pending_selection_action = None;
            self.cjk_selection_lookup = None;
            self.notice = None;
            return Change::Partial;
        }
        let result = match action {
            SelectionLongPressAction::Ask
            | SelectionLongPressAction::Select
            | SelectionLongPressAction::Nothing => unreachable!(),
            SelectionLongPressAction::Highlight => self.begin_highlight(),
            SelectionLongPressAction::Note => {
                self.editor = Editor::new(128);
                self.show(Screen::Note);
                Ok(())
            }
            SelectionLongPressAction::Translate => self.prepare_online(false, false),
            SelectionLongPressAction::Wikipedia => self.prepare_online(true, false),
            SelectionLongPressAction::Dictionary => self.look_up_selection(),
            SelectionLongPressAction::Search => self.find_selection(SelectionSearchOrigin::Reading),
        };
        match result {
            Ok(()) => Change::Partial,
            Err(error) => self.report(error),
        }
    }

    pub(super) fn extend_reflow_selection(&mut self, x: f32, y: f32) -> bool {
        let Some(active) = &self.active else {
            return false;
        };
        let Some(selection) = &self.selection else {
            return false;
        };
        if selection.start.illustration.is_some() || selection.end.illustration.is_some() {
            self.notice = Some("Select a text word to extend a text range".into());
            return false;
        }
        let Some(word) = active.reading.word_at(x, y) else {
            return false;
        };
        if word.start.book != selection.start.book
            || word.start.chapter != selection.start.chapter
            || word.start.revision != selection.start.revision
        {
            self.notice = Some("Select a word in this chapter".into());
            return false;
        }
        let raw = [&word.start, &word.end, &selection.start, &selection.end]
            .iter()
            .any(|anchor| anchor.raw_caret.is_some());
        let start_before = if raw {
            let Some(order) = active
                .reading
                .probe
                .compare_text_anchors(&word.start, &selection.start)
            else {
                self.notice = Some("These selection positions cannot be compared safely".into());
                return false;
            };
            order.is_lt()
        } else {
            (word.start.block, word.start.offset) < (selection.start.block, selection.start.offset)
        };
        let end_after = if raw {
            let Some(order) = active
                .reading
                .probe
                .compare_text_anchors(&word.end, &selection.end)
            else {
                self.notice = Some("These selection positions cannot be compared safely".into());
                return false;
            };
            order.is_gt()
        } else {
            (word.end.block, word.end.offset) > (selection.end.block, selection.end.offset)
        };
        let start = if start_before {
            &word.start
        } else {
            &selection.start
        };
        let end = if end_after { &word.end } else { &selection.end };
        let extended = active.reading.probe.select_range(start, end);
        if let Some(extended) = extended {
            self.selection = Some(extended);
            self.notice = None;
            true
        } else {
            false
        }
    }

    pub(super) fn selection_bounds(&self) -> Option<Rect> {
        if let (Some(fixed), Some(selection)) = (&self.fixed, &self.pdf_selection) {
            fixed.reading.selection_bounds(selection)
        } else if let (Some(active), Some(selection)) = (&self.active, &self.selection) {
            active
                .reading
                .highlight_rects(selection)
                .into_iter()
                .map(|rect| Rect::new(rect.x, rect.y, rect.width, rect.height))
                .reduce(|left, right| {
                    let x = left.x.min(right.x);
                    let y = left.y.min(right.y);
                    Rect::new(
                        x,
                        y,
                        left.right().max(right.right()) - x,
                        left.bottom().max(right.bottom()) - y,
                    )
                })
        } else {
            None
        }
    }

    pub(super) fn selection_popup(&self) -> Option<SelectionPopup> {
        (!self.selection_popup_suppressed
            && (self.selection.is_some() || self.pdf_selection.is_some()))
        .then(|| {
            SelectionPopup::new(
                self.reading_viewport(),
                self.selection_bounds(),
                self.controls.selection_popup_position,
                self.controls.large_toolbar,
                self.custom_contents_enabled(),
                self.hyphenation_word().is_some(),
                self.can_view_selection_html(),
                self.selection_mode,
                self.highlight_prompt_stage,
                self.pending_highlight_style,
                self.pending_highlight_color,
            )
            .with_follow_link(self.selected_link_href().is_some())
            .with_mathml_only(self.selection.as_ref().is_some_and(|selection| {
                selection.start.illustration.is_some() || selection.end.illustration.is_some()
            }))
            .with_rtl(self.controls.interface_language.is_rtl())
        })
    }

    fn begin_highlight(&mut self) -> Result<()> {
        use crate::reading_controls::HighlightPrompt;

        self.pending_highlight_style = None;
        self.pending_highlight_color = None;
        match self.controls.highlight_prompt {
            HighlightPrompt::None => self.commit_highlight(),
            HighlightPrompt::Style => {
                self.pending_highlight_style = Some(self.effective_highlight_style());
                self.highlight_prompt_stage = Some(HighlightPromptStage::Style);
                Ok(())
            }
            HighlightPrompt::Color => {
                self.pending_highlight_color = Some(self.effective_highlight_color());
                self.highlight_prompt_stage = Some(HighlightPromptStage::Color);
                Ok(())
            }
            HighlightPrompt::StyleAndColor => {
                self.pending_highlight_style = Some(self.effective_highlight_style());
                self.highlight_prompt_stage = Some(HighlightPromptStage::Style);
                Ok(())
            }
        }
    }

    fn commit_highlight(&mut self) -> Result<()> {
        let result = if self.pdf_selection.is_some() {
            self.save_pdf_highlight(None)
        } else {
            self.save_highlight(None)
        };
        if result.is_ok() {
            self.highlight_prompt_stage = None;
            self.pending_highlight_style = None;
            self.pending_highlight_color = None;
        }
        result
    }

    fn choose_prompt_style(&mut self, style: crate::highlight_style::HighlightStyle) -> Result<()> {
        use crate::reading_controls::HighlightPrompt;

        self.pending_highlight_style = Some(style);
        if self.controls.highlight_prompt == HighlightPrompt::StyleAndColor
            && style != crate::highlight_style::HighlightStyle::Invert
        {
            self.pending_highlight_color = Some(self.effective_highlight_color());
            self.highlight_prompt_stage = Some(HighlightPromptStage::Color);
            Ok(())
        } else {
            self.commit_highlight()
        }
    }

    fn cancel_highlight_prompt(&mut self) {
        self.highlight_prompt_stage = None;
        self.pending_highlight_style = None;
        self.pending_highlight_color = None;
        self.notice = None;
    }

    pub(super) fn selection_popup_input(&mut self, x: f32, y: f32) -> Option<Change> {
        if self.reading_viewport().done().contains(x, y) {
            return Some(self.exit());
        }
        let popup = self.selection_popup()?;
        if !popup.rect.contains(x, y) {
            // KOReader closes its temporary highlight dialog and clears the
            // hold selection when a tap lands outside the dialog. Extending a
            // range is a separate, explicit Select-mode interaction.
            if self.selection_mode {
                return None;
            }
            // KOReader's prompt tap_close_callback saves with the current
            // choice (moving on to the color step after a style); the prompt's
            // Cancel button still cancels.
            if let Some(stage) = self.highlight_prompt_stage {
                let result = match stage {
                    HighlightPromptStage::Style => {
                        let style = self
                            .pending_highlight_style
                            .unwrap_or_else(|| self.effective_highlight_style());
                        self.choose_prompt_style(style)
                    }
                    HighlightPromptStage::Color => self.commit_highlight(),
                };
                return Some(match result {
                    Ok(()) => Change::Partial,
                    Err(error) => self.report(error),
                });
            }
            self.selection = None;
            self.pdf_selection = None;
            self.selection_popup_suppressed = false;
            self.copied_selection_clear = None;
            self.notice = None;
            self.cjk_selection_lookup = None;
            self.pending_selection_action = None;
            return Some(Change::Partial);
        }
        let result = match popup.action_at(x, y) {
            Some(SelectionAction::Select) => {
                return Some(
                    self.apply_selection_long_press_action(SelectionLongPressAction::Select),
                );
            }
            Some(SelectionAction::Highlight) => self.begin_highlight(),
            Some(SelectionAction::Copy) => self.copy_selection(),
            Some(SelectionAction::PromptStyle(style)) => self.choose_prompt_style(style),
            Some(SelectionAction::PromptColor(color)) => {
                self.pending_highlight_color = Some(color);
                self.commit_highlight()
            }
            Some(SelectionAction::CancelPrompt) => {
                self.cancel_highlight_prompt();
                Ok(())
            }
            Some(SelectionAction::Note) => {
                self.editor = Editor::new(128);
                self.show(Screen::Note);
                Ok(())
            }
            Some(SelectionAction::Dictionary) => self.look_up_selection(),
            Some(SelectionAction::Wikipedia) => self.prepare_online(true, false),
            Some(SelectionAction::Translate) => self.prepare_online(false, false),
            Some(SelectionAction::FollowLink) => self.follow_selected_link(),
            Some(SelectionAction::Find) => self.find_selection(SelectionSearchOrigin::Reading),
            Some(SelectionAction::Hyphenate) => self.begin_hyphenation(),
            Some(SelectionAction::Chapter) => self.edit_selected_contents_chapter(),
            Some(SelectionAction::Html) => {
                return Some(match self.view_selection_html() {
                    Ok(()) => Change::Full,
                    Err(error) => self.report(error),
                });
            }
            Some(SelectionAction::Cancel) => {
                self.selection = None;
                self.pdf_selection = None;
                self.selection_mode = false;
                self.selection_popup_suppressed = false;
                self.copied_selection_clear = None;
                self.notice = None;
                Ok(())
            }
            None => return Some(Change::None),
        };
        Some(match result {
            Ok(()) => Change::Partial,
            Err(error) => self.report(error),
        })
    }

    pub(super) fn draw_selection_popup(&self, canvas: &mut Canvas) {
        if let Some(popup) = self.selection_popup() {
            popup.draw(
                canvas,
                self.notice.as_deref(),
                self.controls.interface_language,
            );
        }
    }

    #[cfg(test)]
    pub(super) fn selection_button(&self, action: SelectionAction) -> Rect {
        self.selection_popup()
            .unwrap()
            .buttons()
            .find_map(|(candidate, rect)| (candidate == action).then_some(rect))
            .unwrap()
    }

    #[cfg(test)]
    pub(super) fn selection_popup_rect(&self) -> Rect {
        self.selection_popup().unwrap().rect
    }

    #[cfg(test)]
    pub(super) fn selection_popup_action_count(&self) -> usize {
        self.selection_popup().unwrap().buttons().count()
    }
}

fn cleanup_selected_text(text: &str) -> String {
    let mut cleaned = String::new();
    let mut chars = text.trim_matches(char::is_whitespace).chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\n' {
            while cleaned.chars().last().is_some_and(char::is_whitespace) {
                cleaned.pop();
            }
            cleaned.push('\n');
            while chars.peek().is_some_and(|next| next.is_whitespace()) {
                chars.next();
            }
        } else {
            cleaned.push(ch);
        }
    }

    let mut collapsed = String::with_capacity(cleaned.len());
    let mut chars = cleaned.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch.is_whitespace() {
            let mut run = 1;
            while chars.peek().is_some_and(|next| next.is_whitespace()) {
                chars.next();
                run += 1;
            }
            collapsed.push(if run > 1 { ' ' } else { ch });
        } else {
            collapsed.push(ch);
        }
    }
    collapsed
}

#[cfg(test)]
mod copy_tests {
    use super::cleanup_selected_text;

    #[test]
    fn selected_text_cleanup_matches_koreader_whitespace_rules() {
        assert_eq!(cleanup_selected_text("  alpha  beta  "), "alpha beta");
        assert_eq!(cleanup_selected_text("  alpha \n  beta  "), "alpha\nbeta");
        assert_eq!(cleanup_selected_text("alpha\n\nbeta"), "alpha\nbeta");
        assert_eq!(cleanup_selected_text("\t  \n  "), "");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_actions_follow_koreader_order_with_reader_chapter_after_stock_actions() {
        let popup = SelectionPopup::new(
            ReadingViewport::PORTRAIT,
            None,
            SelectionPopupPosition::Center,
            false,
            true,
            true,
            true,
            false,
            None,
            None,
            None,
        )
        .with_follow_link(true);
        assert_eq!(
            popup
                .buttons()
                .map(|(action, _)| action)
                .collect::<Vec<_>>(),
            [
                SelectionAction::Select,
                SelectionAction::Highlight,
                SelectionAction::Copy,
                SelectionAction::Note,
                SelectionAction::Wikipedia,
                SelectionAction::Dictionary,
                SelectionAction::Translate,
                SelectionAction::Html,
                SelectionAction::Hyphenate,
                SelectionAction::FollowLink,
                SelectionAction::Find,
                SelectionAction::Chapter,
                SelectionAction::Cancel,
            ]
        );
        assert_eq!(SelectionAction::Find.label(), "Search");
    }

    #[test]
    fn tapping_outside_normal_selection_actions_clears_epub_and_pdf_selection() {
        use crate::app::tests::Fixture;
        use primitive_app::App;
        use primitive_ui::Input;

        for pdf in [false, true] {
            let fixture = Fixture::new();
            let mut app = fixture.app();
            app.controls.dictionary_on_single_word = Some(false);
            let point = if pdf {
                let path = fixture.root.join("Selection sample.pdf");
                std::fs::copy(crate::test_fixture("scan-reflow/vector.pdf"), &path).unwrap();
                app.open_path(&path).unwrap();
                let fixed = &app.fixed.as_ref().unwrap().reading;
                let words = fixed.page_text(0).unwrap();
                let (size, viewport) = fixed.page_viewport().unwrap();
                let bounds = words.words[0].bounds.in_viewport(size, viewport).unwrap();
                let center = bounds.center();
                (center.x as f32, center.y as f32)
            } else {
                app.open_path(&fixture.book).unwrap();
                // Go to the passage first: it is not on the opening page of the shared fixture.
                let target = crate::epub::Book::resolve_link(
                    &app.active.as_ref().unwrap().reading.probe.chapter,
                    "#tide-note",
                )
                .unwrap();
                app.follow(target).unwrap();
                let reading = &app.active.as_ref().unwrap().reading;
                let start = reading.probe.fragment("tide-note").unwrap();
                let mut end = start.clone();
                end.offset += "The first".len();
                let selected = reading.probe.select_range(&start, &end).unwrap();
                let bounds = reading.highlight_rects(&selected)[0];
                (
                    (bounds.x + bounds.width / 2) as f32,
                    (bounds.y + bounds.height / 2) as f32,
                )
            };

            assert_eq!(app.input(Input::LongTap(point.0, point.1)), Change::Partial);
            assert!(app.selection.is_some() || app.pdf_selection.is_some());
            let popup = app.selection_popup_rect();
            let done = app.reading_viewport().done();
            let outside = (16..PAGE_HEIGHT as i32)
                .step_by(32)
                .flat_map(|y| (16..WIDTH as i32).step_by(32).map(move |x| (x, y)))
                .find(|(x, y)| {
                    !popup.contains(*x as f32, *y as f32) && !done.contains(*x as f32, *y as f32)
                })
                .expect("there is room outside the selection popup");

            assert_eq!(
                app.input(Input::Tap(outside.0 as f32, outside.1 as f32)),
                Change::Partial
            );
            assert!(app.selection.is_none());
            assert!(app.pdf_selection.is_none());
        }
    }

    #[test]
    fn tapping_outside_highlight_appearance_prompt_saves_like_koreader() {
        use crate::app::tests::Fixture;

        let fixture = Fixture::new();
        let mut app = fixture.app();
        app.open_path(&fixture.book).unwrap();
        let reading = &app.active.as_ref().unwrap().reading;
        let start = reading.probe.fragment("tide-note").unwrap();
        let mut end = start.clone();
        end.offset += "The first".len();
        app.selection = Some(reading.probe.select_range(&start, &end).unwrap());
        app.highlight_prompt_stage = Some(HighlightPromptStage::Style);

        let popup = app.selection_popup_rect();
        let outside = (16..PAGE_HEIGHT as i32)
            .step_by(32)
            .flat_map(|y| (16..WIDTH as i32).step_by(32).map(move |x| (x, y)))
            .find(|(x, y)| !popup.contains(*x as f32, *y as f32))
            .expect("there is room outside the appearance prompt");

        let id = app.open_book_id().unwrap();
        let before = app.library.state(id).map_or(0, |state| state.highlights.len());
        assert_eq!(
            app.selection_popup_input(outside.0 as f32, outside.1 as f32),
            Some(Change::Partial)
        );
        // KOReader's tap_close_callback saves with the current style.
        assert!(app.highlight_prompt_stage.is_none());
        assert_eq!(
            app.library.state(id).map_or(0, |state| state.highlights.len()),
            before + 1
        );
    }

    #[test]
    fn mathml_formula_label_copies_and_round_trips_through_highlight_actions() {
        use crate::app::tests::{Fixture, capture_test_screen};
        use primitive_app::App;
        use primitive_ui::Input;
        use std::io::Write;
        use zip::{ZipWriter, write::SimpleFileOptions};

        let fixture = Fixture::new();
        let options =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        let mut archive = ZipWriter::new(std::fs::File::create(&fixture.book).unwrap());
        for (name, content) in [
            ("mimetype", "application/epub+zip"),
            (
                "META-INF/container.xml",
                r#"<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OPS/book.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#,
            ),
            (
                "OPS/book.opf",
                r#"<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="id"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="id">reader-mathml-selection</dc:identifier><dc:title>Math selection</dc:title><dc:language>en</dc:language></metadata><manifest><item id="chapter" href="chapter.xhtml" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="chapter"/></spine></package>"#,
            ),
            (
                "OPS/chapter.xhtml",
                r#"<html xmlns="http://www.w3.org/1999/xhtml"><body><p>Before <math xmlns="http://www.w3.org/1998/Math/MathML" aria-label="a squared over three"><mfrac><msup><mi>a</mi><mn>2</mn></msup><mn>3</mn></mfrac></math> after.</p></body></html>"#,
            ),
        ] {
            archive.start_file(name, options).unwrap();
            archive.write_all(content.as_bytes()).unwrap();
        }
        archive.finish().unwrap();

        let fonts = vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")];
        let mut app = Reader::open(&fixture.root, &fixture.state, fonts.clone()).unwrap();
        app.system_theme = None;
        app.open_path(&fixture.book).unwrap();
        // Book search finds a formula by its label as an illustration anchor.
        let mut selection = app
            .active
            .as_ref()
            .unwrap()
            .reading
            .probe
            .matches("Before")
            .remove(0);
        selection.offset = 0;
        selection.illustration = Some(0);
        let selection = app
            .active
            .as_ref()
            .unwrap()
            .reading
            .probe
            .select_range(&selection, &selection)
            .unwrap();
        app.selection = Some(selection.clone());
        capture_test_screen(&app, &fonts, "READER_MATHML_SELECTION_SCREENSHOT", false);

        let copy = app.selection_button(SelectionAction::Copy);
        app.selection_popup_input((copy.x + copy.w / 2) as f32, (copy.y + copy.h / 2) as f32)
            .unwrap();
        assert_eq!(app.clipboard_text.as_deref(), Some("a squared over three"));

        app.controls.highlight_prompt = crate::reading_controls::HighlightPrompt::None;
        // Copy hides the popup while its feedback shows; a new selection resets that.
        app.selection = Some(selection.clone());
        app.reset_copied_selection_feedback();
        let highlight = app.selection_button(SelectionAction::Highlight);
        app.selection_popup_input(
            (highlight.x + highlight.w / 2) as f32,
            (highlight.y + highlight.h / 2) as f32,
        )
        .unwrap();
        let id = app.open_book_id().unwrap();
        let saved = app.library.state(id).unwrap().highlights[0]
            .selection
            .clone();
        assert_eq!(saved, selection);
        assert_eq!(
            app.active
                .as_ref()
                .unwrap()
                .reading
                .anchored_quote(&saved.start, &saved.end)
                .unwrap(),
            saved,
        );
    }

    #[test]
    fn selected_link_can_be_followed_from_the_selection_popup() {
        use crate::app::tests::{Fixture, capture_test_screen};

        let fixture = Fixture::new();
        let fonts = vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")];
        let mut app = Reader::open(&fixture.root, &fixture.state, fonts.clone()).unwrap();
        app.open_path(&fixture.book).unwrap();
        let (plain_selection, selection, href) = {
            let reading = &app.active.as_ref().unwrap().reading;
            let start = reading.probe.fragment("tide-a").unwrap();
            let mut end = start.clone();
            end.offset += "The tide keeps its own time.".len();
            let plain_selection = reading.probe.select_range(&start, &end).unwrap();
            let (block, link) = reading
                .probe
                .source
                .blocks
                .iter()
                .find_map(|block| {
                    block
                        .links
                        .iter()
                        .find(|link| link.href.contains("dusk.xhtml#door"))
                        .map(|link| (block, link))
                })
                .expect("fixture contains an in-book link to the next chapter");
            let start = reading.probe.anchor(block.key, link.bytes.start);
            let end = reading.probe.anchor(block.key, link.bytes.end);
            (
                plain_selection,
                reading.probe.select_range(&start, &end).unwrap(),
                link.href.clone(),
            )
        };
        app.selection = Some(plain_selection);
        assert!(
            !app.selection_popup()
                .unwrap()
                .buttons()
                .any(|(action, _)| action == SelectionAction::FollowLink)
        );
        app.selection = Some(selection);
        assert_eq!(app.selected_link_href().as_deref(), Some(href.as_str()));
        capture_test_screen(
            &app,
            &fonts,
            "READER_FOLLOW_LINK_SELECTION_SCREENSHOT",
            false,
        );

        let button = app.selection_button(SelectionAction::FollowLink);
        let change = app
            .selection_popup_input(
                (button.x + button.w / 2) as f32,
                (button.y + button.h / 2) as f32,
            )
            .expect("follow-link action is part of the popup");
        assert_ne!(change, Change::None);
        assert_eq!(app.active.as_ref().unwrap().reading.chapter, 1);
        assert!(app.selection.is_none());
    }

    #[test]
    fn cross_chapter_selected_link_is_resolved_from_its_source_chapter() {
        use crate::app::tests::Fixture;

        let fixture = Fixture::new();
        let book = fixture.root.join("Spine links.epub");
        std::fs::copy(crate::test_fixture("spine-flow-avoid.epub"), &book).unwrap();
        let fonts = vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")];
        let mut app = Reader::open(&fixture.root, &fixture.state, fonts).unwrap();
        app.open_path(&book).unwrap();
        let selection = {
            let reading = &app.active.as_ref().unwrap().reading;
            let start = reading
                .probe
                .matches("Short opening item")
                .pop()
                .expect("the first chapter contains a selection start");
            let next = reading.config.chapter(1).unwrap();
            let link_start = next
                .matches("Return to the second tide observation")
                .pop()
                .expect("the next chapter contains a linked phrase");
            let mut end = link_start;
            end.offset += "Return to the second tide observation".len();
            reading.rendered_quote(&start, &end).unwrap()
        };
        assert_ne!(selection.start.chapter, selection.end.chapter);
        app.selection = Some(selection);
        assert_eq!(
            app.selected_link_href().as_deref(),
            Some("target.xhtml#destination")
        );
        assert!(
            app.selection_popup()
                .unwrap()
                .buttons()
                .any(|(action, _)| action == SelectionAction::FollowLink)
        );

        let button = app.selection_button(SelectionAction::FollowLink);
        let change = app
            .selection_popup_input(
                (button.x + button.w / 2) as f32,
                (button.y + button.h / 2) as f32,
            )
            .expect("follow-link action is available for a cross-chapter selection");
        assert_ne!(change, Change::None);
        let reading = &app.active.as_ref().unwrap().reading;
        assert_eq!(reading.probe.chapter, "chapters/target.xhtml");
        assert!(reading.probe.fragment("destination").is_some());
    }

    #[test]
    fn selection_popup_select_action_extends_epub_and_pdf_without_changing_the_hold_default() {
        use crate::app::selection_viewport_tests::{canvas, capture, press, tap};
        use crate::app::tests::Fixture;
        use primitive_app::App;
        use primitive_ui::Input;

        for pdf in [false, true] {
            let fixture = Fixture::new();
            let fonts = vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")];
            let mut app = Reader::open(&fixture.root, &fixture.state, fonts).unwrap();
            app.controls.dictionary_on_single_word = Some(false);
            assert_eq!(
                app.controls.selection_long_press_action,
                SelectionLongPressAction::Ask
            );
            let (first, second) = if pdf {
                let path = fixture.root.join("Selection sample.pdf");
                std::fs::copy(crate::test_fixture("scan-reflow/vector.pdf"), &path).unwrap();
                app.open_path(&path).unwrap();
                let reading = &app.fixed.as_ref().unwrap().reading;
                let words = reading.page_text(0).unwrap();
                let (size, viewport) = reading.page_viewport().unwrap();
                let point = |index: usize| {
                    let bounds = words.words[index]
                        .bounds
                        .in_viewport(size, viewport)
                        .unwrap();
                    let center = bounds.center();
                    (center.x as f32, center.y as f32)
                };
                (point(0), point(1))
            } else {
                app.open_path(&fixture.book).unwrap();
                // Go to the passage first: it is not on the opening page of the shared fixture.
                let target = crate::epub::Book::resolve_link(
                    &app.active.as_ref().unwrap().reading.probe.chapter,
                    "#tide-note",
                )
                .unwrap();
                app.follow(target).unwrap();
                let reading = &app.active.as_ref().unwrap().reading;
                let start = reading.probe.fragment("tide-note").unwrap();
                let point = |offset: usize, length: usize| {
                    let mut word = start.clone();
                    word.offset += offset;
                    let mut end = word.clone();
                    end.offset += length;
                    let selection = reading.probe.select_range(&word, &end).unwrap();
                    let rect = reading.highlight_rects(&selection)[0];
                    (
                        (rect.x + rect.width / 2) as f32,
                        (rect.y + rect.height / 2) as f32,
                    )
                };
                (point(0, "The".len()), point("The ".len(), "first".len()))
            };
            let location = app.current_history_location();
            let selected_text = |app: &Reader| {
                if pdf {
                    app.pdf_selection.as_ref().unwrap().text().to_owned()
                } else {
                    app.selection.as_ref().unwrap().text.clone()
                }
            };
            assert_eq!(app.input(Input::LongTap(first.0, first.1)), Change::Partial);
            assert!(!app.selection_mode);
            let first_word = selected_text(&app);
            let select = app.selection_button(SelectionAction::Select);
            let mut view = canvas(&app, ReadingViewport::PORTRAIT);
            assert!(select.w >= 100 && select.h >= 100);
            if !pdf {
                press(&app, &mut view, select, false);
                capture(&app, &mut view, "selection-select-action.png", false);
            }
            tap(&mut app, select);
            assert!(app.selection_mode);
            assert_eq!(selected_text(&app), first_word);
            assert_eq!(
                app.input(Input::LongTap(second.0, second.1)),
                Change::Partial
            );
            let range = selected_text(&app);
            assert!(range.starts_with(&first_word) && range.len() > first_word.len());
            let id = app.open_book_id().unwrap();
            let state = app.library.state(id).unwrap();
            assert!(state.highlights.is_empty() && state.pdf_highlights.is_empty());
            let highlight = app.selection_button(SelectionAction::Highlight);
            tap(&mut app, highlight);
            assert!(!app.selection_mode);
            let state = app.library.state(id).unwrap();
            if pdf {
                assert_eq!(state.pdf_highlights[0].text, range);
            } else {
                assert_eq!(state.highlights[0].selection.text, range);
            }
            assert_eq!(app.current_history_location(), location);
            assert_eq!(
                app.controls.selection_long_press_action,
                SelectionLongPressAction::Ask
            );
        }
    }

    #[test]
    fn popup_avoids_selected_text_and_the_done_control() {
        for (bounds, large) in [
            (Rect::new(0, 12, 80, 45), false),
            (Rect::new(WIDTH as i32 - 100, 760, 100, 45), true),
            (
                Rect::new(0, 8, WIDTH as i32, PAGE_HEIGHT as i32 - 16),
                false,
            ),
        ] {
            let popup = SelectionPopup::new(
                ReadingViewport::PORTRAIT,
                Some(bounds),
                SelectionPopupPosition::Highlight,
                large,
                true,
                false,
                false,
                false,
                None,
                None,
                None,
            );
            let rect = popup.rect;
            assert!(rect.x >= 16 && rect.right() <= WIDTH as i32 - 16);
            assert!(rect.bottom() <= DONE.y || rect.right() < DONE.x);
            assert!(rect.y >= bounds.bottom() || rect.bottom() <= bounds.y);
            assert!(rect.bottom() <= primitive_app::HEIGHT as i32 - 10);
            for (action, button) in popup.buttons() {
                assert_eq!(
                    popup.action_at(
                        (button.x + button.w / 2) as f32,
                        (button.y + button.h / 2) as f32
                    ),
                    Some(action),
                );
            }
        }
    }

    #[test]
    fn formula_selection_keeps_text_actions_and_hides_range_only_actions() {
        let popup = SelectionPopup::new(
            ReadingViewport::PORTRAIT,
            Some(Rect::new(210, 520, 180, 44)),
            SelectionPopupPosition::Highlight,
            false,
            true,
            true,
            true,
            false,
            None,
            None,
            None,
        )
        .with_follow_link(true)
        .with_mathml_only(true);
        let actions: Vec<_> = popup.buttons().map(|(action, _)| action).collect();
        assert!(actions.contains(&SelectionAction::Copy));
        assert!(actions.contains(&SelectionAction::Highlight));
        for unavailable in [
            SelectionAction::Select,
            SelectionAction::Chapter,
            SelectionAction::Html,
            SelectionAction::Hyphenate,
            SelectionAction::FollowLink,
        ] {
            assert!(!actions.contains(&unavailable));
        }
    }

    #[test]
    fn rtl_selection_popup_mirrors_actions_and_keeps_the_reader_done_target() {
        let bounds = Rect::new(210, 520, 180, 44);
        let ltr = SelectionPopup::new(
            ReadingViewport::PORTRAIT,
            Some(bounds),
            SelectionPopupPosition::Highlight,
            false,
            true,
            true,
            true,
            false,
            None,
            None,
            None,
        )
        .with_follow_link(true);
        let rtl = SelectionPopup::new(
            ReadingViewport::PORTRAIT,
            Some(bounds),
            SelectionPopupPosition::Highlight,
            false,
            true,
            true,
            true,
            false,
            None,
            None,
            None,
        )
        .with_follow_link(true)
        .with_rtl(true);
        assert_eq!(rtl.rect.x, ltr.rect.x);
        assert_eq!(rtl.rect.y, ltr.rect.y);
        assert_eq!(rtl.rect.w, ltr.rect.w);
        assert_eq!(rtl.rect.h, ltr.rect.h);
        assert_eq!(
            rtl.buttons().map(|(action, _)| action).collect::<Vec<_>>(),
            ltr.buttons().map(|(action, _)| action).collect::<Vec<_>>()
        );
        for ((action, ltr_rect), (rtl_action, rtl_rect)) in ltr.buttons().zip(rtl.buttons()) {
            assert_eq!(rtl_action, action);
            assert_eq!(
                rtl_rect.x,
                ltr.rect.x + ltr.rect.w - (ltr_rect.right() - ltr.rect.x),
                "{action:?}"
            );
            assert_eq!(rtl_rect.y, ltr_rect.y, "{action:?}");
            assert_eq!(rtl_rect.w, ltr_rect.w, "{action:?}");
            assert_eq!(rtl_rect.h, ltr_rect.h, "{action:?}");
            assert_eq!(
                rtl.action_at(
                    (rtl_rect.x + rtl_rect.w / 2) as f32,
                    (rtl_rect.y + rtl_rect.h / 2) as f32
                ),
                Some(action)
            );
        }
        let ltr_done = ltr.done_rect();
        let rtl_done = rtl.done_rect();
        assert_eq!(rtl_done, ltr_done);

        let footer_ltr = SelectionPopup::new(
            ReadingViewport::PORTRAIT,
            None,
            SelectionPopupPosition::Highlight,
            false,
            true,
            false,
            false,
            false,
            None,
            None,
            None,
        );
        let footer_rtl = SelectionPopup::new(
            ReadingViewport::PORTRAIT,
            None,
            SelectionPopupPosition::Highlight,
            false,
            true,
            false,
            false,
            false,
            None,
            None,
            None,
        )
        .with_rtl(true);
        assert_eq!(footer_rtl.rect.x, footer_ltr.rect.x);
        assert!(footer_ltr.rect.right() < footer_ltr.done_rect().x);
        assert!(footer_rtl.rect.right() < footer_rtl.done_rect().x);
    }

    #[test]
    fn fixed_popup_positions_match_the_reading_page_edges_and_center() {
        let height = 224;
        let width = 950;
        for (position, y) in [
            (SelectionPopupPosition::Top, 16),
            (
                SelectionPopupPosition::Center,
                (PAGE_HEIGHT as i32 - height) / 2,
            ),
            (
                SelectionPopupPosition::Bottom,
                PAGE_HEIGHT as i32 - height - 16,
            ),
        ] {
            let popup = SelectionPopup::new(
                ReadingViewport::PORTRAIT,
                Some(Rect::new(400, 700, 120, 50)),
                position,
                false,
                true,
                false,
                false,
                false,
                None,
                None,
                None,
            );
            assert_eq!(
                popup.rect,
                Rect::new((WIDTH as i32 - width) / 2, y, width, height)
            );
            assert!(
                popup
                    .buttons()
                    .all(|(_, rect)| popup.rect.contains(rect.x as f32, rect.y as f32))
            );
        }
    }

    #[test]
    fn select_mode_has_full_size_cancel_copy_and_highlight_buttons() {
        let popup = SelectionPopup::new(
            ReadingViewport::PORTRAIT,
            Some(Rect::new(420, 650, 180, 80)),
            SelectionPopupPosition::Center,
            false,
            true,
            true,
            false,
            true,
            None,
            None,
            None,
        );
        assert_eq!(popup.rect.y, PAGE_HEIGHT as i32 - 196);
        assert_eq!(popup.buttons().count(), 3);
        assert_eq!(
            popup
                .buttons()
                .map(|(action, _)| action)
                .collect::<Vec<_>>(),
            [
                SelectionAction::Cancel,
                SelectionAction::Copy,
                SelectionAction::Highlight
            ]
        );
        for (action, rect) in popup.buttons() {
            assert_eq!(
                popup.action_at((rect.x + rect.w / 2) as f32, (rect.y + rect.h / 2) as f32,),
                Some(action)
            );
            assert!(rect.w >= 100 && rect.h >= 100);
        }
        assert!(popup.rect.bottom() < PAGE_HEIGHT as i32);
    }

    #[test]
    fn highlight_prompt_buttons_remain_full_size_inside_the_page() {
        for (stage, minimum_count) in [
            (HighlightPromptStage::Style, HighlightStyle::ALL.len() + 1),
            (HighlightPromptStage::Color, HighlightColor::ALL.len() + 1),
        ] {
            let popup = SelectionPopup::new(
                ReadingViewport::PORTRAIT,
                Some(Rect::new(450, 700, 180, 60)),
                SelectionPopupPosition::Highlight,
                false,
                true,
                false,
                false,
                false,
                Some(stage),
                None,
                None,
            );
            assert_eq!(popup.buttons().count(), minimum_count);
            assert!(popup.rect.x >= 16 && popup.rect.right() <= WIDTH as i32 - 16);
            assert!(popup.rect.y >= 16 && popup.rect.bottom() <= PAGE_HEIGHT as i32 - 16);
            for (action, rect) in popup.buttons() {
                assert!(rect.w >= 100 && rect.h >= 100, "{action:?}: {rect:?}");
                assert!(popup.rect.contains(rect.x as f32, rect.y as f32));
                assert_eq!(
                    popup.action_at((rect.x + rect.w / 2) as f32, (rect.y + rect.h / 2) as f32),
                    Some(action)
                );
            }
        }
    }
}
