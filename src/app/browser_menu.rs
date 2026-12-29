//! Menu commands share Primitive Browser's icon, name and short caption.
//! Keep the item's original title as the search key and accessible label.
use super::{
    Action, BarPanel, Branch, Button, Canvas, Icon, Item, NEXT_PAGE, PREVIOUS_PAGE,
    ReadingControls, Rect, Screen, Target, TextStyle, TopGroup,
};
use crate::app::interface_language::InterfaceLanguage;

// Keep commands in task order inside a tab. Group the typed actions,
// never their captions, so translations and variable book actions work.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Section {
    Book,
    Browse,
    Jumps,
    PageStyle,
    Advanced,
    Reading,
    Preferences,
    Session,
    Data,
    Find,
    Files,
    Reference,
    Books,
    Manage,
}

impl Section {
    fn title(self, language: InterfaceLanguage) -> &'static str {
        use Section::*;
        let names = match self {
            Book => [
                "This book",
                "Sách này",
                "Este libro",
                "Aquest llibre",
                "هذا الكتاب",
                "この本",
            ],
            Browse => [
                "Browse pages",
                "Duyệt trang",
                "Explorar páginas",
                "Explora les pàgines",
                "تصفح الصفحات",
                "ページを探す",
            ],
            Jumps => [
                "Moving around",
                "Di chuyển",
                "Navegación",
                "Navegació",
                "التنقل",
                "移動",
            ],
            PageStyle => [
                "Page appearance",
                "Hiển thị trang",
                "Aspecto de página",
                "Aspecte de la pàgina",
                "مظهر الصفحة",
                "ページの表示",
            ],
            Advanced => [
                "Fine adjustments",
                "Tinh chỉnh",
                "Ajustes avanzados",
                "Ajustos avançats",
                "ضبط دقيق",
                "詳細設定",
            ],
            Reading => [
                "Reading",
                "Đọc sách",
                "Lectura",
                "Lectura",
                "القراءة",
                "読書",
            ],
            Preferences => [
                "Reader preferences",
                "Tùy chọn Reader",
                "Preferencias del lector",
                "Preferències del lector",
                "تفضيلات القارئ",
                "リーダーの設定",
            ],
            Session => [
                "Reading session",
                "Phiên đọc",
                "Sesión de lectura",
                "Sessió de lectura",
                "جلسة القراءة",
                "読書セッション",
            ],
            Data => [
                "Reading data and shortcuts",
                "Dữ liệu và phím tắt",
                "Datos y atajos",
                "Dades i dreceres",
                "البيانات والاختصارات",
                "データとショートカット",
            ],
            Find => [
                "In this book",
                "Trong sách này",
                "En este libro",
                "En aquest llibre",
                "في هذا الكتاب",
                "この本の中",
            ],
            Files => [
                "Documents",
                "Tài liệu",
                "Documentos",
                "Documents",
                "المستندات",
                "文書",
            ],
            Reference => [
                "Look up and translate",
                "Tra cứu và dịch",
                "Consultar y traducir",
                "Consulta i traducció",
                "البحث والترجمة",
                "辞書と翻訳",
            ],
            Books => [
                "My books",
                "Sách của tôi",
                "Mis libros",
                "Els meus llibres",
                "كتبي",
                "マイブック",
            ],
            Manage => [
                "Files and bookmarks",
                "Tệp và dấu trang",
                "Archivos y marcadores",
                "Fitxers i punts",
                "الملفات والإشارات",
                "ファイルとブックマーク",
            ],
        };
        use InterfaceLanguage::*;
        names[match language {
            English => 0,
            Vietnamese => 1,
            Spanish => 2,
            Catalan => 3,
            Arabic => 4,
            Japanese => 5,
        }]
    }
}

pub(super) struct Tile {
    pub item: Item,
    pub link: Option<Target>,
    pub focused: bool,
}

