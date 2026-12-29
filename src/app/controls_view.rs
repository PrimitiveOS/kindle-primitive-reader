//! Controls are a filtered view of the real settings. Every tab routes through
//! the same actions as the unfiltered list, including device-only switches.
use super::{
    Action, Canvas, Change, Input, Item, LIST_X, LIST_Y, NumberField, Reader, ReadingControls,
    Rect, Screen, bar_icons, interface_language::InterfaceLanguage,
    navigation_layout::NavigationLayout, quick_display::DisplayLevel, reading_bars::light_rows,
};
use primitive_ui::{BLACK, HAIRLINE, Icon, PAPER, TextStyle};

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

pub(super) const TABS_HEIGHT: i32 = 116;

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
enum Tab {
    #[default]
    All,
    Reading,
    Display,
    Marks,
    General,
}

impl Tab {
    fn category(item: &Item, controls: &ReadingControls) -> Self {
        // Inert rows are rotation status and refresh intervals, except the
        // build identifier. Keep their category through translation.
        if matches!(item.action, Action::Heading)
            && item
                .detail
                .as_deref()
                .is_none_or(|value| !value.starts_with("PrimitiveOS Reader "))
        {
            return Self::Display;
        }
        Self::of(&item.action, controls)
    }

    const TABS: [Self; 5] = [
        Self::All,
        Self::Reading,
        Self::Display,
        Self::Marks,
        Self::General,
    ];

    fn label(self, language: InterfaceLanguage) -> &'static str {
        let labels = match language {
            InterfaceLanguage::English => ["All", "Reading", "Display", "Marks", "General"],
            InterfaceLanguage::Vietnamese => ["Tất cả", "Đọc sách", "Màn hình", "Ghi chú", "Chung"],
            InterfaceLanguage::Spanish => ["Todo", "Lectura", "Pantalla", "Marcas", "General"],
            InterfaceLanguage::Catalan => ["Tot", "Lectura", "Pantalla", "Marques", "General"],
            InterfaceLanguage::Arabic => ["الكل", "القراءة", "العرض", "العلامات", "عام"],
            InterfaceLanguage::Japanese => ["すべて", "読書", "画面", "マーク", "一般"],
        };
        labels[self as usize]
    }

    fn icon(self) -> Icon {
        match self {
            Self::All => bar_icons::GRID,
            Self::Reading => bar_icons::BOOK,
            Self::Display => bar_icons::DISPLAY,
            Self::Marks => bar_icons::BOOKMARK,
            Self::General => bar_icons::SLIDERS,
        }
    }

    fn bounds(self, layout: NavigationLayout) -> Rect {
        let width = layout.width - LIST_X * 2;
        let x = |i| LIST_X + width * i / Self::TABS.len() as i32;
        let index = self as i32;
        layout.chrome_horizontal(Rect::new(
            x(index),
            LIST_Y,
            x(index + 1) - x(index),
            TABS_HEIGHT - 8,
        ))
    }

    fn of(action: &Action, current: &ReadingControls) -> Self {
        match action {
            Action::Show(
                Screen::BookmarkListSettings
                | Screen::SelectionPosition
                | Screen::LongPressSettings,
            )
            | Action::ShowDictionaries => Self::Marks,
            Action::Show(
                Screen::PageTurns
                | Screen::Gestures
                | Screen::NavigationSettings
                | Screen::MenuActivationSettings
                | Screen::DocumentDefaults
                | Screen::LinkSettings
                | Screen::EndActionSettings
                | Screen::FontRendering(_)
                | Screen::StyleTweaks
                | Screen::PanelZoomOptions,
            )
            | Action::OpenQuickstart
            | Action::OrganizeCurrent
            | Action::LockTouch
            | Action::PreviewKoReaderPosition => Self::Reading,
            Action::SetReadingControls(next)
                if next.invert_page_turn_buttons != current.invert_page_turn_buttons =>
            {
                Self::Reading
            }
            Action::Show(
                Screen::FooterSettings | Screen::NumberingValue(NumberField::RefreshRate(..)),
            )
            | Action::RefreshDisplay
            | Action::AdjustDisplayLevel(..)
            | Action::SetReadingOrientation(_)
            | Action::SetReadingControls(_) => Self::Display,
            _ => Self::General,
        }
    }
}

#[derive(Default, Clone, Copy)]
pub(super) struct ControlsView {
    selected: Tab,
    pub(super) page: usize,
    /// Row offset within a page for touch scrolling. Retained across Back.
    offset: usize,
}

