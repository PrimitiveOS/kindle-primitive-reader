//! Edit the anchored extent of a saved highlight while leaving its note in place.
use super::{
    CAPTION, Canvas, Change, HistoryLocation, Input, Reader, ReadingPosition, Rect, Result, Screen,
    TextSelection,
};
use crate::session::Reading;

use crate::fixed_session::{FixedJump, WordAtTouch};
use crate::library::PdfHighlight;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum TextBoundary {
    #[default]
    Start,
    End,
}

pub(super) enum Draft {
    Text {
        original: TextSelection,
        current: TextSelection,
    },
    Fixed {
        original: PdfHighlight,
        current: PdfHighlight,
    },
}

impl Draft {
    fn changed(&self) -> bool {
        match self {
            Self::Text { original, current } => original != current,
            Self::Fixed { original, current } => original != current,
        }
    }
}

pub(super) struct RangeEdit {
    pub(super) index: usize,
    pub(super) draft: Draft,
    text_boundary: TextBoundary,
    flow: Option<usize>,
    origin: HistoryLocation,
    /// Opened with "Extend highlight" and no boundary chosen yet: a tap past the far
    /// end extends toward it. Choosing Start or End with the toggle turns this off.
    extending: bool,
}

impl Reader {
    /// Apply one KOReader-style saved-highlight boundary nudge from its popup.
    /// The existing range editor supplies the provider-aware word/grapheme
    /// rules and anchored history behavior; this wrapper commits that single
    /// operation without exposing the full-page editor workflow.
    pub(super) fn adjust_saved_highlight_boundary(
        &mut self,
        index: usize,
        start: bool,
        direction: i8,
        by_character: bool,
    ) -> Result<()> {
        self.highlight_index = index;
        self.begin_saved_boundary_adjustment(index)?;
        let result = (|| {
            let endpoint_page = self.paged_boundary_position(start)?;
            if let Some(position) = &endpoint_page {
                self.restore_position(position)?;
            }
            self.nudge_range_boundary(start, direction, by_character, true, true)?;
            if endpoint_page.is_some() {
                let origin = self
                    .range_edit
                    .as_ref()
                    .ok_or("No selection is being edited")?
                    .origin
                    .position
                    .clone();
                self.restore_position(&origin)?;
            }
            self.finish_range(true)
        })();
        if result.is_err() && self.range_edit.is_some() {
            let _ = self.finish_range(false);
        }
        result
    }

    fn begin_saved_boundary_adjustment(&mut self, index: usize) -> Result<()> {
        if self.range_edit.is_some() {
            return Err("A highlight range is already being edited".into());
        }
        let origin = self
            .current_history_location()
            .ok_or("The reading position is unavailable")?;
        let draft = if let Some(active) = &self.active {
            let original = self
                .library
                .state(active.id)
                .and_then(|book| book.highlights.get(index))
                .filter(|mark| mark.edited_text.is_none())
                .ok_or("That source highlight is unavailable")?
                .selection
                .clone();
            Draft::Text {
                current: original.clone(),
                original,
            }
        } else if let Some(fixed) = &self.fixed {
            let original = self
                .library
                .state(fixed.id)
                .and_then(|book| book.pdf_highlights.get(index))
                .filter(|mark| mark.edited_text.is_none())
                .ok_or("That source highlight is unavailable")?
                .clone();
            Draft::Fixed {
                current: original.clone(),
                original,
            }
        } else {
            return Err("Open a saved highlight first".into());
        };
        let flow = self.active.as_ref().and_then(|active| {
            active
                .reading
                .custom_flow_map()
                .map(|flows| flows.flow(active.reading.page))
        });
        self.highlight_index = index;
        self.range_edit = Some(RangeEdit {
            index,
            draft,
            text_boundary: TextBoundary::Start,
            flow,
            origin,
            extending: false,
        });
        self.sync_auto_turn(std::time::Instant::now());
        Ok(())
    }