impl Tile {
    fn section(&self, group: TopGroup) -> Section {
        use Section::*;
        let child = match self.link {
            Some(Target::Submenu(branch)) => branch,
            _ => None,
        };
        match group {
            TopGroup::Navigation if matches!(self.link, Some(Target::Toggle(BarPanel::Pages))) => {
                Book
            }
            TopGroup::Navigation => match self.item.action {
                Action::Show(
                    Screen::Contents
                    | Screen::FixedContents
                    | Screen::Bookmarks
                    | Screen::FixedBookmarks,
                )
                | Action::ToggleBookmark => Book,
                Action::Show(Screen::GoToPage | Screen::BookMap)
                | Action::Overview
                | Action::Skim => Browse,
                _ => Jumps,
            },
            TopGroup::Appearance => match self.item.action {
                Action::Show(Screen::StyleTweaks | Screen::FontRendering(_)) | Action::Heading => {
                    Advanced
                }
                _ => PageStyle,
            },
            TopGroup::Settings
                if matches!(
                    child,
                    Some(Branch::Input | Branch::Selection | Branch::Books)
                ) || matches!(self.item.action, Action::Show(Screen::FooterSettings)) =>
            {
                Reading
            }
            TopGroup::Settings => Preferences,
            TopGroup::Tools => match self.item.action {
                Action::ReadAlarm
                | Action::ReadingHistory(_)
                | Action::Show(Screen::Highlights)
                | Action::Heading => Session,
                _ => Data,
            },
            TopGroup::Search => match self.item.action {
                Action::Show(
                    Screen::Find | Screen::Matches | Screen::BookmarkFind | Screen::SearchSettings,
                ) => Find,
                Action::Show(Screen::LibraryFind) | Action::FileSearch(_) => Files,
                _ => Reference,
            },
            TopGroup::Library => match self.item.action {
                Action::OrganizeCurrent
                | Action::ListBooks(_)
                | Action::Show(Screen::OrganizeLibrary)
                | Action::OpenPreviousDocument => Books,
                _ => Manage,
            },
        }
    }
}

pub(super) struct Row {
    pub start: usize,
    pub end: usize,
    pub heading: Option<&'static str>,
}

/// Balance rows within each section. Carry search focus on the tile rather
/// than its position so sorting, extra actions and short rows can't move it.
pub(super) fn rows(
    tiles: &mut [Tile],
    group: Option<TopGroup>,
    max_columns: usize,
    language: InterfaceLanguage,
) -> Vec<Row> {
    let key = |tile: &Tile| group.map(|g| tile.section(g));
    tiles.sort_by_key(key);
    let mut rows = Vec::new();
    let mut start = 0;
    for section in tiles.chunk_by(|a, b| key(a) == key(b)) {
        let count = section.len();
        let lines = count.div_ceil(max_columns);
        for line in 0..lines {
            let end = start + count / lines + usize::from(line < count % lines);
            rows.push(Row {
                start,
                end,
                heading: key(&section[0]).map(|s| s.title(language)),
            });
            start = end;
        }
    }
    rows
}

pub(super) fn caption(
    item: &Item,
    link: Option<&Target>,
    controls: &ReadingControls,
) -> Option<String> {
    if controls.interface_language != InterfaceLanguage::English {
        return item.detail.clone();
    }
    // Short hints explain what is behind a command. Keep live state from
    // the model (timer, refresh interval, chosen font, etc.) intact.
    let hint = match link {
        Some(Target::Toggle(BarPanel::Pages)) => "Jump or pin",
        Some(Target::Submenu(Some(branch))) => match branch {
            Branch::Chapters => "Previous or next",
            Branch::Marks => "Saved places",
            Branch::Locations => "Recent jumps",
            Branch::Navigation => "Map and numbering",
            Branch::Text => "Type and spacing",
            Branch::Zoom => "Page size",
            Branch::Input => "Taps and swipes",
            Branch::Selection => "Highlights and notes",
            Branch::Books => "Defaults and saving",
            Branch::Interface => "Language and alerts",
            Branch::Refresh => "E-ink updates",
            Branch::Display => "Color and rotation",
            Branch::History => "Past searches",
            Branch::Lookup => "Language tools",
            Branch::Scan => "Crop and contrast",
            Branch::Folder => "Nearby files",
        },
        _ => match &item.action {
            Action::Show(screen) => match screen {
                Screen::Contents | Screen::FixedContents => "Chapter list",
                Screen::Bookmarks | Screen::FixedBookmarks => "Saved pages",
                Screen::GoToPage => "Enter a number",
                Screen::BookMap => "Chapter lengths",
                Screen::Find => "Words or phrases",
                Screen::BookmarkFind => "Saved text",
                Screen::LibraryFind => "Files and folders",
                Screen::DictionaryEntry => "Look up a word",
                Screen::FooterSettings => "Reading progress",
                Screen::ReadingControls => "All preferences",
                Screen::Library => "Files and folders",
                Screen::SearchSettings => "Match options",
                Screen::Matches => "Last search",
                Screen::Highlights => "Notes and highlights",
                Screen::Gestures => "Taps and swipes",
                Screen::PageTurns => "Zones and direction",
                Screen::LinkSettings => "Follow and return",
                Screen::ReadingProfiles => "Saved styles",
                Screen::TypographyRules => "Language rules",
                Screen::StyleTweaks => "Book styles",
                Screen::ReadingData => "Manage data",
                Screen::Vocabulary => "Saved words",
                _ => return item.detail.clone(),
            },
            Action::ToggleBookmark => "This page",
            Action::Overview => "Thumbnails",
            Action::BookMapOverview => "Whole book",
            Action::Skim => "Preview a jump",
            Action::ReadAlarm if item.detail.as_deref() == Some("Set an interval or alarm") => {
                "Set an alarm"
            }
            Action::TranslatePage => "Current page",
            Action::ReadingHistory(_) => "Time and pages",
            Action::OpenQuickstart => "Reader guide",
            Action::SaveBookData => "Save now",
            Action::PreviewKoReaderPosition => "Preview position",

            Action::OrganizeCurrent => "Info and cover",
            Action::BookmarkBrowser(_) => "Across books",
            Action::ListBooks(crate::app::BookList::Recent) => "Reading history",
            Action::ListBooks(crate::app::BookList::Favorites) => "Starred books",
            Action::BookShortcut(_) => "Quick access",
            Action::PinCurrentPage => "Return here later",
            _ => return item.detail.clone(),
        },
    };
    Some(hint.into())
}

