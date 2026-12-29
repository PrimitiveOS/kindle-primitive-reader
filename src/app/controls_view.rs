//! Full-width, scrollable sections using the same dimensions as Launcher Settings.
//! Rendering, settings search and input all use the same sorted items and bounds.
use super::{
    Action, Canvas, Change, Input, Item, LIST_X, LIST_Y, NumberField, Reader, ReadingControls,
    Rect, Screen, TopGroup, bar_icons,
    interface_language::InterfaceLanguage,
    menu_tree::{self, Branch},
    navigation_layout::NavigationLayout,
};
use primitive_ui::{BLACK, HAIRLINE, PAPER, Row, RowAccessory, SECONDARY, TextStyle};

/// One source of truth for the switch shown in a list or a toolbar tile.
/// The action carries the *next* configuration. Draw the current state.
pub(super) fn toggle_value(saved: &ReadingControls, next: &ReadingControls) -> Option<bool> {
    let toggles = [
        (
            saved.invert_page_turn_buttons,
            next.invert_page_turn_buttons,
        ),
        (saved.night_pages, next.night_pages),
        (saved.footnote_popups, next.footnote_popups),
        (saved.prefer_footnotes, next.prefer_footnotes),
        (saved.hide_nonlinear_default, next.hide_nonlinear_default),
        (saved.large_toolbar, next.large_toolbar),
        (
            saved.refresh_on_chapter_boundaries,
            next.refresh_on_chapter_boundaries,
        ),
        (
            saved.no_refresh_on_second_chapter_page,
            next.no_refresh_on_second_chapter_page,
        ),
        (!saved.no_refresh_on_pictures, !next.no_refresh_on_pictures),
    ];
    toggles
        .into_iter()
        .find(|(a, b)| a != b)
        .map(|(enabled, _)| enabled)
}

// Launcher dimensions from kl-core::layout and kl-render::settings_home.
pub(super) const SECTION_HEAD_H: i32 = 56;
const SECTION_GAP: i32 = 24;
const HOME_ROW_H: i32 = 120;
const BOTTOM_MARGIN: i32 = 24;

fn detail_bounds(layout: NavigationLayout, y: i32, height: i32) -> Rect {
    Rect::new(LIST_X, y, layout.width - 2 * LIST_X, height)
}