    pub(super) fn begin_extending_highlight(&mut self) -> Result<()> {
        let index = self.highlight_index;
        let edited = if let Some(fixed) = &self.fixed {
            self.library
                .state(fixed.id)
                .and_then(|book| book.pdf_highlights.get(index))
                .is_some_and(|mark| mark.edited_text.is_some())
        } else if let Some(active) = &self.active {
            self.library
                .state(active.id)
                .and_then(|book| book.highlights.get(index))
                .is_some_and(|mark| mark.edited_text.is_some())
        } else {
            false
        };
        if edited {
            return Err(
                "Reset the edited text before changing this highlight's source range".into(),
            );
        }
        let origin = self
            .current_history_location()
            .ok_or("The reading position is unavailable")?;
        let draft = if let Some(active) = &self.active {
            let original = self
                .library
                .state(active.id)
                .and_then(|book| book.highlights.get(index))
                .ok_or("That highlight is unavailable")?
                .selection
                .clone();
            let chapter = active
                .reading
                .probe
                .chapter_index(&original.start.chapter)
                .ok_or("The saved chapter is unavailable")?;
            self.restore_position(&super::ReadingPosition {
                chapter,
                page: 0,
                anchor: Some(original.start.clone()),
            })?;
            self.show(Screen::Book);
            Draft::Text {
                current: original.clone(),
                original,
            }
        } else if let Some(fixed) = &self.fixed {
            let original = self
                .library
                .state(fixed.id)
                .and_then(|book| book.pdf_highlights.get(index))
                .ok_or("That highlight is unavailable")?
                .clone();
            self.jump_fixed(original.page, FixedJump::regions(&original.bounds))?;
            self.show(Screen::Fixed);
            Draft::Fixed {
                current: original.clone(),
                original,
            }
        } else {
            return Err("Open a saved highlight first".into());
        };
        let flow = self.active.as_ref().and_then(|active| {
            active
                .reading
                .custom_flow_map()
                .map(|flows| flows.flow(active.reading.page))
        });
        self.range_edit = Some(RangeEdit {
            index,
            draft,
            text_boundary: TextBoundary::Start,
            flow,
            origin,
            extending: true,
        });
        self.sync_auto_turn(std::time::Instant::now());
        Ok(())
    }