pub(super) fn draw_tile(
    canvas: &mut Canvas,
    button: &Button,
    icon: Icon,
    toggle: Option<bool>,
    rtl: bool,
    size: i32,
    pressed: bool,
) {
    let rect = button.rect.inset(5);
    let active = pressed != button.selected;
    let ink = if active { 255 } else { 0 };
    let info = matches!(button.target, Target::Invoke(Action::Heading));
    let linked = matches!(button.target, Target::Submenu(Some(_)) | Target::Toggle(_));
    let align = |style: TextStyle| if rtl { style.right() } else { style };
    let edge = |w, leading| {
        if leading != rtl {
            rect.x + 16
        } else {
            rect.right() - w - 16
        }
    };
    if !info {
        canvas.panel(rect, 18, 2, 255 - ink);
        canvas.icon(Rect::new(edge(44, true), rect.y + 14, 44, 44), icon, ink);
        if let Some(enabled) = toggle {
            let switch = Rect::new(edge(80, false), rect.y + 14, 80, 44);
            if active {
                canvas.panel(switch.inset(-2), 22, 0, 255);
            }
            primitive_ui::switch(canvas, switch, enabled);
        } else if linked {
            canvas.icon(
                Rect::new(edge(34, false), rect.y + 18, 34, 34),
                if rtl { PREVIOUS_PAGE } else { NEXT_PAGE },
                ink,
            );
        }
    }
    let x = rect.x + 16;
    let width = rect.w - 32;
    let content_y = rect.y + if info { 12 } else { 60 };
    let bottom = rect.bottom() - 10;
    let bounds = Rect::new(x, content_y, width, bottom - content_y);
    let mut px = (size + 2).min(34);
    // Reserve a line for a live value such as the actual refresh rate.
    let wants_value = button.detail.is_some() && toggle.is_none();
    let preferred_height = bounds.h - if wants_value { 34 } else { 0 };
    let (style, lines, height) = loop {
        let style = align(TextStyle::new(px).bold().ink(ink).break_long_words());
        let count = canvas.text_pages(bounds, &button.label, style).len().max(1);
        let height = (px * 5 * count as i32 + 3) / 4;
        if px <= 24 || (height <= preferred_height && (count == 1 || px <= 28)) {
            let lines = count.min((bounds.h * 4 / (px * 5)).max(1) as usize);
            break (style, lines, (px * 5 * lines as i32 + 3) / 4);
        }
        px -= 2;
    };
    let subtitle = align(TextStyle::new(24).ink(if active { 255 } else { 85 }));
    let detail = button.detail.as_deref().filter(|s| {
        !s.is_empty()
            && toggle.is_none()
            && height + 34 <= bounds.h
            && canvas.text_pages(bounds, s, subtitle).len() == 1
    });
    let title_y = bottom - height - if detail.is_some() { 34 } else { 0 };
    canvas.text(
        Rect::new(x, title_y, width, height + 4),
        &button.label,
        style.lines(lines),
    );
    if let Some(detail) = detail {
        canvas.text(Rect::new(x, bottom - 30, width, 34), detail, subtitle);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{
        Reader,
        selection_viewport_tests::{adopt, capture, press, tap},
        tests::Fixture,
    };
    use crate::session::ReadingViewport;

    #[test]
    fn grouped_rows_preserve_every_command_and_its_search_focus() {
        let mut items = vec![
            Tile {
                item: Item::new("same", Action::Skim),
                link: None,
                focused: true,
            },
            Tile {
                item: Item::new("same", Action::ToggleBookmark),
                link: None,
                focused: false,
            },
            Tile {
                item: Item::new("same", Action::Overview),
                link: None,
                focused: false,
            },
            Tile {
                item: Item::new("same", Action::Show(Screen::GoToPage)),
                link: None,
                focused: false,
            },
            Tile {
                item: Item::new("same", Action::Show(Screen::BookMap)),
                link: None,
                focused: false,
            },
            Tile {
                item: Item::new("same", Action::Show(Screen::Links)),
                link: None,
                focused: false,
            },
        ];
        let layout = rows(
            &mut items,
            Some(TopGroup::Navigation),
            3,
            InterfaceLanguage::Vietnamese,
        );
        assert_eq!(
            layout.iter().map(|r| (r.start, r.end)).collect::<Vec<_>>(),
            [(0, 1), (1, 3), (3, 5), (5, 6)]
        );
        assert_eq!(layout[1].heading, Some("Duyệt trang"));
        assert!(items[1].focused && matches!(items[1].item.action, Action::Skim));
        assert_eq!(items.iter().filter(|i| i.focused).count(), 1);
    }

    #[test]
    fn menu_sections_have_separate_targets_and_return_to_the_open_page() {
        let fixture = Fixture::new();
        let pdf = fixture.root.join("Harbor.pdf");
        std::fs::write(&pdf, crate::fixed::tests::document()).unwrap();
        let fonts = [
            "NotoSans-Regular.ttf",
            "NotoSans-Bold.ttf",
            "NotoSansArabic-Regular.ttf",
        ]
        .map(|name| crate::test_fixture(&format!("fonts/{name}")));
        for path in [&fixture.book, &pdf] {
            let mut app = Reader::open(&fixture.root, &fixture.state, fonts.to_vec()).unwrap();
            app.open_path(path).unwrap();
            for (turn, viewport) in [ReadingViewport::PORTRAIT, ReadingViewport::LANDSCAPE]
                .into_iter()
                .enumerate()
            {
                let mut frame = adopt(&mut app, viewport, turn as u64 + 2);
                app.controls.large_toolbar = turn > 0;
                app.controls.interface_language = if turn > 0 {
                    InterfaceLanguage::Arabic
                } else {
                    InterfaceLanguage::English
                };
                let origin = app.current_history_location();
                app.open_reading_edge(true, 32.);
                app.reading_bottom = true;
                for group in TopGroup::ALL {
                    app.top_group = Some(group);
                    let bars = app.reading_bars();
                    assert!(!bars.panels_overlap());
                    assert!(!bars.section_labels.is_empty());
                    let (w, h) = viewport.dimensions();
                    for (i, b) in bars.buttons.iter().enumerate() {
                        let r = b.rect;
                        assert!(
                            r.x >= 0 && r.y >= 0 && r.right() <= w as i32 && r.bottom() <= h as i32,
                            "{}",
                            b.label
                        );
                        for other in bars
                            .buttons
                            .iter()
                            .skip(i + 1)
                            .map(|b| b.rect)
                            .chain(bars.section_labels.iter().map(|s| s.0))
                        {
                            assert!(
                                r.right() <= other.x
                                    || r.x >= other.right()
                                    || r.bottom() <= other.y
                                    || r.y >= other.bottom(),
                                "{} {r:?} vs {other:?}",
                                b.label
                            );
                        }
                    }
                    if group == TopGroup::Navigation && path == &fixture.book {
                        if turn == 0 {
                            assert_eq!(
                                bars.section_labels.iter().map(|s| s.1).collect::<Vec<_>>(),
                                ["This book", "Browse pages", "Moving around"]
                            );
                        } else {
                            capture(&app, &mut frame, "navigation-arabic.png", false);
                        }
                        let contents = bars
                            .buttons
                            .iter()
                            .find(|b| {
                                matches!(b.target, Target::Invoke(Action::Show(Screen::Contents)))
                            })
                            .unwrap();
                        press(&app, &mut frame, contents.rect, turn > 0);
                    }
                }
                let rect = app
                    .reading_bars()
                    .buttons
                    .into_iter()
                    .find(|b| matches!(b.target, Target::Dismiss))
                    .unwrap()
                    .rect;
                tap(&mut app, rect);
                assert_eq!(app.current_history_location(), origin);
            }
        }
    }
}