fn inset_edge(layout: NavigationLayout, bounds: Rect, inset: i32, y: i32, w: i32, h: i32) -> Rect {
    let x = if layout.chrome_is_rtl() {
        bounds.right() - inset - w
    } else {
        bounds.x + inset
    };
    Rect::new(x, y, w, h)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Category {
    Reading,
    Appearance,
    Navigation,
    Lookup,
    Display,
    Marks,
    Books,
    General,
}

impl Category {
    fn category(item: &Item, controls: &ReadingControls) -> Self {
        Self::of(&item.action, &item.title, controls)
    }

    fn label(self, language: InterfaceLanguage) -> &'static str {
        let labels = match language {
            InterfaceLanguage::English => ["Reading", "Display", "Marks", "Books", "General"],
            InterfaceLanguage::Vietnamese => ["Đọc sách", "Màn hình", "Ghi chú", "Sách", "Chung"],
            InterfaceLanguage::Spanish => ["Lectura", "Pantalla", "Marcas", "Libros", "General"],
            InterfaceLanguage::Catalan => ["Lectura", "Pantalla", "Marques", "Llibres", "General"],
            InterfaceLanguage::Arabic => ["القراءة", "العرض", "العلامات", "الكتب", "عام"],
            InterfaceLanguage::Japanese => ["読書", "画面", "マーク", "本", "一般"],
        };
        match self {
            Self::Reading => labels[0],
            Self::Appearance => language.text("Appearance"),
            Self::Navigation => language.screen_title("Navigation settings"),
            Self::Lookup => Branch::Lookup.label(language),
            Self::Display => labels[1],
            Self::Marks => labels[2],
            Self::Books => labels[3],
            Self::General => labels[4],
        }
    }

    fn of(action: &Action, title: &str, current: &ReadingControls) -> Self {
        match action {
            Action::Show(
                Screen::Typography
                | Screen::FixedViewSettings
                | Screen::ReadingGuides
                | Screen::ReadingProfiles
                | Screen::TypographyRules
                | Screen::StyleTweaks
                | Screen::FontRendering(_)
                | Screen::PanelZoomOptions
                | Screen::OcrLanguage,
            )
            | Action::ShowFonts => Self::Appearance,
            Action::Show(
                Screen::ChapterNavigation
                | Screen::ContentsSettings
                | Screen::PageNumbering
                | Screen::HiddenFlows,
            )
            | Action::TogglePublisherMargins
            | Action::TogglePublisherFooter
            | Action::ToggleNonlinear => Self::Navigation,
            Action::SetReadingControls(next)
                if next.hide_nonlinear_default != current.hide_nonlinear_default
                    || next.footnote_popups != current.footnote_popups
                    || next.prefer_footnotes != current.prefer_footnotes =>
            {
                Self::Navigation
            }
            Action::Show(
                Screen::SearchSettings | Screen::WikipediaSettings | Screen::TranslationSettings,
            )
            | Action::ShowDictionaries => Self::Lookup,
            // Launcher-owned orientation is read-only in Reader. These
            // headings share an action with the version row in General.
            Action::Heading
                if ["System rotation", "Auto rotation"].iter().any(|&label| {
                    let language = current.interface_language;
                    let display = language.quick_display_text(label);
                    title == label
                        || title == display
                        || title == language.top_control_title(&display)
                }) =>
            {
                Self::Display
            }
            Action::Show(
                Screen::BookmarkListSettings
                | Screen::SelectionPosition
                | Screen::LongPressSettings,
            )
            | Action::HighlightStyle => Self::Marks,
            Action::Show(
                Screen::DocumentDefaults | Screen::EndActionSettings | Screen::MetadataSaveSettings,
            )
            | Action::LiveMetadata(_)
            | Action::MetadataArchive(_) => Self::Books,
            Action::Show(
                Screen::PageTurns
                | Screen::Gestures
                | Screen::NavigationSettings
                | Screen::MenuActivationSettings
                | Screen::LinkSettings,
            )
            | Action::OpenQuickstart
            | Action::LockTouch => Self::Reading,
            Action::SetReadingControls(next)
                if next.invert_page_turn_buttons != current.invert_page_turn_buttons =>
            {
                Self::Reading
            }
            Action::Show(
                Screen::FooterSettings | Screen::NumberingValue(NumberField::RefreshRate(..)),
            )
            | Action::RefreshDisplay
            | Action::SetReadingOrientation(_)
            | Action::SetReadingControls(_) => Self::Display,
            _ => Self::General,
        }
    }
}

/// Ordinary lists use the same full-width cards as the Settings home. Editors, file pickers, and
/// confirmation sheets keep their own layouts and return to this path.
pub(super) fn is_detail_list(screen: Screen) -> bool {
    use Screen::*;
    matches!(
        screen,
        ReadingActions(_)
            | PageTurns
            | PageTurnZones
            | PageTurnDefaults
            | Gestures
            | Scrolling
            | MenuActivationSettings
            | NavigationSettings
            | BackOptions(_)
            | LinkSettings
            | PanelZoomOptions
            | Typography
            | FixedViewSettings
            | ReadingGuides
            | ReadingProfiles
            | TypographyRules
            | TypographyLanguages(_)
            | HyphenationOptions
            | HyphenationDefaults
            | ChapterNavigation
            | PageNumbering
            | NumberingDefaults
            | ContentsSettings
            | HiddenFlows
            | SearchSettings
            | WikipediaSettings
            | TranslationSettings
            | OcrLanguage
            | StyleTweaks
            | LinkStyles
            | ParagraphSpacing
            | FootnoteTweaks
            | ImageStyles
            | TableStyles
            | ListItemStyles
            | NormalLineHeightStyles
            | PseudoElementStyles
            | FontRendering(_)
            | FooterSettings
            | FooterItemWidths
            | HeaderBatterySettings
            | FooterPresets
            | BookmarkListSettings
            | AnnotationListSettings
            | AnnotationExchange
            | SelectionPosition
            | LongPressSettings
            | VeryLongPressSettings
            | HighlightPromptSettings
            | Dictionaries
            | DictionaryOptions(_)
            | EndActionSettings
            | MetadataSaveSettings
            | LiveMetadata(super::live_metadata::Page::Settings)
            | MetadataArchive(super::metadata_archive::Page::Settings)
            | InterfaceLanguage
            | DurationFormatSettings
            | MemoryAlertSettings
            | ReadingNotifications
            | PastNotifications
    )
}