    pub(super) fn range_input(&mut self, input: Input) -> Change {
        let viewport = self.reading_viewport();
        let controls = self.range_controls();
        let finish = match input {
            Input::Tap(x, y) if controls[0].contains(x, y) => Some(false),
            Input::Tap(x, y) if controls[6].contains(x, y) => Some(true),
            Input::Tap(x, y) if viewport.done().contains(x, y) => {
                if let Err(error) = self.finish_range(false) {
                    return self.report(error);
                }
                return self.exit();
            }
            _ => None,
        };
        if let Some(save) = finish {
            return match self.finish_range(save) {
                Ok(()) => Change::Partial,
                Err(error) => self.report(error),
            };
        }
        if let Input::Tap(x, y) = input {
            if controls[5].contains(x, y) {
                let edit = self.range_edit.as_mut().expect("range editor is active");
                edit.extending = false;
                edit.text_boundary = match edit.text_boundary {
                    TextBoundary::Start => TextBoundary::End,
                    TextBoundary::End => TextBoundary::Start,
                };
                self.notice = Some(match edit.text_boundary {
                    TextBoundary::Start => "Tap page to set start".into(),
                    TextBoundary::End => "Tap page to set end".into(),
                });
                return Change::Partial;
            }
        }
        if let Input::Tap(x, y) | Input::LongTap(x, y) = input {
            if let Some(tool) = controls[1..5].iter().position(|rect| rect.contains(x, y)) {
                let character_step = matches!(input, Input::LongTap(_, _));
                let text_is_rolling = self
                    .active
                    .as_ref()
                    .is_some_and(|active| active.reading.is_continuous());
                if character_step && !text_is_rolling {
                    return Change::None;
                }
                let (start, direction) = match tool {
                    0 => (true, -1),
                    1 => (true, 1),
                    2 => (false, -1),
                    _ => (false, 1),
                };
                return match self.nudge_range_boundary(
                    start,
                    direction,
                    character_step,
                    false,
                    false,
                ) {
                    Ok(()) => Change::Partial,
                    Err(error) => self.report(error),
                };
            }
        }
        // Taps in the editor row that miss every control do nothing. This guard must follow
        // the control handlers: placed before them it swallowed the Start/End toggle and all
        // four boundary buttons, since every control lies inside the row.
        let editor_top = controls[0].y - 32;
        if matches!(input, Input::Tap(_, y) | Input::LongTap(_, y) if y >= editor_top as f32) {
            return Change::None;
        }
        if let Input::Tap(x, y) = input
            && self.range_edit.is_some()
        {
            if y >= 0.0 && y < viewport.page_height() as f32 {
                let is_fixed = self
                    .range_edit
                    .as_ref()
                    .is_some_and(|edit| matches!(&edit.draft, Draft::Fixed { .. }));
                if is_fixed {
                    let selected = match self.fixed.as_ref() {
                        Some(fixed) => fixed.reading.select_word(x, y),
                        None => return self.report("No open fixed-page document"),
                    };
                    return match selected {
                        Ok(WordAtTouch::Ready(Some(word))) => match self.set_fixed_boundary(word) {
                            Ok(()) => Change::Partial,
                            Err(error) => self.report(error),
                        },
                        Ok(WordAtTouch::Ready(None)) => Change::None,
                        Ok(WordAtTouch::Recognize { page, .. }) => {
                            self.report(format!("Run OCR on page {} first", page + 1))
                        }
                        Err(error) => self.report(error),
                    };
                }
                let (anchor, word) = self.active.as_ref().map_or((None, None), |active| {
                    (
                        active
                            .reading
                            .probe
                            .text_position_at(active.reading.page, x, y),
                        active.reading.word_at(x, y),
                    )
                });
                return anchor.map_or(Change::None, |anchor| {
                    match self.set_text_boundary_with_word(anchor, word) {
                        Ok(()) => Change::Partial,
                        Err(error) => self.report(error),
                    }
                });
            }
            return Change::None;
        }
        if let Input::Tap(x, y) | Input::LongTap(x, y) = input {
            let Some(edit) = self.range_edit.as_mut() else {
                return Change::None;
            };
            let update = match &mut edit.draft {
                Draft::Text { current, .. } => {
                    let Some(reading) = self.active.as_ref().map(|a| &a.reading) else {
                        return Change::None;
                    };
                    let Some(word) = reading.word_at(x, y) else {
                        return Change::None;
                    };
                    Self::text_range_by_word(reading, current, &word).map(|draft| *current = draft)
                }
                Draft::Fixed { current, .. } => {
                    let Some(reading) = self.fixed.as_ref().map(|a| &a.reading) else {
                        return Change::None;
                    };
                    match reading.select_word(x, y) {
                        Ok(WordAtTouch::Ready(Some(word))) => reading
                            .extend_saved_mark(current, &word)
                            .map(|draft| *current = draft),
                        Ok(WordAtTouch::Ready(None)) => return Change::None,
                        Ok(WordAtTouch::Recognize { page, .. }) => {
                            Err(format!("Run OCR on page {} first", page + 1).into())
                        }
                        Err(error) => Err(error),
                    }
                }
            };
            return match update {
                Ok(()) => {
                    self.notice = None;
                    Change::Partial
                }
                Err(error) => self.report(error),
            };
        }
        if let Some(active) = &mut self.active {
            use primitive_app::App;
            active.reading.input(input)
        } else if let Some(fixed) = &mut self.fixed {
            match fixed.reading.input(input) {
                Ok(true) => Change::Partial,
                Ok(false) => Change::None,
                Err(error) => self.report(error),
            }
        } else {
            Change::None
        }
    }

