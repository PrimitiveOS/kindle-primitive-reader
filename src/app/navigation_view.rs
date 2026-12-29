//! Reader lists use the same geometry for touch, focus and ink, including
//! trailing switches and disabled entries. Only navigation hubs need icons.
use super::{
    Action, BookList, Canvas, Item, Rect, Row, RowAccessory, Rows, Screen, bar_icons,
    navigation_layout::NavigationLayout,
};
use primitive_ui::{BLACK, CAPTION, HAIRLINE, Icon, PAPER, SECONDARY, TextStyle};

pub(super) fn align(layout: NavigationLayout, style: TextStyle) -> TextStyle {
    if layout.chrome_is_rtl() {
        style.right()
    } else {
        style
    }
}

fn leading(screen: Screen, item: &Item) -> Option<Icon> {
    if let Some(icon) = item.leading_icon {
        return Some(icon);
    }
    if !matches!(
        screen,
        Screen::ReadingControls
            | Screen::OrganizeLibrary
            | Screen::ReadingData
            | Screen::BookDetails
            | Screen::BookList
            | Screen::MenuSearchResults
            | Screen::NavigationSettings
            | Screen::PageTurns
            | Screen::BookmarkListSettings
            | Screen::SearchSettings
    ) || matches!(item.action, Action::Heading)
    {
        return None;
    }
    Some(match item.action {
        Action::ListBooks(BookList::Recent) => bar_icons::CLOCK,
        Action::ListBooks(BookList::Favorites) => bar_icons::FAVORITE,
        Action::ListBooks(BookList::Authors) => bar_icons::EDIT,
        Action::ListBooks(BookList::Status(_)) => bar_icons::STATUS,
        Action::ListBooks(BookList::Collection(_) | BookList::AllCollections) => bar_icons::FOLDER,
        Action::Open(_) | Action::OpenTracked(_) => bar_icons::BOOK,
        Action::Show(Screen::PageTurns) => bar_icons::DIRECTION,
        Action::Show(Screen::Gestures | Screen::LongPressSettings) => bar_icons::GESTURE,
        Action::Show(Screen::DocumentDefaults) => bar_icons::PAGE,
        Action::Show(Screen::InterfaceLanguage) => bar_icons::LANGUAGE,
        Action::Show(Screen::BookmarkListSettings) => bar_icons::BOOKMARK,
        Action::Show(Screen::FooterSettings) => bar_icons::STATUS,
        Action::Show(Screen::MenuActivationSettings) => bar_icons::GRID,
        Action::Show(Screen::NavigationSettings) => bar_icons::JUMP,
        Action::Show(Screen::MetadataSaveSettings) => bar_icons::SAVE,
        _ => bar_icons::action_icon(&item.action),
    })
}

pub(super) fn draw_rows(
    canvas: &mut Canvas,
    layout: NavigationLayout,
    screen: Screen,
    group: &Rows<'_>,
    items: &[Item],
) {
    for (index, (row, item)) in group.rows.iter().zip(items).enumerate() {
        let Some(rect) = group.row_rect(index) else {
            continue;
        };
        draw_row(
            canvas,
            layout,
            rect,
            row,
            leading(screen, item),
            matches!(item.action, Action::Heading),
            item.dim,
        );
    }
}