#[derive(Clone, Copy)]
struct Detail {
    screen: Screen,
    page: usize,
    offset: usize,
}

#[derive(Default)]
pub(super) struct ControlsView {
    pub(super) page: usize,
    /// Row offset within a page for touch scrolling. Retained across Back.
    offset: usize,
    // Settings search marks the sorted row number in the full list.
    focus: Option<usize>,
    path: Vec<Detail>,
}

impl ControlsView {
    /// Settings and Book actions share the detail list layout, but each owns
    /// its own Back path. Shortcuts outside either path keep their old route.
    pub(super) fn enter(&mut self, previous: Screen, page: usize, screen: Screen) {
        if previous == Screen::ReadingControls {
            self.page = page;
            self.path.clear();
        } else if self.path.is_empty() && !matches!(screen, Screen::ReadingActions(_)) {
            return;
        } else if let Some(detail) = self.path.last_mut()
            && detail.screen == previous
        {
            detail.page = page;
        }
        if matches!(screen, Screen::ReadingActions(_))
            && self.path.first().is_some_and(|list| list.screen != screen)
        {
            self.path.clear();
        }
        if screen == Screen::ReadingControls {
            self.path.clear();
        } else if let Some(index) = self.path.iter().position(|list| list.screen == screen) {
            self.path.truncate(index + 1);
        } else if is_detail_list(screen) {
            self.path.push(Detail {
                screen,
                page: 0,
                offset: 0,
            });
        }
    }

    pub(super) fn items(&self, mut items: Vec<Item>, controls: &ReadingControls) -> Vec<Item> {
        let category = |item: &Item| Category::category(item, controls);
        items.retain(|item| {
            // The custom interval heading becomes a card title, not a row.
            !(matches!(item.action, Action::Heading) && item.detail.is_none())
        });
        // Group the controls before translating their labels.
        items.sort_by_key(|item| {
            let priority = match &item.action {
                Action::Show(
                    Screen::PageTurns
                    | Screen::BookmarkListSettings
                    | Screen::InterfaceLanguage
                    | Screen::DocumentDefaults
                    | Screen::FooterSettings,
                ) => 0,
                Action::Show(Screen::Gestures | Screen::EndActionSettings)
                | Action::HighlightStyle => 1,
                Action::Show(Screen::NavigationSettings) => 2,
                Action::Show(Screen::MenuActivationSettings) => 3,
                Action::OpenQuickstart => 4,
                _ => 5,
            };
            (
                category(item) as u8,
                section(item, controls) as u8,
                priority,
            )
        });
        for item in &mut items {
            item.title = controls
                .interface_language
                .top_control_title(&item.title)
                .to_owned();
        }
        items
    }
}

/// Draw, hit testing and feedback all consume these same snapped rectangles.
/// The first/last partially visible group gets its own rounded card, so a
/// swipe never leaves a clipped title or half a switch.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Group {
    Main,
    Buttons,
    Refresh,
    Custom,
}