    pub(super) fn range_controls(&self) -> [Rect; 7] {
        let viewport = self.reading_viewport();
        let (width, height) = viewport.dimensions();
        let left_width = (width as i32 - 155).max(7 * 48);
        let margin = 8;
        let gap = 4;
        let slot = ((left_width - 2 * margin - 6 * gap) / 7).max(1);
        // The 74 px reading footer is too short for the 100 px minimum Kindle
        // touch target. Expand this temporary editor into the last 26 px of
        // the page so all boundary controls retain full-size hit areas.
        let row_y = height as i32 - 100;
        let row_height = 100;
        std::array::from_fn(|index| {
            Rect::new(
                margin + index as i32 * (slot + gap),
                row_y,
                slot,
                row_height,
            )
        })
    }

    fn nudge_range_boundary(
        &mut self,
        start: bool,
        direction: i8,
        by_character: bool,
        restrict_fixed_page: bool,
        allow_other_text_pages: bool,
    ) -> Result<()> {
        let (current_text, current_fixed, allowed_flow) = {
            let edit = self
                .range_edit
                .as_ref()
                .ok_or("No selection is being edited")?;
            match &edit.draft {
                Draft::Text { current, .. } => (Some(current.clone()), None, edit.flow),
                Draft::Fixed { current, .. } => (None, Some(current.clone()), None),
            }
        };
        if let Some(current) = current_text {
            let (adjusted, reveal) = {
                let reading = &self.active.as_ref().ok_or("No open book")?.reading;
                let allow_other_pages =
                    allow_other_text_pages || reading.can_reveal_rolling_anchor();
                let adjusted = if by_character {
                    let edge = if start { &current.start } else { &current.end };
                    let next = reading
                        .adjacent_saved_grapheme(edge, direction, allow_other_pages, allowed_flow)
                        .ok_or("No character at that highlight edge")?;
                    let (new_start, new_end) = if start {
                        (next, current.end.clone())
                    } else {
                        (current.start.clone(), next)
                    };
                    reading.anchored_quote(&new_start, &new_end)?
                } else {
                    let edge = if start { &current.start } else { &current.end };
                    let relation = match (start, direction > 0) {
                        (true, false) | (false, false) => crate::selection::AdjacentWord::Before,
                        (true, true) => crate::selection::AdjacentWord::AtOrAfter,
                        (false, true) => crate::selection::AdjacentWord::After,
                    };
                    let word = reading
                        .adjacent_saved_word(edge, relation, allow_other_pages, allowed_flow)
                        .ok_or("No word at that highlight edge")?;
                    let expands = (start && direction < 0) || (!start && direction > 0);
                    if expands {
                        reading.extend_saved_quote(&current, &word)?
                    } else {
                        Self::shrink_range_by_word(reading, &current, &word, start)?
                    }
                };
                let boundary = if start {
                    adjusted.start.clone()
                } else {
                    adjusted.end.clone()
                };
                let reveal = allow_other_pages.then_some((boundary, start));
                (adjusted, reveal)
            };
            if let Some((anchor, is_start)) = reveal {
                self.active
                    .as_mut()
                    .ok_or("No open book")?
                    .reading
                    .reveal_rolling_anchor(&anchor, is_start, allowed_flow)?;
            }
            let edit = self
                .range_edit
                .as_mut()
                .ok_or("No selection is being edited")?;
            let Draft::Text { current, .. } = &mut edit.draft else {
                return Err("The text selection changed while editing".into());
            };
            *current = adjusted;
        } else if let Some(current) = current_fixed {
            if by_character {
                return Err("Fixed-page highlights move by word".into());
            }
            let adjusted = self
                .fixed
                .as_ref()
                .ok_or("No open fixed-page document")?
                .reading
                .step_saved_mark_boundary(&current, start, direction)?;
            if restrict_fixed_page {
                let original_page = if start {
                    current.page
                } else {
                    current
                        .parts()
                        .last()
                        .map_or(current.page, |(page, _, _)| page)
                };
                let adjusted_page = if start {
                    adjusted.page
                } else {
                    adjusted
                        .parts()
                        .last()
                        .map_or(adjusted.page, |(page, _, _)| page)
                };
                if adjusted_page != original_page {
                    return Err("A saved highlight boundary cannot cross a page here".into());
                }
            }
            let target = if start {
                Some((adjusted.page, adjusted.bounds.as_slice()))
            } else {
                adjusted
                    .parts()
                    .last()
                    .map(|(page, bounds, _)| (page, bounds))
            };
            if let Some((page, bounds)) = target
                && !self.fixed.as_ref().is_some_and(|fixed| {
                    fixed.reading.is_continuous()
                        && fixed.reading.visible_pages().any(|visible| visible == page)
                })
                && self
                    .fixed
                    .as_ref()
                    .is_some_and(|fixed| fixed.reading.page() != page)
            {
                self.jump_fixed(page, FixedJump::regions(bounds))?;
            }
            let edit = self
                .range_edit
                .as_mut()
                .ok_or("No selection is being edited")?;
            let Draft::Fixed { current, .. } = &mut edit.draft else {
                return Err("The fixed-page selection changed while editing".into());
            };
            *current = adjusted;
        } else {
            return Err("No selection is being edited".into());
        }
        self.notice = Some("Highlight boundary adjusted".into());
        Ok(())
    }