impl ControlsView {
    pub(super) fn items(self, mut items: Vec<Item>, controls: &ReadingControls) -> Vec<Item> {
        let category = |item: &Item| Tab::category(item, controls);
        items.retain(|item| {
            // Each light row owns both steps and a meter. Only the full
            // settings list collapses the paired source actions.
            !matches!(item.action, Action::AdjustDisplayLevel(_, 1))
                && (self.selected == Tab::All || category(item) == self.selected)
        });
        // Stable sort preserves the custom interval heading and presets.
        items.sort_by_key(|item| {
            let priority = match &item.action {
                Action::Show(
                    Screen::PageTurns | Screen::BookmarkListSettings | Screen::InterfaceLanguage,
                )
                | Action::AdjustDisplayLevel(..) => 0,
                Action::Show(Screen::Gestures | Screen::FooterSettings)
                | Action::ShowDictionaries => 1,
                Action::Show(Screen::NavigationSettings) => 2,
                Action::Show(Screen::MenuActivationSettings) => 3,
                Action::Show(Screen::DocumentDefaults) => 4,
                Action::OpenQuickstart => 5,
                _ => 6,
            };
            (category(item) as u8, priority)
        });
        for item in &mut items {
            let title = match item.action {
                Action::AdjustDisplayLevel(DisplayLevel::FrontLight, _) => "Front light",
                Action::AdjustDisplayLevel(DisplayLevel::Warmth, _) => "Warmth",
                _ => &item.title,
            };
            item.title = controls
                .interface_language
                .top_control_title(title)
                .to_owned();
        }
        items
    }

    pub(super) fn draw_tabs(
        self,
        canvas: &mut Canvas,
        layout: NavigationLayout,
        language: InterfaceLanguage,
    ) {
        canvas.fill(layout.body(LIST_Y + TABS_HEIGHT - 8, 2), HAIRLINE);
        for tab in Tab::TABS {
            let area = tab.bounds(layout);
            let pressed = canvas.control_pressed(area, false);
            super::reading_bars::page_controls::draw_selector(
                canvas,
                area,
                tab.icon(),
                tab.label(language),
                30,
                self.selected == tab,
                pressed,
            );
        }
    }

    pub(super) fn select(&mut self, layout: NavigationLayout, x: f32, y: f32) -> bool {
        let Some(tab) = Tab::TABS
            .into_iter()
            .find(|tab| tab.bounds(layout).contains(x, y))
        else {
            return false;
        };
        self.selected = tab;
        self.page = 0;
        self.offset = 0;
        true
    }
}

/// Draw, hit testing and feedback all consume these same snapped rectangles.
/// The first/last partially visible group gets its own rounded card, so a
/// swipe never leaves a clipped title or half a switch.
struct Section {
    tab: Tab,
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

fn steps(layout: NavigationLayout, row: Rect) -> [Rect; 3] {
    let x = row.x + row.w * 3 / 10;
    let end = row.right() - 14;
    let y = row.y + (row.h - 100) / 2;
    [
        Rect::new(x, y, 100, 100),
        Rect::new(x + 100, y, end - x - 200, 100),
        Rect::new(end - 100, y, 100, 100),
    ]
    .map(|r| layout.chrome_horizontal(r))
}

const UP: Icon = Icon {
    stroke: &["M5 15 L12 8 L19 15"],
    fill: &[],
};
const DOWN: Icon = Icon {
    stroke: &["M5 9 L12 16 L19 9"],
    fill: &[],
};

fn scroll_buttons(layout: NavigationLayout) -> [Rect; 2] {
    [layout.previous(), layout.next()].map(|r| Rect::new(r.x, layout.height - 118, r.w, 100))
}

impl Reader {
    #[cfg(test)]
    pub(super) fn visible_setting(&self, label: &str) -> Option<Rect> {
        let window = self.settings_window();
        window
            .items
            .iter()
            .position(|i| i.title == label)
            .map(|i| window.rows[i])
    }

