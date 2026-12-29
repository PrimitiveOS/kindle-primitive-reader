//! Settings sections and return paths for book actions that open their own lists.
use super::{
    Action, Change, NumberField, Reader, Screen, TopGroup, interface_language::InterfaceLanguage,
};
use crate::reading_controls::ReadingControls;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Branch {
    Input,
    Selection,
    Books,
    Refresh,
    Lookup,
}

impl Branch {
    pub(super) fn label(self, language: InterfaceLanguage) -> &'static str {
        use Branch::*;
        let names = match self {
            Input => [
                "Gestures & buttons",
                "Cử chỉ và nút",
                "Gestos y botones",
                "Gestos i botons",
                "الإيماءات والأزرار",
                "ジェスチャーとボタン",
            ],
            Selection => [
                "Selection & notes",
                "Chọn và ghi chú",
                "Selección y notas",
                "Selecció i notes",
                "التحديد والملاحظات",
                "選択とメモ",
            ],
            Books => [
                "Book settings",
                "Cài đặt sách",
                "Ajustes de libros",
                "Paràmetres de llibres",
                "إعدادات الكتب",
                "本の設定",
            ],
            Refresh => [
                "Screen refresh",
                "Làm mới màn hình",
                "Refresco de pantalla",
                "Refresc de pantalla",
                "تحديث الشاشة",
                "画面更新",
            ],
            Lookup => [
                "Lookup settings",
                "Cài đặt tra cứu",
                "Ajustes de consulta",
                "Paràmetres de consulta",
                "إعدادات البحث",
                "辞書と翻訳の設定",
            ],
        };
        names[match language {
            InterfaceLanguage::English => 0,
            InterfaceLanguage::Vietnamese => 1,
            InterfaceLanguage::Spanish => 2,
            InterfaceLanguage::Catalan => 3,
            InterfaceLanguage::Arabic => 4,
            InterfaceLanguage::Japanese => 5,
        }]
    }
}
pub(super) fn branch(
    group: TopGroup,
    action: &Action,
    current: &ReadingControls,
) -> Option<Branch> {
    use Branch::*;
    if group != TopGroup::Settings {
        return None;
    }
    Some(match action {
        Action::Show(
            Screen::Gestures
            | Screen::PageTurns
            | Screen::MenuActivationSettings
            | Screen::LinkSettings
            | Screen::NavigationSettings,
        )
        | Action::LockTouch => Input,
        Action::Show(
            Screen::LongPressSettings | Screen::SelectionPosition | Screen::BookmarkListSettings,
        )
        | Action::HighlightStyle => Selection,
        Action::Show(
            Screen::DocumentDefaults | Screen::EndActionSettings | Screen::MetadataSaveSettings,
        )
        | Action::LiveMetadata(_)
        | Action::MetadataArchive(_) => Books,
        Action::RefreshDisplay
        | Action::Show(Screen::NumberingValue(NumberField::RefreshRate(..))) => Refresh,
        Action::SetReadingControls(next)
            if next.invert_page_turn_buttons != current.invert_page_turn_buttons =>
        {
            Input
        }
        Action::SetReadingControls(next)
            if next.page_refresh != current.page_refresh
                || next.night_page_refresh != current.night_page_refresh
                || next.refresh_on_chapter_boundaries != current.refresh_on_chapter_boundaries
                || next.no_refresh_on_second_chapter_page
                    != current.no_refresh_on_second_chapter_page
                || next.no_refresh_on_pictures != current.no_refresh_on_pictures
                || next.custom_refresh_rates != current.custom_refresh_rates =>
        {
            Refresh
        }
        _ => return None,
    })
}

/// Full-screen lists keep their own navigation until Back reaches the
/// destination originally opened from a Book actions row.
#[derive(Clone, Copy)]
pub(super) struct Return {
    destination: Screen,
    group: Option<TopGroup>,
}