    /// Return a temporary paged-text position at the saved edge when that
    /// edge is outside the current page. Boundary actions can then use the
    /// normal word/grapheme rules from the endpoint and restore the reader's
    /// exact original location before committing the annotation.
    fn paged_boundary_position(&self, start: bool) -> Result<Option<ReadingPosition>> {
        let edit = self
            .range_edit
            .as_ref()
            .ok_or("No selection is being edited")?;
        let Draft::Text { current, .. } = &edit.draft else {
            return Ok(None);
        };
        let reading = &self.active.as_ref().ok_or("No open book")?.reading;
        if reading.can_reveal_rolling_anchor() {
            return Ok(None);
        }
        let anchor = if start {
            current.start.clone()
        } else {
            current.end.clone()
        };
        let chapter = reading
            .probe
            .chapter_index(&anchor.chapter)
            .ok_or("The highlight edge belongs to an unavailable chapter")?;
        let mut loaded;
        let probe = if let Some(probe) = reading.probe_for_chapter(chapter) {
            probe
        } else {
            loaded = reading.config.chapter(chapter)?;
            if edit.flow.is_some() {
                loaded.flow_pages = Some(
                    reading
                        .custom_flow_map_for_chapter(chapter, loaded.page_count())
                        .ok_or("The active reading flow is unavailable")?,
                );
            }
            &loaded
        };
        let page = probe
            .page_for(&anchor)
            .ok_or("The highlight edge has no rendered position")?;
        if let Some(flow) = edit.flow {
            let pages = reading
                .custom_flow_map_for_chapter(chapter, probe.page_count())
                .ok_or("The active reading flow is unavailable")?;
            if !pages.allows_flow_page(page, flow) {
                return Err("The highlight edge is outside the active reading flow".into());
            }
        }
        if chapter == reading.chapter && page == reading.page {
            return Ok(None);
        }
        Ok(Some(ReadingPosition {
            chapter,
            page,
            anchor: Some(anchor),
        }))
    }