fn section(item: &Item, controls: &ReadingControls) -> Group {
    match &item.action {
        Action::LockTouch => Group::Buttons,
        Action::SetReadingControls(next)
            if next.invert_page_turn_buttons != controls.invert_page_turn_buttons =>
        {
            Group::Buttons
        }
        Action::Show(Screen::NumberingValue(NumberField::RefreshRate(..))) => Group::Custom,
        Action::SetReadingControls(next)
            if next.custom_refresh_rates != controls.custom_refresh_rates =>
        {
            Group::Custom
        }
        action
            if menu_tree::branch(TopGroup::Settings, action, controls) == Some(Branch::Refresh) =>
        {
            Group::Refresh
        }
        _ => Group::Main,
    }
}

struct Section {
    title: String,
    heading: Rect,
    card: Rect,
    rows: std::ops::Range<usize>,
}

struct Window {
    sections: Vec<Section>,
    rows: Vec<Rect>,
    items: Vec<Item>,
    first: usize,
    total: usize,
}

fn aligned(layout: NavigationLayout, style: TextStyle) -> TextStyle {
    if layout.chrome_is_rtl() {
        style.right()
    } else {
        style
    }
}

pub(super) fn settings_search_button(layout: NavigationLayout) -> Rect {
    layout.chrome_horizontal(Rect::new(layout.width - 364, 15, 104, 100))
}

pub(super) fn settings_button(layout: NavigationLayout) -> Rect {
    layout.chrome_horizontal(Rect::new(layout.width - 240, 15, 200, 100))
}

impl Reader {
    pub(super) fn is_settings_child(&self) -> bool {
        self.controls_view
            .path
            .last()
            .is_some_and(|last| last.screen == self.screen)
    }

    pub(super) fn settings_detail_geometry(&self) -> super::list_density::Geometry {
        let layout = self.navigation_layout();
        let card = detail_bounds(layout, LIST_Y, layout.height - LIST_Y - BOTTOM_MARGIN);
        super::list_density::Geometry::STANDARD.settings_detail(card, HOME_ROW_H)
    }

    pub(super) fn restore_settings_page(&mut self) {
        if self.is_settings_child() {
            let rows = self.list_geometry().rows;
            let last = self.items().len().saturating_sub(1);
            let list = self.controls_view.path.last_mut().unwrap();
            let first =
                (list.page * rows + list.offset).min(last.saturating_add(1).saturating_sub(rows));
            self.list_page = first / rows;
            list.offset = first % rows;
        }
    }

    pub(super) fn settings_offset(&self) -> usize {
        if self.screen == Screen::ReadingControls {
            return self.controls_view.offset;
        }
        self.controls_view
            .path
            .last()
            .filter(|d| d.screen == self.screen)
            .map_or(0, |d| d.offset)
    }

    #[cfg(test)]
    pub(super) fn visible_setting(&self, label: &str) -> Option<Rect> {
        let window = self.settings_window();
        window
            .items
            .iter()
            .position(|i| i.title == label)
            .map(|i| window.rows[i])
    }