    fn settings_window(&self) -> Window {
        let layout = self.navigation_layout();
        let geometry = self.list_geometry();
        let all = self.items();
        let total = all.len();
        let first = (self.list_page * geometry.rows + self.controls_view.offset)
            .min(total.saturating_sub(1));
        let items: Vec<_> = all.into_iter().skip(first).take(geometry.rows).collect();
        let mut sections = Vec::new();
        let mut rows = Vec::new();
        let mut y = LIST_Y + TABS_HEIGHT;
        let mut index = 0;
        while index < items.len() {
            let tab = Tab::category(&items[index], &self.controls);
            let start = index;
            while index < items.len() && Tab::category(&items[index], &self.controls) == tab {
                index += 1;
            }
            let n = (index - start) as i32;
            let heading = layout.body(y + 8, 42);
            y += 52;
            // Recover space for the following section from this card, while
            // keeping every row at least 100px high, including in landscape.
            let bottom = if index == items.len() {
                (y + geometry.row_height * n).min(layout.height - 130)
            } else {
                (geometry.row(index).y - 6).max(y + n * 100)
            };
            let card = layout.body(y, bottom - y);
            for i in 0..n {
                let top = y + card.h * i / n;
                rows.push(layout.body(top, y + card.h * (i + 1) / n - top));
            }
            sections.push(Section {
                tab,
                heading,
                card,
                rows: start..index,
            });
            y = bottom + 6;
        }
        Window {
            sections,
            rows,
            items,
            first,
            total,
        }
    }

    pub(super) fn draw_settings(&self, canvas: &mut Canvas, title: &str, back: &str) {
        let layout = self.navigation_layout();
        let language = self.controls.interface_language;
        layout.header_action(canvas, title, language.text(back));
        self.controls_view.draw_tabs(canvas, layout, language);
        let window = self.settings_window();
        let large = self.controls.large_toolbar;
        for section in &window.sections {
            let heading = section.heading;
            canvas.text(
                layout.chrome_horizontal(Rect::new(
                    heading.x + 8,
                    heading.y,
                    heading.w - 16,
                    heading.h,
                )),
                section.tab.label(language),
                aligned(
                    layout,
                    TextStyle::new(if large { 30 } else { 28 }).bold().ink(65),
                ),
            );
            canvas.card(section.card);
            for index in section.rows.clone() {
                let row = window.rows[index];
                if index != section.rows.start {
                    canvas.fill(Rect::new(row.x + 32, row.y - 1, row.w - 64, 2), HAIRLINE);
                }
                self.draw_setting(canvas, layout, row, &window.items[index]);
            }
        }
        let shown = window.items.len();
        let end = window.first + shown;
        if shown < window.total {
            let height = layout.height - 130 - LIST_Y - TABS_HEIGHT;
            let h = height * shown as i32 / window.total as i32;
            let y = LIST_Y + TABS_HEIGHT + height * window.first as i32 / window.total as i32;
            canvas.fill(
                layout.chrome_horizontal(Rect::new(layout.width - 22, y, 7, h)),
                100,
            );
            for (button, available, arrow) in [
                (scroll_buttons(layout)[0], window.first > 0, UP),
                (scroll_buttons(layout)[1], end < window.total, DOWN),
            ] {
                let pressed = available && canvas.control_pressed(button, false);
                if pressed {
                    canvas.panel(button.inset(2), 18, 2, BLACK);
                }
                let ink = if pressed {
                    PAPER
                } else if available {
                    BLACK
                } else {
                    175
                };
                canvas.icon(
                    Rect::new(button.x + (button.w - 60) / 2, button.y + 20, 60, 60),
                    arrow,
                    ink,
                );
            }
        }
        if let Some(notice) = &self.notice {
            canvas.text(
                layout.footer_text(290, 113, 103),
                notice,
                TextStyle::new(27).center().lines(2),
            );
        } else if shown < window.total {
            let range = format!("{}–{} / {}", window.first + 1, end, window.total);
            canvas.text(
                layout.footer_text(290, 89, 56),
                &range,
                TextStyle::new(30).center().ink(65),
            );
        }
    }