    fn finish_range(&mut self, save: bool) -> Result<()> {
        let edit = self
            .range_edit
            .as_ref()
            .ok_or("No selection is being edited")?;
        let origin = edit.origin.clone();
        if save {
            if !edit.draft.changed() {
                return Err("Choose a word outside the saved highlight".into());
            }
            if let Draft::Text { current, .. } = &edit.draft {
                self.active
                    .as_ref()
                    .ok_or("No open book")?
                    .reading
                    .ensure_supported_quote_span(&current.start, &current.end)?;
            }
            let chapter_title = match &edit.draft {
                Draft::Text { original, current } if original.start != current.start => {
                    Some(self.highlight_chapter_title(&current.start))
                }
                Draft::Fixed { original, current } if original.page != current.page => {
                    Some(self.fixed_chapter_title(current.page))
                }
                _ => None,
            };
            let book = self.open_book_id().ok_or("The book is unavailable")?;
            let state = self
                .library
                .state_mut(book)
                .ok_or("The library entry is unavailable")?;
            let screen = match &edit.draft {
                Draft::Text { original, current } => {
                    let mark = state
                        .highlights
                        .get_mut(edit.index)
                        .filter(|mark| &mark.selection == original)
                        .ok_or("The original highlight changed")?;
                    mark.selection = current.clone();
                    mark.updated_at = crate::mark_time::now();
                    if let Some(chapter_title) = chapter_title {
                        mark.chapter_title = chapter_title;
                    }
                    Screen::Book
                }
                Draft::Fixed { original, current } => {
                    let mark = state
                        .pdf_highlights
                        .get_mut(edit.index)
                        .filter(|mark| &**mark == original)
                        .ok_or("The original highlight changed")?;
                    *mark = current.clone();
                    mark.updated_at = crate::mark_time::now();
                    if let Some(chapter_title) = chapter_title {
                        mark.chapter_title = chapter_title;
                    }
                    Screen::Fixed
                }
            };
            self.range_edit = None;
            self.mark_book_changed();
            if self.current_history_location().as_ref() != Some(&origin) {
                self.push_history(origin);
            }
            self.saved_popup = None;
            self.show(screen);
            self.notice = Some("Highlight extended".into());
        } else {
            self.go_to_location(&origin)?;
            self.range_edit = None;
            if self.saved_popup.is_some() {
                self.return_to_saved_mark();
            } else {
                self.show(Screen::Annotation);
            }
        }
        Ok(())
    }

    fn text_range_by_word(
        reading: &Reading,
        current: &TextSelection,
        word: &TextSelection,
    ) -> Result<TextSelection> {
        // Long-pressing a complete edge word trims that word, including when
        // the saved quote spans a chapter boundary. Keep at least one word and
        // retain range union for words outside the current passage.
        if word.start == current.start && word.end == current.end {
            return Err("Keep at least one word selected".into());
        }
        if word.start == current.start
            && reading.compare_text_anchors(&word.end, &current.end)
                == Some(std::cmp::Ordering::Less)
        {
            let chapter = reading
                .probe
                .chapter_index(&word.start.chapter)
                .ok_or("The saved section is unavailable")?;
            let loaded;
            let probe = if chapter == reading.chapter {
                &reading.probe
            } else {
                loaded = reading.config.chapter(chapter)?;
                &loaded
            };
            let start = skip_space_after_word(probe, &word.end, &current.end);
            if reading.compare_text_anchors(&start, &current.end) != Some(std::cmp::Ordering::Less)
            {
                return Err("Keep at least one word selected".into());
            }
            return reading.anchored_quote(&start, &current.end);
        }
        if word.end == current.end
            && reading.compare_text_anchors(&current.start, &word.start)
                == Some(std::cmp::Ordering::Less)
        {
            let chapter = reading
                .probe
                .chapter_index(&word.start.chapter)
                .ok_or("The saved section is unavailable")?;
            let loaded;
            let probe = if chapter == reading.chapter {
                &reading.probe
            } else {
                loaded = reading.config.chapter(chapter)?;
                &loaded
            };
            let end = trim_space_before_word(probe, &current.start, &word.start);
            if reading.compare_text_anchors(&current.start, &end) != Some(std::cmp::Ordering::Less)
            {
                return Err("Keep at least one word selected".into());
            }
            return reading.anchored_quote(&current.start, &end);
        }
        reading.extend_saved_quote(current, word)
    }

