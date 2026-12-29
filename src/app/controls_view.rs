//! Controls are a filtered view of the real settings. Every tab routes through
//! the same actions as the unfiltered list, including device-only switches.
use super::{
    Action, Canvas, Item, LIST_X, LIST_Y, NumberField, ReadingControls, Rect, Screen, bar_icons,
    interface_language::InterfaceLanguage, navigation_layout::NavigationLayout,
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
}

impl ControlsView {
    pub(super) fn items(self, mut items: Vec<Item>, controls: &ReadingControls) -> Vec<Item> {
        let category = |item: &Item| {
            // The orientation readouts and custom interval heading share the
            // inert Heading action. Only the build identifier belongs in General.
            if matches!(item.action, Action::Heading) && item.title != "Reader version" {
                Tab::Display
            } else {
                Tab::of(&item.action, controls)
            }
        };
        if self.selected != Tab::All {
            items.retain(|item| category(item) == self.selected);
        }
        // Stable, so custom interval headings, their presets, and paired light
        // controls stay together. No ordering depends on a translated label.
        items.sort_by_key(|item| match &item.action {
            Action::OpenQuickstart => 0,
            Action::Show(Screen::PageTurns) => 1,
            Action::Show(Screen::Gestures) => 2,
            Action::Show(Screen::FooterSettings) => 3,
            Action::Show(Screen::DocumentDefaults) => 4,
            Action::Show(Screen::BookmarkListSettings) => 5,
            Action::ShowDictionaries => 6,
            Action::Show(Screen::InterfaceLanguage) => 7,
            Action::Show(Screen::NavigationSettings) => 8,
            Action::Show(Screen::MenuActivationSettings) => 9,
            _ => 10 + category(item) as u8,
        });
        for item in &mut items {
            item.title = controls
                .interface_language
                .top_control_title(&item.title)
                .replace('−', "–");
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
            if pressed {
                canvas.panel(area.inset(3), 16, 2, BLACK);
            }
            let ink = if pressed {
                PAPER
            } else if self.selected == tab {
                BLACK
            } else {
                70
            };
            canvas.icon(
                Rect::new(area.x + area.w / 2 - 22, area.y + 6, 44, 44),
                tab.icon(),
                ink,
            );
            canvas.text(
                Rect::new(area.x, area.y + 53, area.w, 46),
                tab.label(language),
                TextStyle::new(30).bold().center().ink(ink),
            );
            if self.selected == tab {
                canvas.fill(
                    Rect::new(area.x + 12, area.bottom() - 5, area.w - 24, 7),
                    BLACK,
                );
            }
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
        true
    }
}

#[cfg(test)]
#[path = "controls_view_tests.rs"]
mod tests;