    fn draw_setting(&self, canvas: &mut Canvas, layout: NavigationLayout, row: Rect, item: &Item) {
        let rtl = layout.chrome_is_rtl();
        let large = self.controls.large_toolbar;
        let light = matches!(item.action, Action::AdjustDisplayLevel(..));
        let heading = matches!(item.action, Action::Heading);
        let toggle = match &item.action {
            Action::SetReadingControls(next) => toggle_value(&self.controls, next),
            _ => None,
        };
        let pressed = !light && !heading && canvas.control_pressed(row, false);
        if pressed {
            canvas.panel(row.inset(3), 16, 2, BLACK);
        }
        let ink = if pressed { PAPER } else { BLACK };
        let width = if light {
            row.w * 3 / 10 - 38
        } else if toggle.is_some() {
            row.w - 200
        } else {
            row.w - 132
        };
        let label = |y, h| layout.chrome_horizontal(Rect::new(row.x + 32, y, width, h));
        let center = row.y + row.h / 2;
        let y = center - if item.detail.is_some() { 46 } else { 26 };
        canvas.text(
            label(y, 55),
            &item.title,
            aligned(
                layout,
                TextStyle::new(if large { 40 } else { 37 }).bold().ink(ink),
            ),
        );
        if let Some(value) = &item.detail {
            let style =
                TextStyle::new(if large { 30 } else { 28 }).ink(if pressed { PAPER } else { 78 });
            canvas.text(label(center + 4, 46), value, aligned(layout, style));
        }
        if let Action::AdjustDisplayLevel(control, _) = item.action {
            let [minus, meter, plus] = steps(layout, row);
            for (step, positive) in [(minus, false), (plus, true)] {
                let down = canvas.control_pressed(step, false);
                light_rows::draw_step(canvas, step, positive, down);
            }
            light_rows::draw_meter(
                canvas,
                meter,
                self.quick_display.level(control).unwrap_or(0),
                rtl,
            );
        } else if let Some(on) = toggle {
            let area = layout.chrome_horizontal(Rect::new(row.right() - 144, center - 32, 112, 64));
            if pressed {
                canvas.pill(area.inset(-4), 1, PAPER);
            }
            primitive_ui::switch(canvas, area, on);
        } else if !heading {
            let icon = match item.action {
                Action::RefreshDisplay
                | Action::SetReadingOrientation(_)
                | Action::SetReadingControls(_) => bar_icons::REFRESH,
                _ if rtl => bar_icons::PREVIOUS_PAGE,
                _ => bar_icons::NEXT_PAGE,
            };
            canvas.icon(
                layout.chrome_horizontal(Rect::new(row.right() - 78, center - 23, 46, 46)),
                icon,
                ink,
            );
        }
    }

    pub(super) fn settings_light_at(&self, x: f32, y: f32) -> Option<DisplayLevel> {
        let window = self.settings_window();
        let i = window.rows.iter().position(|row| row.contains(x, y))?;
        match window.items[i].action {
            Action::AdjustDisplayLevel(control, _) => Some(control),
            _ => None,
        }
    }

    pub(super) fn settings_input(&mut self, input: Input) -> Option<Change> {
        let layout = self.navigation_layout();
        if let Input::Tap(x, y) = input {
            if layout.back().contains(x, y) {
                return None;
            }
            if self.controls_view.select(layout, x, y) {
                self.navigate_list_page(0);
                self.notice = None;
                return Some(Change::Partial);
            }
        }
        let mut window = self.settings_window();
        let rows = self.list_geometry().rows;
        let [up, down] = scroll_buttons(layout);
        let first = window.first;
        let end = first + window.items.len();
        let destination = match input {
            Input::Swipe { dy, dx, .. } if dy.abs() > dx.abs() => {
                let delta = (dy.abs() / super::ROW_HEIGHT as f32).round().max(1.) as usize;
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
            Input::PageForward if end < window.total => first + rows,
            Input::LongTap(x, y) if up.contains(x, y) => 0,
            Input::LongTap(x, y) if down.contains(x, y) && end < window.total => {
                window.total.saturating_sub(1) / rows * rows
            }
            Input::Tap(x, y) if up.contains(x, y) => first.saturating_sub(rows),
            Input::Tap(x, y) if down.contains(x, y) && end < window.total => first + rows,
            Input::Tap(x, y) => {
                let Some(i) = window.rows.iter().position(|r| r.contains(x, y)) else {
                    return Some(Change::None);
                };
                let action = match window.items.swap_remove(i).action {
                    Action::AdjustDisplayLevel(control, _) => {
                        let [minus, meter, plus] = steps(layout, window.rows[i]);
                        if minus.contains(x, y) {
                            Action::AdjustDisplayLevel(control, -1)
                        } else if plus.contains(x, y) {
                            Action::AdjustDisplayLevel(control, 1)
                        } else if let Some(value) =
                            light_rows::meter_value(meter, x, y, layout.chrome_is_rtl())
                        {
                            Action::SetDisplayLevel(control, value)
                        } else {
                            return Some(Change::None);
                        }
                    }
                    Action::Heading => return Some(Change::None),
                    action => action,
                };
                return Some(match self.activate(action) {
                    Ok(()) => self.applied_change(),
                    Err(error) => self.report(error),
                });
            }
            Input::PageForward | Input::LongTap(..) => return Some(Change::None),
            _ => return None,
        };
        if destination == first {
            return Some(Change::None);
        }
        self.controls_view.offset = destination % rows;
        self.navigate_list_page(destination / rows);
        self.notice = None;
        Some(Change::Partial)
    }
}

#[cfg(test)]
#[path = "controls_view_tests.rs"]
mod tests;