    fn shrink_range_by_word(
        reading: &Reading,
        current: &TextSelection,
        word: &TextSelection,
        start: bool,
    ) -> Result<TextSelection> {
        let chapter = reading
            .probe
            .chapter_index(&word.start.chapter)
            .ok_or("The saved section is unavailable")?;
        let loaded;
        let probe = if chapter == reading.chapter {
            &reading.probe
        } else {
            loaded = reading.config.chapter(chapter)?;
            &loaded
        };
        let (new_start, new_end) = if start {
            let boundary_is_inside_word = reading
                .compare_text_anchors(&word.start, &current.start)
                .is_some_and(|order| !order.is_gt());
            let next_start = if boundary_is_inside_word {
                skip_space_after_word(probe, &word.end, &current.end)
            } else {
                word.start.clone()
            };
            (next_start, current.end.clone())
        } else {
            let previous_end = if word.end == current.end {
                trim_space_before_word(probe, &current.start, &word.start)
            } else {
                word.start.clone()
            };
            (current.start.clone(), previous_end)
        };
        if reading.compare_text_anchors(&new_start, &new_end) != Some(std::cmp::Ordering::Less) {
            return Err("Keep at least one word selected".into());
        }
        reading.anchored_quote(&new_start, &new_end)
    }

    pub(super) fn set_text_boundary(&mut self, anchor: crate::Anchor) -> Result<()> {
        self.set_text_boundary_with_word(anchor, None)
    }

    /// `word` is the tapped word: a tap outside the passage takes it whole.
    fn set_text_boundary_with_word(
        &mut self,
        anchor: crate::Anchor,
        word: Option<TextSelection>,
    ) -> Result<()> {
        let (boundary, start, end, allowed_flow) = {
            let edit = self
                .range_edit
                .as_ref()
                .ok_or("No selection is being edited")?;
            let Draft::Text { current, .. } = &edit.draft else {
                return Err("Character boundaries are available for text highlights".into());
            };
            (
                edit.text_boundary,
                current.start.clone(),
                current.end.clone(),
                edit.flow,
            )
        };
        if let Some(flow) = allowed_flow {
            let reading = &self.active.as_ref().ok_or("No open book")?.reading;
            let page = reading
                .probe
                .page_for(&anchor)
                .ok_or("Boundary cannot be placed there")?;
            if reading
                .custom_flow_map()
                .is_none_or(|pages| !pages.allows_flow_page(page, flow))
            {
                return Err("Boundary must stay in the active reading flow".into());
            }
        }
        // As in KOReader, a tap past either end extends that end; the Start/End
        // toggle chooses only for taps inside the current passage.
        let (boundary, anchor) = {
            let reading = &self.active.as_ref().ok_or("No open book")?.reading;
            if reading.compare_text_anchors(&anchor, &start) == Some(std::cmp::Ordering::Less) {
                (TextBoundary::Start, word.map_or(anchor, |word| word.start))
            } else if reading.compare_text_anchors(&anchor, &end)
                == Some(std::cmp::Ordering::Greater)
            {
                (TextBoundary::End, word.map_or(anchor, |word| word.end))
            } else {
                (boundary, anchor)
            }
        };
        let (start, end) = match boundary {
            TextBoundary::Start => (anchor, end),
            TextBoundary::End => (start, anchor),
        };
        let current = self
            .active
            .as_ref()
            .ok_or("No open book")?
            .reading
            .anchored_quote(&start, &end)
            .map_err(|_| "Boundary cannot be placed there")?;
        let edit = self
            .range_edit
            .as_mut()
            .ok_or("No selection is being edited")?;
        let Draft::Text { current: draft, .. } = &mut edit.draft else {
            return Err("Character boundaries are available for text highlights".into());
        };
        *draft = current;
        self.notice = Some("Boundary adjusted".into());
        Ok(())
    }

