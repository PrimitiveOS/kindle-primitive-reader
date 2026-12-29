//! The page editor addresses source labels, percentages and rendered pages.
use super::*;
use crate::session::screen_pages::background::wants_background;
use primitive_ui::{Sheet, SheetAction};

#[derive(Clone, Copy)]
enum PageJump {
    Absolute(usize),
    Relative(isize),
}

#[derive(Clone, Copy)]
enum PendingPageAction {
    Jump(PageJump),
    Random,
}

#[derive(Clone, Copy)]
pub(super) struct PendingJump {
    action: PendingPageAction,
    flow: Option<usize>,
    book: u64,
    settings: Settings,
    pub(super) screen: Screen,
}

#[derive(Default)]
pub(super) struct RandomPages {
    domain: Option<(u64, Option<usize>)>,
    count: usize,
    remaining: Vec<usize>,
}

impl RandomPages {
    fn take(
        &mut self,
        book: u64,
        flow: Option<usize>,
        count: usize,
        current: usize,
    ) -> Result<Option<usize>> {
        if count < 2 || current >= count {
            return Ok(None);
        }
        let domain = (book, flow);
        if self.domain != Some(domain) || self.count != count {
            self.domain = Some(domain);
            self.count = count;
            self.remaining.clear();
        }

        // The current page must never be returned as a no-op. Removing it
        // before each draw also lets manually visited pages rejoin the pool.
        self.remaining.retain(|page| *page != current);
        if self.remaining.is_empty() {
            self.remaining = (0..count).filter(|page| *page != current).collect();
        }
        let index = random_index(self.remaining.len())?;
        Ok(Some(self.remaining.swap_remove(index)))
    }
}

pub(super) fn random_index(upper: usize) -> Result<usize> {
    use ring::rand::SecureRandom;

    let upper = u64::try_from(upper).map_err(|_| "The page count is too large")?;
    if upper == 0 {
        return Err("This document has no pages".into());
    }
    let ceiling = u64::MAX - u64::MAX % upper;
    let random = ring::rand::SystemRandom::new();
    loop {
        let mut bytes = [0u8; 8];
        random
            .fill(&mut bytes)
            .map_err(|_| std::io::Error::other("Secure random source unavailable"))?;
        let value = u64::from_ne_bytes(bytes);
        if value < ceiling {
            return Ok((value % upper) as usize);
        }
    }
}

impl PageJump {
    fn resolve(self, current: usize, count: usize) -> Result<usize> {
        match self {
            Self::Absolute(page) if (1..=count).contains(&page) => Ok(page),
            Self::Absolute(_) => Err(format!("Enter a page from 1 to {count}").into()),
            Self::Relative(delta) => Ok(current.saturating_add_signed(delta).clamp(1, count)),
        }
    }
}