pub(super) fn draw_row(
    canvas: &mut Canvas,
    layout: NavigationLayout,
    rect: Rect,
    row: &Row<'_>,
    icon: Option<Icon>,
    heading: bool,
    dim: bool,
) {
    let physical = |r| layout.chrome_horizontal(r);
    let pressed = !heading && canvas.control_pressed(rect, false);
    if pressed {
        canvas.panel(rect.inset(4), 16, 2, BLACK);
    }
    let ink = if pressed {
        PAPER
    } else if dim {
        SECONDARY
    } else {
        BLACK
    };
    let secondary = if pressed { PAPER } else { SECONDARY };
    let center = rect.y + rect.h / 2;
    let mut x = rect.x + 20;
    if let Some(icon) = icon {
        canvas.icon(physical(Rect::new(x, center - 24, 48, 48)), icon, ink);
        x += 76;
    }
    let end = rect.right() - 20;
    let trailing = match row.accessory {
        RowAccessory::None => 0,
        RowAccessory::Disclosure => {
            canvas.icon(
                physical(Rect::new(end - 40, center - 20, 40, 40)),
                if layout.chrome_is_rtl() {
                    bar_icons::PREVIOUS_PAGE
                } else {
                    bar_icons::NEXT_PAGE
                },
                secondary,
            );
            60
        }
        RowAccessory::Toggle(on) => {
            let toggle = physical(Rect::new(end - 112, center - 32, 112, 64));
            if pressed {
                canvas.circle(toggle.inset(-3), PAPER);
            }
            primitive_ui::switch(canvas, toggle, on);
            136
        }
    };
    let width = end - trailing - x;
    let section = heading && row.detail.is_none();
    let y = if row.detail.is_some() {
        center - 44
    } else {
        center - 25
    };
    let style = if section {
        TextStyle::new(31).bold().ink(60)
    } else {
        TextStyle::new(38).bold().ink(ink)
    };
    canvas.text(
        physical(Rect::new(x, y, width, 52)),
        row.title,
        align(layout, style),
    );
    if let Some(detail) = row.detail {
        canvas.text(
            physical(Rect::new(x, y + 51, width, 41)),
            detail,
            align(layout, CAPTION.ink(secondary)),
        );
    }
    canvas.fill(
        physical(Rect::new(x, rect.bottom() - 2, end - x, 2)),
        HAIRLINE,
    );
}

pub(super) fn empty_state(
    canvas: &mut Canvas,
    layout: NavigationLayout,
    screen: Screen,
    label: &str,
    english: bool,
) {
    let (icon, hint) = match screen {
        Screen::MenuSearchResults => (
            bar_icons::SEARCH,
            "Try a shorter name, such as “font” or “page”.",
        ),
        Screen::Matches | Screen::BookmarkMatches => {
            (bar_icons::SEARCH, "Try another word or a shorter phrase.")
        }
        Screen::Bookmarks | Screen::FixedBookmarks => (
            bar_icons::BOOKMARK,
            "Open Navigation and choose Add bookmark to save a page.",
        ),
        Screen::Highlights => (
            bar_icons::HIGHLIGHT,
            "Hold a word, drag across a passage and choose Highlight.",
        ),
        Screen::Vocabulary => (
            bar_icons::BOOK,
            "Open a word in the dictionary to add it here.",
        ),
        Screen::BookList => (bar_icons::BOOK, ""),
        _ => (bar_icons::FOLDER, ""),
    };
    let y = layout.height / 3;
    canvas.icon(
        Rect::new((layout.width - 112) / 2, y, 112, 112),
        icon,
        SECONDARY,
    );
    canvas.text(
        layout.body(y + 142, 70),
        label,
        TextStyle::new(40).bold().center(),
    );
    if english && !hint.is_empty() {
        canvas.text(
            layout.body(y + 220, 100),
            hint,
            TextStyle::new(30).ink(SECONDARY).center().lines(2),
        );
    }
}

pub(super) fn center_label(canvas: &mut Canvas, rect: Rect, label: &str, ink: u8) {
    let size = [32, 30, 28, 26, 24]
        .into_iter()
        .find(|size| canvas.measure_with_weight(label, *size, true) <= rect.w - 16)
        .unwrap_or(24);
    let lines = if rect.h >= 80 && canvas.measure_with_weight(label, size, true) > rect.w - 16 {
        2
    } else {
        1
    };
    let height = ((size * 13 / 10 + 2) * lines as i32).min(rect.h);
    canvas.text(
        Rect::new(
            rect.x + 8,
            rect.y + (rect.h - height) / 2,
            rect.w - 16,
            height,
        ),
        label,
        TextStyle::new(size).ink(ink).bold().center().lines(lines),
    );
}

pub(super) fn filter(canvas: &mut Canvas, rect: Rect, label: &str, selected: bool) {
    let filled = canvas.control_pressed(rect, false) != selected;
    canvas.panel(rect.inset(3), 16, 2, if filled { BLACK } else { PAPER });
    center_label(canvas, rect, label, if filled { PAPER } else { BLACK });
}