    fn set_fixed_boundary(&mut self, word: crate::fixed_session::PdfSelection) -> Result<()> {
        let (boundary, current, extending) = {
            let edit = self
                .range_edit
                .as_ref()
                .ok_or("No selection is being edited")?;
            let Draft::Fixed { current, .. } = &edit.draft else {
                return Err("Word boundaries are available for fixed-page highlights".into());
            };
            (edit.text_boundary, current.clone(), edit.extending)
        };
        let reading = &self
            .fixed
            .as_ref()
            .ok_or("No open fixed-page document")?
            .reading;
        let start = boundary == TextBoundary::Start;
        // While extending, a tap beyond the opposite end extends the highlight toward
        // it, as KOReader's extend does. Explicit boundary edits still refuse an
        // inverted range.
        let adjusted = reading
            .set_saved_mark_boundary(&current, &word, start)
            .or_else(|error| {
                if !extending {
                    return Err(error);
                }
                reading
                    .set_saved_mark_boundary(&current, &word, !start)
                    .map_err(|_| error)
            })?;
        let edit = self
            .range_edit
            .as_mut()
            .ok_or("No selection is being edited")?;
        let Draft::Fixed { current, .. } = &mut edit.draft else {
            return Err("Word boundaries are available for fixed-page highlights".into());
        };
        *current = adjusted;
        self.notice = Some("Boundary adjusted".into());
        Ok(())
    }

    pub(super) fn draw_range_tools(&self, canvas: &mut Canvas) {
        let Some(edit) = &self.range_edit else { return };
        let viewport = self.reading_viewport();
        let (width, height) = viewport.dimensions();
        let controls = self.range_controls();
        let editor_top = controls[0].y - 32;
        canvas.fill(
            Rect::new(
                0,
                editor_top,
                width as i32 - 155,
                height as i32 - editor_top,
            ),
            255,
        );
        canvas.text(
            Rect::new(12, editor_top, width as i32 - 180, 28),
            self.notice.as_deref().unwrap_or_else(|| match edit.draft {
                Draft::Text { .. } => {
                    "Tap Start/End to move by word; hold to move by character while scrolling"
                }
                Draft::Fixed { .. } => "Tap Start/End to move a word boundary",
            }),
            CAPTION,
        );
        canvas.button(controls[0], "Cancel", false, false);
        canvas.button(controls[1], "Start -", false, false);
        canvas.button(controls[2], "Start +", false, false);
        canvas.button(controls[3], "End -", false, false);
        canvas.button(controls[4], "End +", false, false);
        canvas.button(
            controls[5],
            match edit.text_boundary {
                TextBoundary::Start => "Set Start",
                TextBoundary::End => "Set End",
            },
            true,
            false,
        );
        canvas.button(controls[6], "Apply", edit.draft.changed(), false);
    }
}

fn skip_space_after_word(
    probe: &crate::Probe,
    word_end: &crate::Anchor,
    selection_end: &crate::Anchor,
) -> crate::Anchor {
    let mut start = word_end.clone();
    if word_end.raw_caret.is_some()
        || selection_end.raw_caret.is_some()
        || word_end.chapter != selection_end.chapter
        || word_end.block != selection_end.block
        || word_end.offset > selection_end.offset
    {
        return start;
    }
    let Some(block) = probe
        .source
        .blocks
        .iter()
        .find(|block| block.key == word_end.block)
    else {
        return start;
    };
    let Some(between) = block.text.get(word_end.offset..selection_end.offset) else {
        return start;
    };
    start.offset += between.len() - between.trim_start_matches(char::is_whitespace).len();
    start
}

fn trim_space_before_word(
    probe: &crate::Probe,
    selection_start: &crate::Anchor,
    word_start: &crate::Anchor,
) -> crate::Anchor {
    let mut end = word_start.clone();
    if selection_start.raw_caret.is_some()
        || word_start.raw_caret.is_some()
        || selection_start.chapter != word_start.chapter
        || selection_start.block != word_start.block
        || selection_start.offset > word_start.offset
    {
        return end;
    }
    let Some(block) = probe
        .source
        .blocks
        .iter()
        .find(|block| block.key == word_start.block)
    else {
        return end;
    };
    let Some(between) = block.text.get(selection_start.offset..word_start.offset) else {
        return end;
    };
    end.offset -= between.len() - between.trim_end_matches(char::is_whitespace).len();
    end
}