impl Reader {
    pub(super) fn remember_book_action(&mut self, destination: Screen) {
        let group = match self.screen {
            Screen::ReadingActions(group) => Some(group),
            _ if self.book_actions_open() => None,
            _ => return,
        };

        // Committing a jump or dismissing an overlay should land directly
        // on the page. The settings stack itself handles its own Back.
        self.menu_return = match destination {
            Screen::Contents
            | Screen::FixedContents
            | Screen::Bookmarks
            | Screen::FixedBookmarks
            | Screen::Highlights
            | Screen::BookMap
            | Screen::PageOverview
            | Screen::PublisherPages
            | Screen::AutoTurn
            | Screen::LocationHistory
            | Screen::Links
            | Screen::ReadingData
            | Screen::ImportPosition
            | Screen::BookArchive
            | Screen::BookDetails
            | Screen::OrganizeLibrary
            | Screen::BookList
            | Screen::DictionaryEntry
            | Screen::DictionaryHistory
            | Screen::Matches
            | Screen::Vocabulary
            | Screen::OnlineHistory
            | Screen::SearchHistory => Some(Return { destination, group }),
            Screen::ReadingHistory(_) | Screen::OnlineLookup if group.is_none() => {
                Some(Return { destination, group })
            }
            _ => None,
        };
    }

    pub(super) fn return_to_reading_menu(&mut self) -> bool {
        let Some(origin) = self
            .menu_return
            .filter(|origin| origin.destination == self.screen)
        else {
            return false;
        };
        self.menu_return = None;
        if let Some(group) = origin.group {
            self.show(Screen::ReadingActions(group));
        } else {
            self.open_book_actions();
        }
        true
    }

    pub(super) fn reading_action_hold(&mut self, action: &Action) -> Change {
        match action {
            Action::ReadAlarm => self.read_alarm.stop(),
            Action::OpenPreviousDocument => {
                match self.activate(Action::RecentHistory(
                    super::recent_history::Command::AskOpenLast(true),
                )) {
                    Ok(()) => self.applied_change(),
                    Err(error) => self.report(error),
                }
            }
            Action::PinCurrentPage
                if self
                    .open_book_id()
                    .and_then(|id| self.library.state(id))
                    .is_some_and(|state| state.pinned_position.is_some()) =>
            {
                self.request_pinned_location_removal()
            }
            _ => Change::None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::{Fixture, show_list_item, tap_contents_item, tap_reading_control};
    use primitive_app::App;
    use primitive_ui::Input;

    fn back(app: &mut Reader) {
        let rect = app.navigation_layout().back();
        assert_eq!(
            app.input(Input::Tap(
                (rect.x + rect.w / 2) as f32,
                (rect.y + rect.h / 2) as f32,
            )),
            Change::Partial
        );
    }

    #[test]
    fn book_action_lists_restore_their_parent_without_changing_the_open_page() {
        let fixture = Fixture::new();
        let mut app = fixture.app();
        app.open_path(&fixture.book).unwrap();
        let before = app.current_history_location();
        app.open_reading_edge(true, 120.);
        assert_eq!(tap_reading_control(&mut app, "More"), Change::Partial);
        assert!(app.book_actions_open());
        for (group, label, screen) in [
            (TopGroup::Navigation, "Auto turn", Screen::AutoTurn),
            (TopGroup::Tools, "Reading data", Screen::ReadingData),
            (TopGroup::Search, "Search history", Screen::SearchHistory),
            (TopGroup::Library, "Recently read", Screen::BookList),
        ] {
            let parent = app.reading_button(group.label());
            assert_eq!(
                tap_reading_control(&mut app, group.label()),
                Change::Partial
            );
            assert!(!app.book_actions_open());
            assert_eq!(app.screen, Screen::ReadingActions(group));
            assert!(
                !app.items()
                    .iter()
                    .any(|item| matches!(item.action, Action::ToggleBookmark))
            );
            show_list_item(&mut app, label);
            let child = app.visible_setting(label).unwrap();
            tap_contents_item(&mut app, label);
            assert_eq!(app.screen, screen);
            back(&mut app);
            assert_eq!(app.screen, Screen::ReadingActions(group));
            assert_eq!(app.visible_setting(label), Some(child));
            back(&mut app);
            assert!(app.book_actions_open());
            assert_eq!(app.reading_button(group.label()), parent);
            assert_eq!(app.current_history_location(), before);
        }
    }
}
