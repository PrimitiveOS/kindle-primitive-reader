//! The top tabs and their first level of drill-down. Use action identity so
//! search, translations and document-specific menus always agree on the path.
use super::{
    Action, NumberField, Reader, Screen, TopGroup, bar_icons, interface_language::InterfaceLanguage,
};
use crate::reading_controls::ReadingControls;
use primitive_ui::Icon;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Branch {
    Chapters,
    Marks,
    Locations,
    Navigation,
    Text,
    Zoom,
    Input,
    Selection,
    Books,
    Interface,
    Refresh,
    Display,
    History,
    Lookup,
    Scan,
    Folder,
}

impl Branch {
    pub(super) fn label(self, language: InterfaceLanguage) -> &'static str {
        use Branch::*;
        let names = match self {
            Chapters => [
                "Chapters",
                "Chương",
                "Capítulos",
                "Capítols",
                "الفصول",
                "章",
            ],
            Marks => [
                "Jump to marks",
                "Đến dấu trang",
                "Ir a marcas",
                "Ves a les marques",
                "انتقل إلى علامة",
                "マークに移動",
            ],
            Locations => [
                "Back & forward",
                "Lịch sử vị trí",
                "Historial de posiciones",
                "Historial de posicions",
                "سجل المواقع",
                "移動履歴",
            ],
            Navigation => [
                "Navigation options",
                "Tùy chọn điều hướng",
                "Opciones de navegación",
                "Opcions de navegació",
                "خيارات التنقل",
                "移動オプション",
            ],
            Text => [
                "Text layout",
                "Bố cục chữ",
                "Diseño del texto",
                "Disseny del text",
                "تخطيط النص",
                "文字組み",
            ],
            Zoom => [
                "Zoom and fit",
                "Thu phóng",
                "Zoom y ajuste",
                "Zoom i ajust",
                "التكبير والملاءمة",
                "拡大と表示",
            ],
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
            Interface => [
                "Interface",
                "Giao diện",
                "Interfaz",
                "Interfície",
                "الواجهة",
                "インターフェース",
            ],
            Refresh => [
                "Screen refresh",
                "Làm mới màn hình",
                "Refresco de pantalla",
                "Refresc de pantalla",
                "تحديث الشاشة",
                "画面更新",
            ],
            Display => [
                "Screen & theme",
                "Màn hình và chủ đề",
                "Pantalla y tema",
                "Pantalla i tema",
                "الشاشة والمظهر",
                "画面とテーマ",
            ],
            History => [
                "Recent searches",
                "Lịch sử tìm kiếm",
                "Historial de búsqueda",
                "Historial de cerca",
                "سجل البحث",
                "検索履歴",
            ],
            Lookup => [
                "Lookup settings",
                "Cài đặt tra cứu",
                "Ajustes de consulta",
                "Paràmetres de consulta",
                "إعدادات البحث",
                "辞書と翻訳の設定",
            ],
            Scan => [
                "Scanned pages",
                "Trang quét",
                "Páginas escaneadas",
                "Pàgines escanejades",
                "الصفحات الممسوحة",
                "スキャンページ",
            ],
            Folder => [
                "In this folder",
                "Trong thư mục này",
                "En esta carpeta",
                "En aquesta carpeta",
                "في هذا المجلد",
                "このフォルダ内",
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

    pub(super) fn icon(self) -> Icon {
        use bar_icons::*;
        match self {
            Self::Chapters | Self::Books => BOOK,
            Self::Marks => BOOKMARK,
            Self::Locations | Self::History => CLOCK,
            Self::Navigation => DIRECTION,
            Self::Text => TEXT,
            Self::Zoom => ZOOM_IN,
            Self::Input => GESTURE,
            Self::Selection => HIGHLIGHT,
            Self::Interface => SLIDERS,
            Self::Display => DISPLAY,
            Self::Refresh => REFRESH,
            Self::Lookup => LANGUAGE,
            Self::Scan => IMAGE,
            Self::Folder => FOLDER,
        }
    }
}

pub(super) fn branch(
    group: TopGroup,
    action: &Action,
    current: &ReadingControls,
) -> Option<Branch> {
    use Branch::*;
    Some(match group {
        TopGroup::Navigation => match action {
            Action::Chapter(_)
            | Action::Show(Screen::ChapterNavigation | Screen::ContentsSettings) => Chapters,
            Action::SavedMark(_)
            | Action::SavedMarkEdge(_)
            | Action::LatestSavedMark
            | Action::PageBookmark(_)
            | Action::ToggleBookmarkFlipping => Marks,
            Action::ReturnToLocation
            | Action::NextLocation
            | Action::Show(Screen::LocationHistory) => Locations,
            Action::BookMapOverview
            | Action::Show(Screen::PageNumbering | Screen::PublisherPages | Screen::HiddenFlows)
            | Action::TogglePublisherFooter
            | Action::TogglePublisherMargins
            | Action::ToggleNonlinear
            | Action::SetReadingControls(_) => Navigation,
            _ => return None,
        },
        TopGroup::Appearance => match action {
            Action::Text(_)
            | Action::ApplyLogicalFont(..)
            | Action::ReadingMode(_)
            | Action::ResetText
            | Action::Show(Screen::NumberingValue(NumberField::LogicalFont(_))) => Text,
            Action::ZoomTargetContent(_)
            | Action::SetFixedTileZoom(..)
            | Action::ZoomTargetManual
            | Action::SetFixedFitAxis(_)
            | Action::Show(Screen::NumberingValue(NumberField::KoreaderZoomFactor)) => Zoom,
            _ => return None,
        },
        TopGroup::Settings => match action {
            Action::Show(
                Screen::Gestures
                | Screen::PageTurns
                | Screen::MenuActivationSettings
                | Screen::LinkSettings
                | Screen::NavigationSettings,
            )
            | Action::LockTouch => Input,
            Action::Show(
                Screen::LongPressSettings
                | Screen::SelectionPosition
                | Screen::BookmarkListSettings,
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
            Action::SetReadingControls(next) if next.large_toolbar != current.large_toolbar => {
                Interface
            }
            Action::SetReadingControls(next) if next.night_pages != current.night_pages => {
                return None;
            }
            Action::SetReadingControls(next) if next.palette != current.palette => Display,
            Action::SetReadingControls(next)
                if next.page_refresh != current.page_refresh
                    || next.night_page_refresh != current.night_page_refresh
                    || next.refresh_on_chapter_boundaries
                        != current.refresh_on_chapter_boundaries
                    || next.no_refresh_on_second_chapter_page
                        != current.no_refresh_on_second_chapter_page
                    || next.no_refresh_on_pictures != current.no_refresh_on_pictures
                    || next.custom_refresh_rates != current.custom_refresh_rates =>
            {
                Refresh
            }
            Action::SetReadingOrientation(_) => Display,
            Action::Show(
                Screen::InterfaceLanguage
                | Screen::DurationFormatSettings
                | Screen::ReadingNotifications
                | Screen::MemoryAlertSettings,
            )
            | Action::Heading => Interface,
            _ => return None,
        },
        TopGroup::Search => match action {
            Action::Show(
                Screen::OnlineHistory | Screen::DictionaryHistory | Screen::SearchHistory,
            ) => History,
            Action::Show(Screen::WikipediaSettings | Screen::TranslationSettings)
            | Action::ShowDictionaries => Lookup,
            _ => return None,
        },
        TopGroup::Tools => match action {
            Action::ScanContrast(_)
            | Action::CropPage
            | Action::ScanColumns
            | Action::SemiAutoCrop
            | Action::RecognizeText
            | Action::Show(Screen::OcrLanguage)
            | Action::ToggleReflow
            | Action::ReadFixedText
            | Action::ReflowScan => Scan,
            _ => return None,
        },
        TopGroup::Library => match action {
            Action::CurrentBookFolder | Action::OpenFolderFile(_) => Folder,
            _ => return None,
        },
    })
}

/// Keep only the edge into a full-screen list. Its own child screens still
/// manage their own Back behavior, editing and confirmation dialogs.
#[derive(Clone, Copy)]
pub(super) struct Return {
    destination: Screen,
    group: TopGroup,
    branch: Option<Branch>,
    row: usize,
    bottom: bool,
}

impl Reader {
    pub(super) fn menu_return_for(&self, action: &Action) -> Option<Return> {
        let group = self.top_group?;
        let destination = match action {
            Action::Show(
                screen @ (Screen::ReadingControls
                | Screen::StyleTweaks
                | Screen::FontRendering(super::eager_typography::Scope::Book)
                | Screen::FooterSettings
                | Screen::PageTurns
                | Screen::Gestures
                | Screen::MenuActivationSettings
                | Screen::NavigationSettings
                | Screen::LinkSettings
                | Screen::SelectionPosition
                | Screen::LongPressSettings
                | Screen::BookmarkListSettings
                | Screen::DocumentDefaults
                | Screen::EndActionSettings
                | Screen::MetadataSaveSettings
                | Screen::ReadingNotifications
                | Screen::MemoryAlertSettings
                | Screen::DurationFormatSettings
                | Screen::InterfaceLanguage
                | Screen::ChapterNavigation
                | Screen::ContentsSettings
                | Screen::PageNumbering
                | Screen::ReadingData
                | Screen::OrganizeLibrary
                | Screen::SearchSettings
                | Screen::DictionaryHistory
                | Screen::OnlineHistory
                | Screen::SearchHistory),
            ) => *screen,
            Action::ListBooks(_) => Screen::BookList,
            Action::ShowDictionaries => Screen::Dictionaries,
            _ => return None,
        };
        Some(Return {
            destination,
            group,
            branch: self.top_branch,
            row: self.top_menu_row,
            bottom: self.reading_bottom,
        })
    }

    pub(super) fn return_to_reading_menu(&mut self) -> bool {
        let Some(origin) = self
            .menu_return
            .filter(|origin| origin.destination == self.screen)
        else {
            return false;
        };
        self.show(self.tools_screen());
        self.top_group = Some(origin.group);
        self.top_branch = origin.branch;
        self.top_menu_row = origin.row;
        self.reading_bottom = origin.bottom;
        true
    }
}