impl Reader {
    fn pinned_location_removal_sheet(&self) -> Sheet<'static> {
        let (width, height) = self.reading_viewport().dimensions();
        Sheet::centered(
            Rect::new(0, 0, width as i32, height as i32),
            "Remove pinned location?",
            "The saved location for this document will be removed.",
            "Remove",
        )
    }

    pub(super) fn draw_pinned_location_removal_confirmation(&self, canvas: &mut Canvas) {
        if self.pin_removal_confirmation.is_some() {
            self.pinned_location_removal_sheet().draw(canvas, None);
        }
    }

    pub(super) fn pinned_location_removal_confirmation_input(
        &mut self,
        input: Input,
    ) -> Option<Change> {
        let book = self.pin_removal_confirmation?;
        if matches!(input, Input::Sleep | Input::Wake) {
            return None;
        }
        let action = match input {
            Input::Tap(x, y) => self.pinned_location_removal_sheet().hit(x, y),
            Input::PageBack => Some(SheetAction::Cancel),
            _ => None,
        };
        let Some(action) = action else {
            return Some(Change::None);
        };
        self.pin_removal_confirmation = None;
        Some(match action {
            SheetAction::Cancel => Change::Partial,
            SheetAction::Confirm if self.open_book_id() == Some(book) => {
                match self.set_pinned_page(false) {
                    Ok(()) => self.applied_change(),
                    Err(error) => self.report(error),
                }
            }
            SheetAction::Confirm => Change::Partial,
        })
    }

    pub(super) fn request_pinned_location_removal(&mut self) -> Change {
        let Some(book) = self.open_book_id() else {
            return self.report(io::Error::other("Open a document first"));
        };
        if !self
            .library
            .state(book)
            .is_some_and(|state| state.pinned_position.is_some())
        {
            return Change::None;
        }
        self.pin_removal_confirmation = Some(book);
        Change::Partial
    }

    pub(super) fn jump_to_random_page(&mut self) -> Result<()> {
        if let Some(document) = &self.fixed {
            let page = self
                .random_pages
                .take(
                    document.id,
                    None,
                    document.reading.count(),
                    document.reading.page(),
                )?
                .ok_or("This document has no other page")?;
            return self.follow_fixed(page, None);
        }

        let document = self.active.as_ref().ok_or("No open book")?;
        let flow = document
            .reading
            .custom_flow_map()
            .filter(crate::library::hidden_flows::PageFlows::has_hidden)
            .map(|flows| flows.flow(document.reading.page));
        if let Some(flow) = flow
            && let Some((current, count, _)) = document
                .reading
                .whole_book_flow_position()
                .filter(|(_, _, current_flow)| *current_flow == flow)
        {
            let page = self
                .random_pages
                .take(document.id, Some(flow), count, current.saturating_sub(1))?
                .ok_or("This flow has no other page")?;
            return self.follow_flow_ordinal(flow, page + 1);
        }
        if flow.is_none()
            && let Some((current, count)) = document.reading.whole_book_screen_pages()
        {
            let page = self
                .random_pages
                .take(document.id, None, count, current.saturating_sub(1))?
                .ok_or("This document has no other page")?;
            return self.follow_screen_ordinal(PageJump::Absolute(page + 1));
        }
        if !document.reading.can_index_document_screen_pages() {
            return Err("Random page is unavailable for this reading layout".into());
        }

        let active = self.active.as_mut().ok_or("No open book")?;
        active.reading.request_screen_page_navigation();
        if !wants_background(&active.reading) {
            return Err("Random page is unavailable for this document or reading layout".into());
        }
        let pending = PendingJump {
            action: PendingPageAction::Random,
            flow,
            book: active.id,
            settings: active.reading.config.settings,
            screen: Screen::Book,
        };
        self.screen_page_jump = Some(pending);
        self.show(Screen::Book);
        self.notice =
            Some(self.page_jump_message("Counting document pages before choosing a random page…"));
        Ok(())
    }

    pub(super) fn jump_to_document_edge(&mut self, last: bool) -> Result<()> {
        if let Some(fixed) = &self.fixed {
            let count = fixed.reading.count();
            if count == 0 {
                return Err("This document has no pages".into());
            }
            return self.follow_fixed(if last { count - 1 } else { 0 }, None);
        }

        let active = self.active.as_mut().ok_or("No open book")?;
        let previous = position(&active.reading);
        active.reading.jump_progress(if last { 1.0 } else { 0.0 })?;
        self.finish_reflow_jump(previous);
        Ok(())
    }

    pub(super) fn jump_relative_pages(&mut self, delta: isize) -> Result<()> {
        if self.fixed.is_some() {
            self.jump_fixed_number(&format!("{delta:+}"))
        } else {
            self.jump_reflow_screen_page(PageJump::Relative(delta))
        }
    }

    // Only Reader-owned validation messages are translated; unknown errors and
    // user-supplied page labels are returned verbatim.
    pub(super) fn page_jump_message(&self, message: &str) -> String {
        if self.controls.interface_language.uses_english_fallback() {
            return message.to_owned();
        }
        if let Some(rest) = message.strip_prefix("Enter a page from 1 to ") {
            let (number, suffix) = rest
                .split_once(' ')
                .map_or((rest, ""), |(number, suffix)| (number, suffix));
            if !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit()) {
                match suffix {
                    "" => return format!("Nhập trang từ 1 đến {number}"),
                    "or a unique printed label" => {
                        return format!("Nhập trang từ 1 đến {number} hoặc nhãn trang in duy nhất");
                    }
                    _ => {}
                }
            }
        }
        match message {
            "No open book" => "Chưa mở sách",
            "No open document" => "Chưa mở tài liệu",
            "Enter a valid chapter number" => "Nhập số chương hợp lệ",
            "Enter a valid page number" => "Nhập số trang hợp lệ",
            "Enter a page number, chapter:page, or a percentage" => {
                "Nhập số trang, chapter:page hoặc tỷ lệ phần trăm"
            }
            "Enter a stable page number from the list" => "Nhập số trang ổn định từ danh sách",
            "Enter a printed page label from the book" => "Nhập nhãn trang in từ sách",
            "That printed page label occurs more than once" => {
                "Nhãn trang in đó xuất hiện nhiều hơn một lần"
            }
            "Document page numbers are unavailable here. Enter chapter:page or a percentage." => {
                "Không có số trang tài liệu ở đây. Nhập chapter:page hoặc tỷ lệ phần trăm."
            }
            "That relative page number is too large" => "Số trang tương đối đó quá lớn",
            "This document has no pages" => "Tài liệu này không có trang",
            "Enter [page] or [page]flow" => "Nhập [page] hoặc [page]flow",
            "That page is outside the selected flow" => "Trang đó nằm ngoài luồng đã chọn",
            "Counting document pages…" => "Đang đếm trang tài liệu…",
            "The book layout changed. Submit again to retry." => {
                "Bố cục sách đã thay đổi. Gửi lại để thử lại."
            }
            "Page count cancelled. Submit again to retry." => {
                "Đã hủy đếm trang. Gửi lại để thử lại."
            }
            _ => message,
        }
        .to_owned()
    }

    pub(super) fn goto_flow_position(&self) -> Option<(String, usize, usize)> {
        let reading = &self.active.as_ref()?.reading;
        let flows = reading
            .custom_flow_map()
            .filter(crate::library::hidden_flows::PageFlows::has_hidden)?;
        let flow = flows.flow(reading.page);
        let (local, pages) = reading.visible_progress_pages(reading.page);
        let (current, total) = reading
            .whole_book_flow_position()
            .filter(|(_, _, indexed_flow)| *indexed_flow == flow)
            .map_or((local + 1, pages), |(current, total, _)| (current, total));
        let flow_label = reading
            .hidden_flow_ordinal(flow)
            .filter(|ordinal| *ordinal > 0)
            .map(|ordinal| format!("[{ordinal}] "))
            .unwrap_or_default();

        Some((flow_label, current, total))
    }

    pub(super) fn page_jump_context(&self) -> String {
        let language = self.controls.interface_language;
        if let Some(fixed) = &self.fixed {
            let reading = &fixed.reading;
            let mut text = if language.uses_english_fallback() {
                format!(
                    "{} of {}",
                    fixed_page_label(reading, reading.page()),
                    reading.count()
                )
            } else {
                format!(
                    "{} trên {}",
                    fixed_page_label(reading, reading.page()),
                    reading.count()
                )
            };
            if reading
                .hidden_flow_map()
                .is_some_and(|flow| flow.has_hidden())
            {
                text.push_str(if language.uses_english_fallback() {
                    "\nUse [page] for the main flow or [page]flow for a hidden flow."
                } else {
                    "\nDùng [page] cho luồng chính hoặc [page]flow cho luồng ẩn."
                });
            }
            text
        } else if let Some(book) = &self.active {
            let reading = &book.reading;
            if let Some((flow_label, current, total)) = self.goto_flow_position() {
                if language.uses_english_fallback() {
                    format!(
                        "{flow_label}Page {current} of {total}\nUse [page] for the main flow or [page]N for a hidden flow."
                    )
                } else {
                    format!(
                        "{flow_label}Trang {current} trên {total}\nDùng [page] cho luồng chính hoặc [page]N cho luồng ẩn."
                    )
                }
            } else {
                reading.whole_book_screen_pages().map_or_else(
                    || {
                        if language.uses_english_fallback() {
                            format!("Chapter {} - Page {} of {}\nUse chapter:page to jump to a known chapter.", reading.chapter + 1, reading.page + 1, reading.probe.page_count())
                        } else {
                            format!("Chương {} - Trang {} trên {}\nDùng chapter:page để đến một chương đã biết.", reading.chapter + 1, reading.page + 1, reading.probe.page_count())
                        }
                    },
                    |(page, total)| if language.uses_english_fallback() { format!("Document page {page} of {total}") } else { format!("Trang tài liệu {page} trên {total}") },
                )
            }
        } else {
            String::new()
        }
    }

    pub(super) fn jump_reflow_number(&mut self) -> Result<()> {
        let input = self.editor.string();
        let input = input.trim();
        if let Some(percent) = input.strip_suffix('%') {
            let active = self.active.as_mut().ok_or("No open book")?;
            let previous = position(&active.reading);
            active.reading.jump_progress(percent_fraction(percent)?)?;
            self.finish_reflow_jump(previous);
            return Ok(());
        }
        if let Some(label) = input.strip_prefix("label ") {
            return self.jump_reflow_label(label.trim());
        }
        if let Some((chapter, page)) = input.split_once(':') {
            let chapter = positive(chapter).ok_or("Enter a valid chapter number")?;
            let page = positive(page).ok_or("Enter a valid page number")?;
            return self.follow_reflow_page(chapter - 1, page - 1);
        }
        if input.starts_with('[') {
            let (page, flow_ordinal) = flow_page(input).ok_or("Enter [page] or [page]flow")?;
            let active = self.active.as_ref().ok_or("No open book")?;
            let flows = active
                .reading
                .custom_flow_map()
                .filter(crate::library::hidden_flows::PageFlows::has_hidden)
                .ok_or("That page is outside the selected flow")?;
            let flow = if flow_ordinal == 0 {
                0
            } else {
                active
                    .reading
                    .hidden_flow_id(flow_ordinal)
                    .filter(|flow| flows.hidden_ids().any(|id| id == *flow))
                    .ok_or("That page is outside the selected flow")?
            };
            return self.jump_reflow_flow_page(PageJump::Absolute(page), flow);
        }
        if let Some(delta) = relative(input) {
            return self.jump_reflow_screen_page(PageJump::Relative(delta?));
        }
        let page = positive(input).ok_or("Enter a page number, chapter:page, or a percentage")?;
        self.jump_reflow_screen_page(PageJump::Absolute(page))
    }

    fn jump_reflow_label(&mut self, label: &str) -> Result<()> {
        let active = self.active.as_ref().ok_or("No open book")?;
        if let Some(map) = &active.numbering {
            let row = positive(label)
                .map(|n| n - 1)
                .filter(|row| *row < map.count)
                .ok_or("Enter a stable page number from the list")?;
            return self.follow_character_page(row);
        }
        let mut matches = active
            .reading
            .probe
            .printed_pages
            .iter()
            .filter_map(|entry| {
                (entry.label == label)
                    .then_some(entry.destination.as_ref())
                    .flatten()
            });
        let target = matches
            .next()
            .ok_or("Enter a printed page label from the book")?;
        if matches.next().is_some() {
            return Err("That printed page label occurs more than once".into());
        }
        self.follow(target.clone())
    }

    fn jump_reflow_screen_page(&mut self, jump: PageJump) -> Result<()> {
        let active_flow = self.active.as_ref().and_then(|active| {
            active
                .reading
                .custom_flow_map()
                .filter(crate::library::hidden_flows::PageFlows::has_hidden)
                .map(|flows| flows.flow(active.reading.page))
        });
        if let Some(flow) = active_flow {
            return self.jump_reflow_flow_page(jump, flow);
        }
        let active = self.active.as_mut().ok_or("No open book")?;
        let reading = &mut active.reading;
        if reading.has_local_screen_pages()
            && let PageJump::Relative(delta) = jump
            && let Some(page) = reading.page.checked_add_signed(delta)
            && page < reading.probe.page_count()
        {
            if page == reading.page {
                self.show(Screen::Book);
                return Ok(());
            }
            let before = position(reading);
            reading.go_to_laid_out_page(reading.chapter, page, None)?;
            self.finish_reflow_jump(before);
            return Ok(());
        }
        if reading.whole_book_screen_pages().is_some() {
            return self.follow_screen_ordinal(jump);
        }
        let exact_local = reading.has_exact_local_screen_pages();
        let request_background = reading.can_index_document_screen_pages();
        if let PageJump::Relative(delta) = jump
            && exact_local
            && self.can_defer_relative_page_navigation(delta)
        {
            return self.start_relative_page_navigation(delta);
        }
        if request_background {
            let active = self.active.as_mut().ok_or("No open book")?;
            let reading = &mut active.reading;
            reading.request_screen_page_navigation();
            if wants_background(reading) {
                self.screen_page_jump = Some(PendingJump {
                    action: PendingPageAction::Jump(jump),
                    flow: None,
                    book: active.id,
                    settings: reading.config.settings,
                    screen: Screen::GoToPage,
                });
                self.notice = Some(self.page_jump_message("Counting document pages…"));
                return Ok(());
            }
        }
        Err(unavailable())
    }

    fn jump_reflow_flow_page(&mut self, jump: PageJump, flow: usize) -> Result<()> {
        let (book, settings, flow_count, current) = {
            let active = self.active.as_ref().ok_or("No open book")?;
            let reading = &active.reading;
            let position = reading
                .whole_book_flow_position()
                .filter(|(_, _, current_flow)| *current_flow == flow)
                .map(|(current, count, _)| (current, count));
            (
                active.id,
                reading.config.settings,
                reading.whole_book_flow_count(flow),
                position,
            )
        };
        if let Some(count) = flow_count {
            let current_page = current.map(|(current, _)| current);
            if current_page.is_none() && matches!(jump, PageJump::Relative(_)) {
                return Err("Relative page jumps require the selected flow to be open.".into());
            }
            let page = jump.resolve(current_page.unwrap_or(1), count)?;
            if current_page == Some(page) {
                self.show(Screen::Book);
                return Ok(());
            }
            return self.follow_flow_ordinal(flow, page);
        }

        let active = self.active.as_mut().ok_or("No open book")?;
        let reading = &mut active.reading;
        if reading.can_index_document_screen_pages() {
            reading.request_screen_page_navigation();
            if wants_background(reading) {
                self.screen_page_jump = Some(PendingJump {
                    action: PendingPageAction::Jump(jump),
                    flow: Some(flow),
                    book,
                    settings,
                    screen: Screen::GoToPage,
                });
                self.notice = Some(self.page_jump_message("Counting document pages…"));
                return Ok(());
            }
        }
        Err(unavailable())
    }

    fn follow_flow_ordinal(&mut self, flow: usize, ordinal: usize) -> Result<()> {
        let reading = &mut self.active.as_mut().ok_or("No open book")?.reading;
        if reading
            .whole_book_flow_position()
            .is_some_and(|(current, _, current_flow)| current_flow == flow && current == ordinal)
        {
            self.show(Screen::Book);
            return Ok(());
        }
        let before = position(reading);
        reading.jump_to_flow_ordinal(flow, ordinal)?;
        self.finish_reflow_jump(before);
        Ok(())
    }

    fn follow_screen_ordinal(&mut self, jump: PageJump) -> Result<()> {
        let reading = &mut self.active.as_mut().ok_or("No open book")?.reading;
        let (current, count) = reading.whole_book_screen_pages().ok_or_else(unavailable)?;
        let page = jump.resolve(current, count)?;
        if page == current {
            self.show(Screen::Book);
            return Ok(());
        }
        let before = position(reading);
        reading.jump_to_screen_ordinal(page)?;
        let provisional = reading.quote_marker().is_some();
        self.finish_reflow_jump(before);
        if provisional {
            self.notice = Some(super::quote_repair::APPROXIMATE_PAGE_NOTICE.into());
        }
        Ok(())
    }

    pub(super) fn poll_screen_page_jump(&mut self) -> Option<Change> {
        let pending = self.screen_page_jump?;
        if !self.stats_awake || self.screen != pending.screen {
            return None;
        }
        let Some(active) = self.active.as_ref().filter(|active| {
            active.id == pending.book && active.reading.config.settings == pending.settings
        }) else {
            self.screen_page_worker.cancel();
            self.screen_page_jump = None;
            let message = match pending.action {
                PendingPageAction::Jump(_) => "The book layout changed. Submit again to retry.",
                PendingPageAction::Random => {
                    "The book layout changed. Choose Random page again to retry."
                }
            };
            return Some(self.report(self.page_jump_message(message)));
        };
        if let Some(flow) = pending.flow {
            if active.reading.whole_book_flow_count(flow).is_some() {
                self.screen_page_jump = None;
                let result = match pending.action {
                    PendingPageAction::Jump(jump) => self.follow_pending_flow_jump(jump, flow),
                    PendingPageAction::Random => self.jump_to_random_page(),
                };
                return Some(match result {
                    Ok(()) => Change::Partial,
                    Err(error) => self.report(self.page_jump_message(&error.to_string())),
                });
            }
        } else if active.reading.whole_book_screen_pages().is_some() {
            self.screen_page_jump = None;
            let result = match pending.action {
                PendingPageAction::Jump(jump) => self.follow_screen_ordinal(jump),
                PendingPageAction::Random => self.jump_to_random_page(),
            };
            return Some(match result {
                Ok(()) => Change::Partial,
                Err(error) => self.report(self.page_jump_message(&error.to_string())),
            });
        }
        if !wants_background(&active.reading) {
            self.screen_page_jump = None;
            let message = match pending.action {
                PendingPageAction::Jump(_) => unavailable().to_string(),
                PendingPageAction::Random => {
                    "Random page is unavailable for this document or reading layout".into()
                }
            };
            return Some(self.report(self.page_jump_message(&message)));
        }
        None
    }

    fn follow_pending_flow_jump(&mut self, jump: PageJump, flow: usize) -> Result<()> {
        let reading = &self.active.as_ref().ok_or("No open book")?.reading;
        let count = reading
            .whole_book_flow_count(flow)
            .ok_or("That page is outside the selected flow")?;
        let current = reading
            .whole_book_flow_position()
            .filter(|(_, _, current_flow)| *current_flow == flow)
            .map(|(current, _, _)| current);
        if current.is_none() && matches!(jump, PageJump::Relative(_)) {
            return Err("Relative page jumps require the selected flow to be open.".into());
        }
        let ordinal = jump.resolve(current.unwrap_or(1), count)?;
        self.follow_flow_ordinal(flow, ordinal)
    }

    pub(super) fn cancel_screen_page_jump(&mut self) {
        if let Some(pending) = self.screen_page_jump.take() {
            self.notice = Some(self.page_jump_message(match pending.action {
                PendingPageAction::Jump(_) => "Page count cancelled. Submit again to retry.",
                PendingPageAction::Random => "Page count cancelled. Choose Random page to retry.",
            }));
        }
    }

    pub(super) fn jump_fixed_number(&mut self, target: &str) -> Result<()> {
        let fixed = self.fixed.as_ref().ok_or("No open document")?;
        let reading = &fixed.reading;
        let count = reading.count();
        if count == 0 {
            return Err("This document has no pages".into());
        }
        let page = if let Some(label) = target.strip_prefix("label ") {
            reading.find_page_label(label.trim())
        } else if let Some(percent) = target.strip_suffix('%') {
            Some(page_at_percent(percent, count)?)
        } else if let Some(delta) = relative(target) {
            let delta = delta?;
            let current = reading.page();
            let page = reading
                .hidden_flow_map()
                .and_then(|map| map.relative_page(current, delta))
                .unwrap_or_else(|| current.saturating_add_signed(delta).min(count - 1));
            if page == current {
                self.show(Screen::Fixed);
                return Ok(());
            }
            Some(page)
        } else if target.starts_with('[')
            && reading
                .hidden_flow_map()
                .is_some_and(|map| map.has_hidden())
        {
            let (number, flow) = flow_page(target).ok_or("Enter [page] or [page]flow")?;
            let map = reading.hidden_flow_map().unwrap();
            let id = if flow == 0 {
                Some(0)
            } else {
                map.hidden_ids().nth(flow - 1)
            };
            Some(
                id.and_then(|id| map.nth(id, number - 1))
                    .ok_or("That page is outside the selected flow")?,
            )
        } else if let Ok(number) = target.parse::<usize>() {
            (1..=count).contains(&number).then(|| number - 1)
        } else {
            reading.find_page_label(target)
        };
        let page = page
            .ok_or_else(|| format!("Enter a page from 1 to {count} or a unique printed label"))?;
        self.follow_fixed(page, None)
    }
}

fn unavailable() -> Box<dyn std::error::Error + Send + Sync> {
    "Document page numbers are unavailable here. Enter chapter:page or a percentage.".into()
}

fn positive(input: &str) -> Option<usize> {
    let input = input.trim();
    (!input.is_empty() && input.bytes().all(|c| c.is_ascii_digit()))
        .then(|| input.parse::<usize>().ok())
        .flatten()
        .filter(|page| *page > 0)
}

fn relative(input: &str) -> Option<Result<isize>> {
    let digits = input.strip_prefix(['+', '-'])?;
    (!digits.is_empty() && digits.bytes().all(|c| c.is_ascii_digit())).then(|| {
        input
            .parse()
            .map_err(|_| "That relative page number is too large".into())
    })
}

fn flow_page(input: &str) -> Option<(usize, usize)> {
    let (number, flow) = input.strip_prefix('[')?.split_once(']')?;
    let number = positive(number)?;
    let flow = if flow.is_empty() {
        0
    } else if flow.bytes().all(|c| c.is_ascii_digit()) {
        flow.parse().ok()?
    } else {
        return None;
    };
    Some((number, flow))
}

#[cfg(test)]
mod tests;