    pub(super) fn settings_category(&self, item: &Item) -> &'static str {
        Category::category(item, &self.controls).label(self.controls.interface_language)
    }

    /// A menu result reveals the setting without invoking it. The source
    /// ordinal is unrelated to the position after sorting and filtering.
    pub(super) fn focus_setting(&mut self, action: &Action, title: &str) -> bool {
        let language = self.controls.interface_language;
        let translated = language.top_control_title(title);
        let items = self.items();
        let find = |items: &[Item]| {
            items.iter().position(|item| {
                (item.title == title || item.title == translated)
                    && std::mem::discriminant(&item.action) == std::mem::discriminant(action)
            })
        };
        if let Some(index) = find(&items) {
            self.reveal_setting(index, items.len());
            true
        } else {
            false
        }
    }

    pub(super) fn focus_setting_branch(&mut self, branch: Branch) -> bool {
        let items = self.items();
        let Some(item) = items.iter().find(|i| {
            !matches!(i.action, Action::Heading)
                && menu_tree::branch(TopGroup::Settings, &i.action, &self.controls) == Some(branch)
        }) else {
            return false;
        };
        self.focus_setting(&item.action, &item.title)
    }

    pub(super) fn reveal_setting_if_needed(&mut self, index: usize, total: usize) {
        let first = self.list_page * self.list_geometry().rows + self.settings_offset();
        if !(first..first + self.list_geometry().rows).contains(&index) {
            self.reveal_setting(index, total);
        }
    }

    pub(super) fn reveal_setting(&mut self, index: usize, total: usize) {
        let rows = self.list_geometry().rows;
        let first = index.min(total.saturating_sub(rows));
        if let Some(detail) = self.controls_view.path.last_mut() {
            detail.offset = first % rows;
        } else {
            self.controls_view.focus = Some(index);
            self.controls_view.offset = first % rows;
        }
        self.navigate_list_page(first / rows);
    }

    fn settings_window(&self) -> Window {
        let layout = self.navigation_layout();
        let geometry = self.list_geometry();
        if self.is_settings_child() {
            let (total, items) = self.list_window();
            let first = self.list_page * geometry.rows + self.settings_offset();
            return Window {
                sections: vec![],
                rows: (0..items.len()).map(|index| geometry.row(index)).collect(),
                items,
                first,
                total,
            };
        }
        let all = self.items();
        let total = all.len();
        let first = (self.list_page * geometry.rows + self.controls_view.offset)
            .min(total.saturating_sub(geometry.rows));
        let items: Vec<_> = all.into_iter().skip(first).take(geometry.rows).collect();
        let mut sections = Vec::new();
        let mut rows = Vec::new();
        let key = |item: &Item| {
            (
                Category::category(item, &self.controls),
                section(item, &self.controls),
            )
        };
        let groups = items.chunk_by(|a, b| key(a) == key(b));
        // Several short sections may meet on a scrolled page. Reserve their
        // actual heading heights so the last control remains fully tappable.
        let heading_count = groups.clone().count() as i32;
        let available = layout.height - LIST_Y - BOTTOM_MARGIN + SECTION_GAP
            - heading_count * (SECTION_HEAD_H + SECTION_GAP);
        let row_h = HOME_ROW_H.min(available / (items.len() as i32).max(1));
        let mut y = LIST_Y;
        let language = self.controls.interface_language;
        for group in groups {
            let (category, part) = key(&group[0]);
            let title = match part {
                Group::Main => category.label(language),
                Group::Buttons => Branch::Input.label(language),
                Group::Refresh => Branch::Refresh.label(language),
                Group::Custom => language.top_control_title("Custom refresh intervals"),
            };
            let heading = detail_bounds(layout, y, SECTION_HEAD_H);
            y += SECTION_HEAD_H;
            let card = detail_bounds(layout, y, row_h * group.len() as i32);
            let start = rows.len();
            for _ in group {
                rows.push(detail_bounds(layout, y, row_h));
                y += row_h;
            }
            sections.push(Section {
                title: title.to_owned(),
                heading,
                card,
                rows: start..rows.len(),
            });
            y += SECTION_GAP;
        }
        Window {
            sections,
            rows,
            items,
            first,
            total,
        }
    }

    pub(super) fn draw_settings(&self, canvas: &mut Canvas, title: &str, _back: &str) {
        let layout = self.navigation_layout();
        let language = self.controls.interface_language;
        self.settings_header(canvas, layout, title, language.text("Back"), true);
        let window = self.settings_window();
        for section in &window.sections {
            let heading = section.heading;
            canvas.text(
                Rect::new(heading.x + 8, heading.y + 12, heading.w - 16, 42),
                &section.title,
                aligned(layout, TextStyle::new(26).bold().ink(60)),
            );
            canvas.card(section.card);
            for index in section.rows.clone() {
                let row = window.rows[index];
                if index != section.rows.start {
                    canvas.fill(Rect::new(row.x + 32, row.y - 1, row.w - 64, 2), HAIRLINE);
                }
                self.draw_setting(canvas, layout, row, &window.items[index], None);
                if self.controls_view.focus == Some(window.first + index) {
                    canvas.fill(inset_edge(layout, row, 8, row.y + 16, 6, row.h - 32), BLACK);
                }
            }
        }
        self.draw_settings_scrollbar(
            canvas,
            layout,
            window.first,
            window.items.len(),
            window.total,
        );
    }

    pub(super) fn draw_settings_child(
        &self,
        canvas: &mut Canvas,
        title: &str,
        rows: &[Row<'_>],
        items: &[Item],
        count: usize,
    ) {
        let layout = self.navigation_layout();
        self.settings_header(
            canvas,
            layout,
            title,
            self.controls.interface_language.text("Back"),
            false,
        );
        let geometry = self.list_geometry();
        if !rows.is_empty() {
            canvas.card(geometry.bounds(rows.len()));
        }
        let first = self.list_page * geometry.rows + self.settings_offset();
        for (index, (row, item)) in rows.iter().zip(items).enumerate() {
            let rect = geometry.row(index);
            if index > 0 {
                canvas.fill(Rect::new(rect.x + 32, rect.y - 1, rect.w - 64, 2), HAIRLINE);
            }
            self.draw_setting(canvas, layout, rect, item, Some(row.accessory));
            if self.menu_search.focused_list(self.screen) == Some(first + index) {
                canvas.fill(
                    inset_edge(layout, rect, 8, rect.y + 16, 6, rect.h - 32),
                    BLACK,
                );
            }
        }
        self.draw_settings_scrollbar(canvas, layout, first, rows.len(), count);
    }

    fn settings_header(
        &self,
        canvas: &mut Canvas,
        layout: NavigationLayout,
        title: &str,
        action: &str,
        root: bool,
    ) {
        let trailing = if root { 428 } else { 332 };
        let area = layout.chrome_horizontal(Rect::new(40, 36, layout.width - trailing, 90));
        if root {
            let search = settings_search_button(layout);
            let ink = if canvas.control_pressed(search, false) {
                canvas.panel(search.inset(2), 16, 2, BLACK);
                PAPER
            } else {
                BLACK
            };
            canvas.icon(search.inset(20), bar_icons::SEARCH, ink);
        }
        canvas.text(
            area,
            title,
            aligned(
                layout,
                TextStyle::new(if root { 64 } else { 56 }).bold().lines(1),
            ),
        );
        canvas.button(settings_button(layout), action, true, false);
        if !root {
            canvas.fill(Rect::new(0, 128, layout.width, 2), BLACK);
        }
    }

    fn draw_settings_scrollbar(
        &self,
        canvas: &mut Canvas,
        layout: NavigationLayout,
        first: usize,
        shown: usize,
        total: usize,
    ) {
        if shown < total {
            let height = layout.height - 130 - BOTTOM_MARGIN;
            let h = (height * shown as i32 / total as i32).max(24);
            let y = 130 + (height - h) * first as i32 / (total - shown) as i32;
            canvas.fill(
                layout.chrome_horizontal(Rect::new(layout.width - 20, y, 6, h)),
                100,
            );
        }
        if let Some(notice) = &self.notice {
            let rect = layout.footer_text(40, 103, 94);
            canvas.panel(rect, 16, 2, PAPER);
            canvas.text(rect.inset(12), notice, TextStyle::new(27).center().lines(2));
        }
    }

    fn draw_setting(
        &self,
        canvas: &mut Canvas,
        layout: NavigationLayout,
        row: Rect,
        item: &Item,
        accessory: Option<RowAccessory>,
    ) {
        let rtl = layout.chrome_is_rtl();
        let large = self.controls.large_toolbar;
        let heading = matches!(item.action, Action::Heading);
        let toggle = match (accessory, &item.action) {
            (Some(RowAccessory::Toggle(on)), _) => Some(on),
            (_, Action::ToggleBookmarkFlipping) => Some(self.bookmark_flipping_active()),
            (_, Action::TogglePublisherFooter) => Some(self.publisher_footer_enabled()),
            (_, Action::TogglePublisherMargins) => Some(self.publisher_margins_enabled()),
            (_, Action::ToggleNonlinear) => self
                .active
                .as_ref()
                .map(|book| book.reading.config.hide_nonlinear),
            (_, Action::SetReadingControls(next)) => toggle_value(&self.controls, next),
            _ => None,
        };
        let pressed = !heading && canvas.control_pressed(row, false);
        if pressed {
            canvas.panel(row.inset(3), 16, 2, BLACK);
        }
        let ink = if pressed {
            PAPER
        } else if item.dim {
            SECONDARY
        } else {
            BLACK
        };
        let center = row.y + row.h / 2;
        let inset = if matches!(self.screen, Screen::ReadingActions(_)) && !heading {
            canvas.icon(
                inset_edge(layout, row, 30, center - 26, 52, 52),
                bar_icons::action_icon(&item.action),
                ink,
            );
            108
        } else {
            32
        };
        let width = row.w - inset - if toggle.is_some() { 168 } else { 88 };
        let label = |y, h| inset_edge(layout, row, inset, y, width, h);
        // Leave room for the value and switch even with a translated name.
        let mut px = if large { 40 } else { 38 };
        let title_style = |size| TextStyle::new(size).bold().ink(ink).break_long_words();
        let mut lines;
        loop {
            lines = canvas
                .text_pages(label(row.y, row.h), &item.title, title_style(px))
                .len()
                .clamp(1, 2);
            if lines == 1 || px <= 28 {
                break;
            }
            px -= 2;
        }
        let title_h = px * 5 * lines as i32 / 4;
        // The switch already communicates the state. Keep useful context
        // such as an interval, but don't repeat a bare "On" or "Off".
        let detail = item.detail.as_deref().filter(|value| {
            let language = self.controls.interface_language;
            toggle.is_none()
                || !["Off", "On"]
                    .iter()
                    .any(|key| *value == *key || *value == language.text(key))
        });
        let mut value_px = if large { 30 } else { 28 };
        let mut value_lines = 0;
        if let Some(value) = detail {
            value_lines = 1;
            let available = row.h - title_h - 8;
            let wrapped_px = value_px.min(available * 2 / 5);
            if wrapped_px >= 24
                && canvas
                    .text_pages(label(row.y, available), value, TextStyle::new(value_px))
                    .len()
                    > 1
            {
                value_px = wrapped_px;
                value_lines = 2;
            }
        }
        let value_h = value_px * 5 * value_lines / 4;
        let y = center - (title_h + value_h) / 2;
        canvas.text(
            label(y, title_h + 5),
            &item.title,
            aligned(layout, title_style(px).lines(lines)),
        );
        if let Some(value) = detail {
            let style = TextStyle::new(value_px)
                .lines(value_lines as usize)
                .ink(if pressed { PAPER } else { SECONDARY });
            canvas.text(
                label(y + title_h, value_h + 4),
                value,
                aligned(layout, style),
            );
        }
        if let Some(on) = toggle {
            let area = inset_edge(layout, row, row.w - 152, center - 32, 112, 64);
            if pressed {
                canvas.pill(area.inset(-4), 1, PAPER);
            }
            primitive_ui::switch(canvas, area, on);
        } else if !heading
            && accessory != Some(RowAccessory::None)
            && !(matches!(self.screen, Screen::ReadingActions(_))
                && matches!(
                    item.action,
                    Action::Chapter(_)
                        | Action::SavedMark(_)
                        | Action::SavedMarkEdge(_)
                        | Action::LatestSavedMark
                        | Action::PageBookmark(_)
                        | Action::ReturnToLocation
                        | Action::NextLocation
                        | Action::SaveBookData
                        | Action::ToggleReflow
                        | Action::ScanContrast(_)
                ))
        {
            let icon = match item.action {
                Action::RefreshDisplay
                | Action::SetReadingOrientation(_)
                | Action::SetReadingControls(_) => bar_icons::REFRESH,
                _ if rtl => bar_icons::PREVIOUS_PAGE,
                _ => bar_icons::NEXT_PAGE,
            };
            canvas.icon(
                inset_edge(layout, row, row.w - 78, center - 23, 46, 46),
                icon,
                ink,
            );
        }
    }

    pub(super) fn settings_input(&mut self, input: Input) -> Option<Change> {
        let layout = self.navigation_layout();
        if let Input::Tap(x, y) = input {
            if self.screen == Screen::ReadingControls
                && settings_search_button(layout).contains(x, y)
            {
                self.begin_menu_search();
                return Some(Change::Partial);
            }
            if settings_button(layout).contains(x, y) {
                if matches!(self.screen, Screen::ReadingActions(_)) {
                    return Some(self.open_book_actions());
                }
                if self.screen == Screen::WikipediaSettings
                    && self.wikipedia_folder_picker.is_some()
                {
                    self.wikipedia_folder_picker = None;
                    self.reveal_setting(0, self.items().len());
                } else if self.is_settings_child() {
                    let target = self
                        .controls_view
                        .path
                        .iter()
                        .rev()
                        .nth(1)
                        .map_or(Screen::ReadingControls, |d| d.screen);
                    self.show(target);
                } else if !self.return_to_reading_menu() {
                    self.show(if self.fixed.is_some() || self.active.is_some() {
                        self.tools_screen()
                    } else {
                        Screen::Library
                    });
                }
                return Some(Change::Partial);
            }
        }
        let mut window = self.settings_window();
        let rows = self.list_geometry().rows;
        let first = window.first;
        let end = first + window.items.len();
        let destination = match input {
            Input::Swipe { dy, dx, .. } if dy.abs() > dx.abs() && dy.abs() >= 40. => {
                let delta = (dy.abs() / HOME_ROW_H as f32).round().max(1.) as usize;
                if dy < 0. {
                    if end >= window.total {
                        return Some(Change::None);
                    }
                    (first + delta).min(window.total.saturating_sub(rows))
                } else {
                    first.saturating_sub(delta)
                }
            }
            Input::PageBack => first.saturating_sub(rows),
            Input::PageForward if end < window.total => {
                (first + rows).min(window.total.saturating_sub(rows))
            }
            Input::Tap(x, y) => {
                let Some(i) = window.rows.iter().position(|r| r.contains(x, y)) else {
                    return Some(Change::None);
                };
                let action = match window.items.swap_remove(i).action {
                    Action::Heading => return Some(Change::None),
                    action => action,
                };
                self.controls_view.focus = None;
                return Some(match self.activate(action) {
                    Ok(()) => self.applied_change(),
                    Err(error) => self.report(error),
                });
            }
            Input::LongTap(x, y) if matches!(self.screen, Screen::ReadingActions(_)) => {
                let Some(i) = window.rows.iter().position(|r| r.contains(x, y)) else {
                    return Some(Change::None);
                };
                return Some(self.reading_action_hold(&window.items[i].action));
            }
            Input::PageForward | Input::LongTap(..) => return Some(Change::None),
            _ => return None,
        };
        if destination == first {
            return Some(Change::None);
        }
        self.controls_view.focus = None;
        if let Some(detail) = self.controls_view.path.last_mut() {
            detail.offset = destination % rows;
        } else {
            self.controls_view.offset = destination % rows;
        }
        self.navigate_list_page(destination / rows);
        self.notice = None;
        Some(Change::Partial)
    }
}

#[cfg(test)]
#[path = "controls_view_tests.rs"]
mod tests;
