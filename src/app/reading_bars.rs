//! Independent navigation and configuration overlays for the reading viewport.

#[path = "bottom_config.rs"]
pub(super) mod bottom_config;
#[cfg(test)]
#[path = "config_tabs_tests.rs"]
mod config_tabs_tests;
#[path = "browser_menu.rs"]
mod browser_menu;
#[path = "font_meter.rs"]
mod font_meter;
#[path = "page_controls.rs"]
pub(super) mod page_controls;
#[path = "option_defaults.rs"]
pub(super) mod option_defaults;

use std::time::Instant;

use primitive_app::{App, Change};
#[cfg(test)]
use primitive_app::{HEIGHT, WIDTH};
use primitive_ui::{CAPTION, Canvas, HAIRLINE, Icon, Input, Rect, TextStyle};

use self::bottom_config::{ConfigRow, SINGLE_VIEW_SECTIONS, TEXT_SECTIONS, VIEW_SECTIONS};
use super::bar_icons::{NEXT_PAGE, PREVIOUS_PAGE, action_icon, group_icon, panel_icon};
use super::menu_search::mark_control;
use super::menu_tree::{Branch, branch};
use super::reading_notifications::Source;
use super::top_config::TopGroup;
use super::{Action, Item, Reader, Result, Screen};
use crate::reading_controls::ReadingControls;
#[cfg(test)]
use crate::session::PAGE_HEIGHT;
use crate::session::PagePaint;

pub(super) use crate::book_menus::BarPanel;

const GUTTER: i32 = 40;
const MIN_TARGET: i32 = 100;

#[derive(Clone, Copy)]
pub(super) enum ActivationOption {
    Tap,
    Swipe,
    AutoBottom,
}

impl ActivationOption {
    pub(super) fn checked(self, controls: ReadingControls) -> bool {
        match self {
            Self::Tap => controls.menu_activation.allows_tap(),
            Self::Swipe => controls.menu_activation.allows_swipe(),
            Self::AutoBottom => controls.auto_shows_bottom(true),
        }
    }
}

pub(super) fn menu_edge_height(width: f32, height: f32, x: f32) -> f32 {
    if (width / 4.0..=width * 0.75).contains(&x) {
        height / 5.0
    } else {
        height / 8.0
    }
}

impl BarPanel {
    fn tab(self) -> Self {
        match self {
            Self::TextLayout
            | Self::TextMargins
            | Self::TextStyle
            | Self::TextSpacing
            | Self::TextScreen
            | Self::TextRendering => Self::Text,
            Self::ViewLayout | Self::ViewScreen => Self::View,
            _ => self,
        }
    }
}

enum Target {
    Invoke(Action),
    Apply(Action, Option<(Source, String)>),
    Toggle(BarPanel),
    BottomSection(BarPanel),
    TopSection(TopGroup),
    Submenu(Option<Branch>),
    ParentNavigation,
    ScrollGroup(isize),
    Dismiss,
    Current(Action),
}

impl Target {
    fn icon(&self) -> Option<Icon> {
        match self {
            Self::Invoke(action) | Self::Apply(action, _) => Some(action_icon(action)),
            Self::Toggle(panel) | Self::BottomSection(panel) => Some(panel_icon(*panel)),
            Self::TopSection(group) => Some(group_icon(*group)),
            Self::Submenu(Some(child)) => Some(child.icon()),
            Self::Submenu(None) | Self::ParentNavigation => Some(super::bar_icons::BACK),
            Self::Current(_) | Self::ScrollGroup(_) | Self::Dismiss => None,
        }
    }
}

#[derive(Clone, Copy)]
enum Visual {
    Value,
    Done,
    Shortcut(Icon),
    Tile(Icon, Option<bool>, bool),
    Stepper(bool),
    ExactFont(bool),
}

struct Button {
    rect: Rect,
    label: String,
    detail: Option<String>,
    selected: bool,
    target: Target,
    visual: Visual,
}

impl Button {
    fn draw(mut self, canvas: &mut Canvas, size: i32) {
        let rect = self.rect;
        let info = matches!(self.target, Target::Invoke(Action::Heading));
        let pressed = !info && canvas.control_pressed(rect, false);
        // Some Kindle UI fonts lack the mathematical minus sign. Use the
        // en dash in the visible control, preserving the menu/search key.
        if self.label.contains('−') {
            self.label = self.label.replace('−', "–");
        }
        match self.visual {
            Visual::Tile(icon, toggle, rtl) => {
                return browser_menu::draw_tile(canvas, &self, icon, toggle, rtl, size, pressed);
            }
            _ if page_controls::draw_button(&self, canvas, size, pressed) => return,
            _ => {}
        }
        let tab = matches!(
            self.target,
            Target::Toggle(_) | Target::TopSection(_) | Target::BottomSection(_)
        );
        let active = match self.visual {
            Visual::Done => !pressed,
            _ if tab => pressed,
            _ => pressed != self.selected,
        };
        let ink = if active { 255 } else { 0 };
        // Leave a white gap between a current choice and its saved-default frame.
        if active || matches!(self.visual, Visual::Done) {
            let inset = match self.visual {
                Visual::Value | Visual::Done => 10,
                Visual::Shortcut(_) if matches!(self.target, Target::Current(_)) => 10,
                _ => 4,
            };
            canvas.panel(rect.inset(inset), 16, 2, 255 - ink);
        }
        match self.visual {
            Visual::Tile(..) | Visual::Stepper(_) | Visual::ExactFont(_) => unreachable!(),
            Visual::Shortcut(icon) => {
                let size = self.shortcut_label_size(canvas, size);
                let style = TextStyle::new(size)
                    .bold()
                    .center()
                    .ink(ink)
                    .break_long_words();
                let lines = if self.label.is_empty() {
                    0
                } else if size <= 24
                    && canvas.text_pages(rect.inset(4), &self.label, style).len() > 1
                {
                    2
                } else {
                    1
                };
                let text_height = (size * 5 * lines as i32 + 3) / 4;
                let glyph = (rect.h - text_height - 12).clamp(28, 50);
                let y = rect.y + (rect.h - text_height - glyph) / 2;
                if matches!(
                    self.target,
                    Target::Toggle(BarPanel::Text) | Target::Invoke(Action::ShowFonts)
                ) {
                    canvas.text(
                        Rect::new(rect.x, y, rect.w, glyph),
                        "Aa",
                        TextStyle::new(glyph * 4 / 5).bold().center().ink(ink),
                    );
                } else {
                    canvas.icon(
                        Rect::new(rect.x + (rect.w - glyph) / 2, y, glyph, glyph),
                        icon,
                        ink,
                    );
                }
                if text_height > 0 {
                    canvas.text(
                        Rect::new(rect.x + 4, y + glyph, rect.w - 8, text_height + 5),
                        &self.label,
                        style.lines(lines),
                    );
                }
            }
            Visual::Value | Visual::Done => {
                let size = self.shortcut_label_size(canvas, size);
                let height = size * 5 / 4;
                let style = TextStyle::new(size).center().ink(ink).break_long_words();
                canvas.text(
                    Rect::new(
                        rect.x + 4,
                        rect.y + (rect.h - height) / 2,
                        rect.w - 8,
                        height + 5,
                    ),
                    &self.label,
                    if matches!(self.visual, Visual::Value) && !active {
                        style
                    } else {
                        style.bold()
                    },
                );
            }
        }
        if tab && self.selected {
            canvas.fill(
                Rect::new(rect.x + 10, rect.bottom() - 6, rect.w - 20, 6),
                ink,
            );
        }
    }

    fn shortcut_label_size(&self, canvas: &mut Canvas, preferred: i32) -> i32 {
        let bounds = Rect::new(0, 0, self.rect.w - 8, self.rect.h);
        [preferred, 30, 28, 26, 24]
            .into_iter()
            .filter(|size| *size <= preferred)
            .find(|size| {
                canvas
                    .text_pages(
                        bounds,
                        &self.label,
                        TextStyle::new(*size).bold().break_long_words(),
                    )
                    .len()
                    == 1
            })
            .unwrap_or(preferred.min(24))
    }
}

#[derive(Default)]
struct Bars {
    width: i32,
    rtl: bool,
    top: Vec<Rect>,
    bottom: Vec<Rect>,
    title: Option<Rect>,
    rules: Vec<Rect>,
    page_card: Option<Rect>,
    font_meter: Option<font_meter::Meter>,
    row_labels: Vec<(Rect, String)>,
    row_information: Vec<(Rect, &'static str)>,
    row_help: Vec<(Rect, Action)>,
    /// Hold an option name: its help, current and default values (KOReader `optionsutil.showValues`).
    option_info: Vec<(Rect, option_defaults::OptionInfo)>,
    /// Hold a value: make it the default for new books (KOReader `configdialog` onMakeDefault).
    value_holds: Vec<(Rect, option_defaults::DefaultPrompt)>,
    /// Values new books get, drawn with a frame.
    default_marks: Vec<Rect>,
    buttons: Vec<Button>,
    menu_focus: Option<Rect>,
    group_header: Option<(Rect, String)>,
    section_labels: Vec<(Rect, &'static str)>,
    group_scroll: Option<GroupScroll>,
}

#[derive(Clone, Copy)]
struct GroupScroll {
    first_row: usize,
    last_first_row: usize,
    panel: Rect,
}

impl Bars {
    fn horizontal(&self, rect: Rect) -> Rect {
        if self.rtl {
            Rect::new(self.width - rect.right(), rect.y, rect.w, rect.h)
        } else {
            rect
        }
    }

    fn push(&mut self, rect: Rect, label: impl Into<String>, target: Target, selected: bool) {
        let rect = self.horizontal(rect);
        self.buttons.push(Button {
            rect,
            label: label.into(),
            detail: None,
            selected,
            target,
            visual: Visual::Value,
        });
    }

    fn shortcut(&mut self, rect: Rect, label: &str, target: Target, selected: bool) {
        let visual = target.icon().map_or(Visual::Value, Visual::Shortcut);
        self.push_visual(rect, label, target, selected, visual);
    }

    fn shortcut_with_icon(
        &mut self,
        rect: Rect,
        label: &str,
        target: Target,
        selected: bool,
        icon: Icon,
    ) {
        self.push_visual(rect, label, target, selected, Visual::Shortcut(icon));
    }

    fn push_visual(
        &mut self,
        rect: Rect,
        label: &str,
        target: Target,
        selected: bool,
        visual: Visual,
    ) {
        let rect = self.horizontal(rect);
        self.buttons.push(Button {
            rect,
            label: label.to_owned(),
            detail: None,
            selected,
            target,
            visual,
        });
    }

    fn group(
        &mut self,
        above: i32,
        available_height: i32,
        group: Option<TopGroup>,
        active: Option<Branch>,
        source: Vec<Item>,
        has_shortcuts: bool,
        controls: &ReadingControls,
        focus: Option<usize>,
        requested_first_row: usize,
    ) {
        let language = controls.interface_language;
        let mut items = Vec::new();
        use browser_menu::Tile;
        let mut children = Vec::new();
        for (ordinal, item) in source.into_iter().enumerate() {
            // Keep shortcuts in fixed positions. A top-only swipe still needs
            // these destinations, as does menu search by source ordinal.
            if has_shortcuts
                && matches!(
                    item.action,
                    Action::Show(
                        Screen::Contents
                            | Screen::FixedContents
                            | Screen::Bookmarks
                            | Screen::FixedBookmarks
                            | Screen::Find
                            | Screen::GoToPage
                            | Screen::TextHighlights
                    )
                )
            {
                continue;
            }
            let child = group.and_then(|tab| branch(tab, &item.action, controls));
            if child == active {
                items.push(Tile {
                    item,
                    link: None,
                    focused: focus == Some(ordinal),
                });
            } else if active.is_none()
                && let Some(child) = child
                && !children.contains(&child)
            {
                children.push(child);
            }
        }
        if active.is_none() {
            if group == Some(TopGroup::Navigation) {
                // The page grid is also addressable by menu search.
                items.push(Tile {
                    item: Item::new(language.text("Pages"), Action::Heading),
                    link: Some(Target::Toggle(BarPanel::Pages)),
                    focused: false,
                });
            }
            for child in children {
                items.push(Tile {
                    item: Item::new(child.label(language), Action::Heading),
                    link: Some(Target::Submenu(Some(child))),
                    focused: false,
                });
            }
        }
        let nested = active.is_some() || group.is_none();
        let title = active.map_or_else(
            || language.text(group.map_or("Pages", TopGroup::label)),
            |b| b.label(language),
        );
        if items.is_empty() {
            return;
        }
        let count = items.len();
        let wide = self.width > 1400;
        let columns = count.min(4);
        let row_height = if wide {
            168
        } else if controls.large_toolbar {
            198
        } else {
            184
        };
        let layout = browser_menu::rows(
            &mut items,
            if nested { None } else { group },
            columns,
            language,
        );
        let rows = layout.len();
        let row_limit = if active.is_some() { 2 } else { 4 };
        let section_height = 48;
        // A scrolling window needs space for a heading even when its first
        // visible row is the continuation of a section from the previous page.
        let headings = |start: usize, n: usize| {
            layout[start..start + n]
                .iter()
                .enumerate()
                .filter(|(offset, r)| {
                    r.heading.is_some()
                        && (*offset == 0 || layout[start + *offset - 1].heading != r.heading)
                })
                .count() as i32
        };
        let height_for = |start: usize, n: usize| {
            20 + n as i32 * row_height + section_height * headings(start, n)
        };
        let needs_scroll = rows > row_limit
            || height_for(0, rows) + if nested { MIN_TARGET } else { 0 } > available_height;
        let header_height = if needs_scroll || nested {
            MIN_TARGET
        } else {
            0
        };
        let visible_rows = (1..=rows.min(row_limit))
            .rev()
            .find(|&n| {
                (0..=rows - n).all(|start| height_for(start, n) + header_height <= available_height)
            })
            .unwrap_or(1);
        let last_first_row = rows.saturating_sub(visible_rows);
        let mut first_row = requested_first_row.min(last_first_row);
        if let Some(focus_row) = layout
            .iter()
            .position(|r| items[r.start..r.end].iter().any(|tile| tile.focused))
        {
            if focus_row < first_row {
                first_row = focus_row;
            } else if focus_row >= first_row + visible_rows {
                first_row = focus_row.saturating_add(1).saturating_sub(visible_rows);
            }
            first_row = first_row.min(last_first_row);
        }
        let height = height_for(first_row, visible_rows) + header_height;
        let y = above;
        let panel = Rect::new(0, y, self.width, height);
        self.top.push(panel);
        if needs_scroll || nested {
            let header = Rect::new(GUTTER, y, self.width - 2 * GUTTER, header_height);
            let first_item = layout[first_row].start + 1;
            let last_item = layout[first_row + visible_rows - 1].end;
            let inset = if nested { 160 } else { 0 };
            if nested {
                self.push_visual(
                    Rect::new(header.x, header.y, inset, header.h),
                    language.text("Back"),
                    if group.is_some() {
                        Target::Submenu(None)
                    } else {
                        Target::ParentNavigation
                    },
                    false,
                    Visual::Shortcut(if self.rtl { NEXT_PAGE } else { PREVIOUS_PAGE }),
                );
            }
            let header_text = self.horizontal(Rect::new(
                header.x + inset,
                header.y + (header.h - 35) / 2,
                header.w - inset - if needs_scroll { MIN_TARGET * 2 } else { 0 },
                42,
            ));
            self.group_header = Some((
                header_text,
                if needs_scroll {
                    format!("{title} · {first_item}–{last_item} of {count}")
                } else {
                    title.to_owned()
                },
            ));
            let previous = Rect::new(
                header.right() - MIN_TARGET * 2,
                header.y,
                MIN_TARGET,
                header.h,
            );
            let next = Rect::new(header.right() - MIN_TARGET, header.y, MIN_TARGET, header.h);
            if first_row > 0 {
                self.push_visual(
                    previous,
                    "",
                    Target::ScrollGroup(-1),
                    false,
                    Visual::Shortcut(if self.rtl { NEXT_PAGE } else { PREVIOUS_PAGE }),
                );
            }
            if first_row < last_first_row {
                self.push_visual(
                    next,
                    "",
                    Target::ScrollGroup(1),
                    false,
                    Visual::Shortcut(if self.rtl { PREVIOUS_PAGE } else { NEXT_PAGE }),
                );
            }
            self.group_scroll = needs_scroll.then_some(GroupScroll {
                first_row,
                last_first_row,
                panel,
            });
        }
        let mut top = y + header_height + 10;
        let mut tiles = items.into_iter().skip(layout[first_row].start);
        let mut last_heading = None;
        for line in &layout[first_row..first_row + visible_rows] {
            if let Some(name) = line.heading
                && last_heading != line.heading
            {
                self.section_labels.push((
                    Rect::new(GUTTER + 8, top + 5, self.width - 2 * (GUTTER + 8), 42),
                    name,
                ));
                top += section_height;
                last_heading = line.heading;
            }
            let row = Rect::new(GUTTER, top, panel.w - GUTTER * 2, row_height);
            top += row_height;
            let count = line.end - line.start;
            for (
                index,
                Tile {
                    item,
                    link,
                    focused,
                },
            ) in tiles.by_ref().take(count).enumerate()
            {
                let rect = cell(row, index, count);
                if focused {
                    self.menu_focus = Some(self.horizontal(rect));
                }
                let toggle = match &item.action {
                    Action::SetReadingControls(next) => {
                        super::controls_view::toggle_value(controls, next)
                    }
                    _ => None,
                };
                let visual = Visual::Tile(
                    link.as_ref()
                        .and_then(Target::icon)
                        .unwrap_or_else(|| action_icon(&item.action)),
                    toggle,
                    self.rtl,
                );
                let detail = browser_menu::caption(&item, link.as_ref(), controls);
                let target = if let Some(link) = link {
                    link
                } else if matches!(
                    item.action,
                    Action::SetReadingControls(_) | Action::SetReadingOrientation(_)
                ) {
                    Target::Apply(item.action, None)
                } else {
                    Target::Invoke(item.action)
                };
                let button_rect = self.horizontal(rect);
                self.buttons.push(Button {
                    rect: button_rect,
                    label: item.title,
                    detail,
                    selected: false,
                    target,
                    visual,
                });
            }
        }
    }

    fn configure(
        &mut self,
        above: i32,
        large: bool,
        current: BarPanel,
        language: super::interface_language::InterfaceLanguage,
        sections: &[(BarPanel, &str)],
        rows: Vec<ConfigRow>,
        focus: Option<usize>,
    ) {
        if rows.is_empty() {
            return;
        }
        // Pin the section tabs just above the reading shortcuts. Only the
        // options grow upward when the reader switches to a taller section.
        let preferred = if large { 116 } else { MIN_TARGET + 4 };
        // Reserve the same rail for every section, including sections that
        // need a second line for a translated caption. Reduce the glyph in
        // landscape, leaving the touch area at full size.
        let section_height = if sections.is_empty() {
            0
        } else if self.width > above {
            124
        } else if large {
            156
        } else {
            148
        };
        let tab_y = above - section_height;
        let available = tab_y - 36;
        let width = self.width;
        // On a short, wide display, pair adjacent controls instead of making
        // every target smaller. Preserve option order for search and holds.
        let option_space = available - MIN_TARGET; // Leave a strip of the page visible.
        let pair_short_rows = width / 2 >= 2 * GUTTER + 272 + 4 * (MIN_TARGET + 6)
            && rows.iter().map(ConfigRow::lines).sum::<usize>() as i32 * preferred > option_space;
        let mut positions = Vec::with_capacity(rows.len());
        let mut lines = 0;
        while positions.len() < rows.len() {
            let index = positions.len();
            let row = &rows[index];
            if pair_short_rows
                && row.fits_half_row()
                && rows.get(index + 1).is_some_and(ConfigRow::fits_half_row)
            {
                positions.push((lines, 0, width / 2));
                positions.push((lines, width / 2, width - width / 2));
            } else {
                positions.push((lines, 0, width));
            }
            lines += row.lines() as i32;
        }
        let row_height = (option_space / lines).clamp(MIN_TARGET + 4, preferred);
        let height = lines * row_height + section_height + 36;
        let panel = Rect::new(0, above - height, width, height);
        self.bottom.push(panel);
        // The minimum gutter accommodates long preset rows on narrow screens.
        let inset = ((width - 1_040) / 2).clamp(12, GUTTER);
        self.page_card = Some(Rect::new(
            inset,
            panel.y + 16,
            width - 2 * inset,
            lines * row_height + 8,
        ));
        if !sections.is_empty() {
            let row = Rect::new(GUTTER, tab_y, width - 2 * GUTTER, section_height);
            for (index, &(section, label)) in sections.iter().enumerate() {
                self.shortcut(
                    cell(row, index, sections.len()),
                    language.text(label),
                    Target::BottomSection(section),
                    section == current,
                );
            }
        }
        let mut option = (String::new(), String::new());
        for (index, (row, (line, x, span))) in rows.into_iter().zip(positions).enumerate() {
            let y = panel.y + 20 + line * row_height;
            let columns = row.columns();
            let block_height = row.lines() as i32 * row_height;
            if x > 0 {
                self.rules
                    .push(Rect::new(x - 1, y + 14, 2, row_height - 28));
            } else if index > 0 {
                self.rules
                    .push(Rect::new(inset + 32, y - 1, width - 2 * (inset + 32), 2));
            }
            // A row without a label, or a Fine row, continues the option above it (Line spacing's second row).
            if !row.label.is_empty() && !option_defaults::continues_option(&row.english) {
                option = (
                    option_defaults::option_name(&row.label).to_owned(),
                    option_defaults::option_name(&row.english).to_owned(),
                );
            }
            if focus == Some(index) {
                let focus = self.horizontal(Rect::new(x + 12, y, span - 24, block_height));
                self.menu_focus = Some(focus);
            }
            if let Some(size) = row.font_size {
                let pad = inset + 20;
                self.font_row(
                    row,
                    size,
                    Rect::new(x + pad, y, span - 2 * pad, block_height),
                    &option,
                );
                continue;
            }
            // Spend spare space on the label before resorting to the narrow
            // preset layout. A custom zoom can add a tenth value to the row.
            let min_choices = columns as i32 * MIN_TARGET;
            let desired = if span < width {
                GUTTER + 12
            } else {
                GUTTER + 32
            };
            let min_label = row.label_width.unwrap_or(136);
            let gutter = ((span - min_label - min_choices) / 2).clamp(inset, desired);
            let content = span - 2 * gutter;
            let label_width = if row.label.is_empty() {
                0
            } else {
                272.min(content - min_choices)
            };
            if label_width != 0 {
                let label = Rect::new(x + gutter, y, label_width - 12, block_height);
                let label = self.horizontal(label);
                let info = option_defaults::OptionInfo::for_row(&row, &option);
                self.row_labels.push((label, row.label));
                if let Some(action) = row.help {
                    self.row_help.push((label, action));
                } else {
                    self.option_info.push((label, info));
                }
            }
            let mut options = Rect::new(
                x + gutter + label_width,
                y,
                content - label_width,
                row_height,
            );
            if let Some(information) = row.information {
                let info_width = if row.choices.is_empty() {
                    options.w
                } else {
                    options.w * 2 / 3
                };
                let information_rect =
                    self.horizontal(Rect::new(options.x, options.y, info_width, options.h));
                self.row_information.push((information_rect, information));
                options.x += info_width;
                options.w -= info_width;
            }
            for (index, mut choice) in row.choices.into_iter().enumerate() {
                let target = if choice.selected {
                    Target::Current(choice.action)
                } else if choice.live {
                    Target::Apply(choice.action, choice.feedback)
                } else {
                    Target::Invoke(choice.action)
                };
                let line = Rect::new(
                    options.x,
                    y + (index / columns) as i32 * row_height,
                    options.w,
                    row_height,
                );
                let column = index % columns;
                let rect = if options.w < columns as i32 * (MIN_TARGET + 6) {
                    full_width_cell(line, column, columns)
                } else {
                    cell(line, column, columns)
                };
                if choice.default {
                    let mark = self.horizontal(rect);
                    self.default_marks.push(mark);
                }
                if let Some(patch) = choice.default_patch.take() {
                    let hold = self.horizontal(rect);
                    self.value_holds.push((
                        hold,
                        option_defaults::DefaultPrompt {
                            option: option.0.clone(),
                            value: choice.title.clone(),
                            patch,
                        },
                    ));
                }
                if let Some(plus) = choice.stepper {
                    self.push_visual(rect, &choice.title, target, false, Visual::Stepper(plus));
                } else if let Some(icon) = choice.icon {
                    self.shortcut_with_icon(rect, &choice.title, target, choice.selected, icon);
                } else if !choice.live && !choice.selected {
                    self.shortcut(rect, &choice.title, target, false);
                } else {
                    self.push(rect, choice.title, target, choice.selected);
                }
            }
        }
    }

    fn button_at(&mut self, x: f32, y: f32) -> Option<Target> {
        if let Some(target) = self.font_meter.as_ref().and_then(|meter| meter.tap(x, y)) {
            return Some(target);
        }
        let index = self
            .buttons
            .iter()
            .position(|button| button.rect.contains(x, y))?;
        Some(self.buttons.swap_remove(index).target)
    }

    fn contains(&self, x: f32, y: f32) -> bool {
        self.top
            .iter()
            .chain(&self.bottom)
            .any(|rect| rect.contains(x, y))
    }

    fn visible(&self, height: u32) -> std::ops::Range<u32> {
        let top = self.top.last().map_or(0, |rect| rect.bottom() as u32);
        let bottom = self.bottom.last().map_or(height, |rect| rect.y as u32);
        top..bottom.max(top)
    }

    fn panels_overlap(&self) -> bool {
        self.top
            .last()
            .zip(self.bottom.last())
            .is_some_and(|(top, bottom)| top.bottom() > bottom.y)
    }

    fn scroll_group_by(&self, x: f32, y: f32, delta: isize) -> Option<usize> {
        let group = self.group_scroll?;
        if !group.panel.contains(x, y) {
            return None;
        }
        Some(
            group
                .first_row
                .saturating_add_signed(delta)
                .min(group.last_first_row),
        )
    }
}

fn cell(row: Rect, index: usize, count: usize) -> Rect {
    let x = row.x + row.w * index as i32 / count as i32;
    let right = row.x + row.w * (index as i32 + 1) / count as i32;
    Rect::new(x + 3, row.y + 2, right - x - 6, row.h - 4)
}

fn full_width_cell(row: Rect, index: usize, count: usize) -> Rect {
    let x = row.x + row.w * index as i32 / count as i32;
    let right = row.x + row.w * (index as i32 + 1) / count as i32;
    Rect::new(x, row.y + 2, right - x, row.h - 4)
}

impl Reader {
    pub(super) fn swipe_display_control(&mut self, input: Input, start_x: f32) -> Option<Change> {
        let Input::Swipe { dx, dy, start_y } = input else {
            return None;
        };
        if !self.touch_locked
            && matches!(self.screen, Screen::BookTools | Screen::FixedTools)
            && (self.top_group.is_some() || self.reading_panel == Some(BarPanel::Pages))
            && dy.abs() >= 48.0
            && dy.abs() > dx.abs() * 1.5
        {
            let bars = self.reading_bars();
            if let Some(row) = bars.scroll_group_by(start_x, start_y, if dy < 0.0 { 1 } else { -1 })
            {
                return Some(self.set_reading_group_row(row));
            }
        }
        if !self.touch_locked
            && self.screen == Screen::BookTools
            && self.reading_panel == Some(BarPanel::Text)
            && dx.abs() >= 48.
            && dx.abs() > dy.abs() * 1.5
        {
            let bars = self.reading_bars();
            let meter = bars.font_meter.as_ref()?;
            if meter.track.contains(start_x, start_y) {
                // Match Tools' relative swipe, one half-step per 48 px.
                let dx = if bars.rtl { -dx } else { dx };
                let settings = self.active.as_ref()?.reading.config.settings;
                let action = meter
                    .size
                    .step(settings, f64::from((dx / 48.).round()) * 0.5);
                return Some(self.apply_overlay_action(action));
            }
        }
        None
    }

    fn reading_bars(&self) -> Bars {
        let viewport = self.reading_viewport();
        let (width, screen_height) = viewport.dimensions();
        let width = width as i32;
        let mut bars = Bars {
            width,
            rtl: self.controls.interface_language.is_rtl(),
            ..Bars::default()
        };
        let large = self.controls.large_toolbar;
        let language = self.controls.interface_language;
        let fixed = self.fixed.as_ref().map(|document| &document.reading);
        let has_scan = self.supports_scan_panel();

        if self.reading_top {
            let height = if large { 112 } else { 100 };
            bars.top.push(Rect::new(0, 0, width, height));
            let top = |x, w| Rect::new(x, 0, w, height);
            let actions = width - GUTTER - 376;
            let left = GUTTER + 198;
            bars.title = Some(bars.horizontal(top(left, actions - left - 16)));
            for (rect, label, target) in [
                (
                    top(GUTTER, 178),
                    "Documents",
                    Target::Invoke(Action::Show(Screen::Library)),
                ),
                (
                    top(actions, 224),
                    "Menu search",
                    Target::Invoke(Action::SearchReadingMenus),
                ),
            ] {
                let label = if label == "Menu search" {
                    language.search_title(label)
                } else {
                    language.text(label)
                };
                bars.shortcut(rect, label, target, false);
            }
            bars.push_visual(
                top(actions + 224, 152),
                language.selection_text("Done"),
                Target::Dismiss,
                false,
                Visual::Done,
            );
            let tabs = Rect::new(0, height, width, if large { 136 } else { 124 });
            bars.top.push(tabs);
            let tab_row = Rect::new(GUTTER, height, width - 2 * GUTTER, tabs.h);
            for (index, group) in TopGroup::ALL.into_iter().enumerate() {
                bars.shortcut(
                    cell(tab_row, index, TopGroup::ALL.len()),
                    language.text(group.label()),
                    Target::TopSection(group),
                    self.top_group == Some(group)
                        || (group == TopGroup::Navigation
                            && self.reading_panel == Some(BarPanel::Pages)),
                );
            }
            if let Some(group) = self.top_group {
                let bottom_height = if self.reading_bottom {
                    if large { 112 } else { 104 }
                } else {
                    0
                };
                let lower_bound = screen_height as i32 - bottom_height;
                bars.group(
                    tabs.bottom(),
                    (lower_bound - tabs.bottom()).max(1),
                    Some(group),
                    self.top_branch,
                    self.top_config_items(group),
                    self.reading_bottom,
                    &self.controls,
                    self.menu_search.focused_top(group),
                    self.top_menu_row,
                );
            }
        }

        if self.reading_bottom {
            let height = if large { 112 } else { 104 };
            let bottom = Rect::new(0, screen_height as i32 - height, width, height);
            bars.bottom.push(bottom);
            let fixed_book = fixed.is_some();
            let supports_text = fixed.is_none_or(|reading| reading.supports_text());
            let tabs = [
                Some((
                    "Contents",
                    Target::Invoke(Action::Show(if fixed_book {
                        Screen::FixedContents
                    } else {
                        Screen::Contents
                    })),
                )),
                Some((
                    "Bookmarks",
                    Target::Invoke(Action::Show(if fixed_book {
                        Screen::FixedBookmarks
                    } else {
                        Screen::Bookmarks
                    })),
                )),
                supports_text.then_some((
                    "Highlights",
                    Target::Invoke(Action::Show(Screen::TextHighlights)),
                )),
                supports_text.then_some(("Find", Target::Invoke(Action::Show(Screen::Find)))),
                Some(("Go to", Target::Invoke(Action::Show(Screen::GoToPage)))),
                Some(if fixed_book {
                    ("View", Target::Toggle(BarPanel::View))
                } else {
                    ("Text", Target::Toggle(BarPanel::Text))
                }),
                has_scan.then_some(("Scan", Target::Toggle(BarPanel::Scan))),
            ];
            // Only reserve space for actions this document supports. Give
            // the longer labels more room on a crowded fixed-layout toolbar.
            let mut strip = Rect::new(GUTTER, bottom.y, width - 2 * GUTTER, bottom.h);
            if !self.reading_top {
                strip.w -= 152;
            }
            let count = tabs.iter().flatten().count();
            let dense = supports_text && strip.w < 172 * count as i32;
            let long = if dense {
                (strip.w - (count as i32 - 3) * 106).min(518)
            } else {
                0
            };
            let split = if dense { 3 } else { 0 };
            let leading = Rect::new(strip.x, strip.y, long, strip.h);
            let trailing = Rect::new(strip.x + long, strip.y, strip.w - long, strip.h);
            for (index, (label, target)) in tabs.into_iter().flatten().enumerate() {
                let rect = if index < split {
                    cell(leading, index, split)
                } else {
                    cell(trailing, index - split, count - split)
                };
                let selected = matches!(target, Target::Toggle(panel) if self.reading_panel.map(BarPanel::tab) == Some(panel));
                bars.shortcut(rect, language.text(label), target, selected);
            }
            if !self.reading_top {
                let done = Rect::new(strip.right(), strip.y, 152, strip.h);
                bars.push_visual(
                    done,
                    language.selection_text("Done"),
                    Target::Dismiss,
                    false,
                    Visual::Done,
                );
            }
        }

        if let Some(panel) = self.reading_panel {
            let above = bars
                .bottom
                .first()
                .map_or(viewport.page_height() as i32, |rect| rect.y);
            if panel == BarPanel::Pages {
                let top_bound = if self.reading_top {
                    if large { 248 } else { 224 }
                } else {
                    0
                };
                bars.group(
                    top_bound,
                    (above - top_bound).max(1),
                    None,
                    None,
                    self.page_actions(),
                    self.reading_bottom,
                    &self.controls,
                    self.menu_search.focused_bottom(panel),
                    self.page_menu_row,
                );
            } else if self.reading_bottom {
                bars.configure(
                    above,
                    large,
                    panel,
                    language,
                    self.bottom_menu_sections(panel),
                    self.bottom_config_rows(panel),
                    self.menu_search.focused_bottom(panel),
                );
            }
        }
        bars
    }

    fn set_reading_group_row(&mut self, row: usize) -> Change {
        self.menu_search.clear_overlays();
        if self.top_group.is_some() {
            self.top_menu_row = row;
        } else if self.reading_panel == Some(BarPanel::Pages) {
            self.page_menu_row = row;
        }
        Change::Partial
    }

    fn scroll_reading_group(&mut self, rows: isize) -> Change {
        let Some(group) = self.reading_bars().group_scroll else {
            return Change::None;
        };
        let row = group
            .first_row
            .saturating_add_signed(rows)
            .min(group.last_first_row);
        self.set_reading_group_row(row)
    }

    fn reading_tool_page_input(
        &mut self,
        reading_screen: Screen,
        input: Input,
        direction: isize,
    ) -> Change {
        if let Some(group) = self.reading_bars().group_scroll {
            let row = group
                .first_row
                .saturating_add_signed(direction)
                .min(group.last_first_row);
            if row != group.first_row {
                return self.set_reading_group_row(row);
            }
        }
        self.show(reading_screen);
        match self.input(input) {
            Change::None => Change::Partial,
            change => change,
        }
    }

    fn bottom_menu_sections(&self, panel: BarPanel) -> &'static [(BarPanel, &'static str)] {
        match panel.tab() {
            BarPanel::Text if self.supports_word_spacing() => &TEXT_SECTIONS,
            BarPanel::Text => &TEXT_SECTIONS[..TEXT_SECTIONS.len() - 1],
            BarPanel::View if self.supports_view_layout() => &VIEW_SECTIONS,
            BarPanel::View => &SINGLE_VIEW_SECTIONS,
            _ => &[],
        }
    }

    pub(super) fn menu_search_panels(&self) -> Vec<(BarPanel, String)> {
        let language = self.controls.interface_language;
        let (root, panel) = if self.fixed.is_some() {
            ("View", BarPanel::View)
        } else {
            ("Text", BarPanel::Text)
        };
        let mut panels = vec![(
            BarPanel::Pages,
            format!(
                "{} › {}",
                language.text("Navigation"),
                language.text("Pages")
            ),
        )];
        panels.extend(
            self.bottom_menu_sections(panel)
                .iter()
                .map(|&(section, name)| {
                    (
                        section,
                        format!("{} › {}", language.text(root), language.text(name)),
                    )
                }),
        );
        if self.supports_scan_panel() {
            panels.push((BarPanel::Scan, language.text("Scan").into()));
        }
        panels
    }

    pub(super) fn bottom_menu_items(&self, panel: BarPanel) -> Vec<Item> {
        if panel == BarPanel::Pages {
            return self.page_actions();
        }
        self.bottom_config_rows(panel)
            .into_iter()
            .map(|row| {
                let link = row
                    .choices
                    .into_iter()
                    .map(|choice| choice.action)
                    .find(|action| matches!(action, Action::Show(_)));
                Item::new(row.label, link.unwrap_or(Action::Heading))
            })
            .collect()
    }

    pub(super) fn open_menu_search_panel(&mut self, panel: BarPanel) {
        self.show(self.tools_screen());
        self.reading_top = panel == BarPanel::Pages;
        self.reading_bottom = true;
        self.set_bottom_panel(Some(panel));
    }

    #[cfg(test)]
    pub(super) fn reading_font_track(&self) -> Rect {
        self.reading_bars().font_meter.expect("font meter").track
    }

    #[cfg(test)]
    pub(super) fn reading_button_in_row(&self, row_label: &str, button_label: &str) -> Rect {
        let bars = self.reading_bars();
        let row = bars
            .row_labels
            .iter()
            .find(|(_, label)| label == row_label)
            .unwrap_or_else(|| panic!("No reading settings row {row_label}"))
            .0;
        bars.buttons
            .iter()
            .find(|button| {
                button.label == button_label
                    && (row.y..row.y + row.h).contains(&(button.rect.y + button.rect.h / 2))
            })
            .unwrap_or_else(|| panic!("No {button_label} choice in {row_label}"))
            .rect
    }

    #[cfg(test)]
    pub(super) fn reading_row_help_rect(&self, label: &str) -> Rect {
        self.reading_bars()
            .row_labels
            .into_iter()
            .find(|(_, entry)| entry == label)
            .expect("reading settings row")
            .0
    }

    #[cfg(test)]
    pub(super) fn reading_information_in_row(&self, label: &str) -> Option<&'static str> {
        let bars = self.reading_bars();
        let (row, _) = bars.row_labels.iter().find(|(_, entry)| entry == label)?;
        bars.row_information
            .into_iter()
            .find(|(rect, _)| rect.y == row.y)
            .map(|(_, information)| information)
    }

    pub(super) fn page_actions(&self) -> Vec<Item> {
        let mut items = vec![
            Item::new("First page", Action::FirstPage),
            Item::new("Last page", Action::LastPage),
            {
                let item = Item::new("Random page", Action::RandomPage);
                match self.random_page_unavailable_detail() {
                    Some(detail) => item.detail(detail),
                    None => item,
                }
            },
            Item::new("Thumbnails", Action::Overview),
            Item::new("Skim", Action::Skim),
            Item::new("Add bookmark", Action::AddBookmark),
        ];
        let has_pinned_page = self
            .open_book_id()
            .and_then(|id| self.library.state(id))
            .is_some_and(|state| state.pinned_position.is_some());
        items.push(Item::new(
            if has_pinned_page {
                "Replace pinned location"
            } else {
                "Pin current location"
            },
            Action::PinCurrentPage,
        ));
        if has_pinned_page {
            items.push(Item::new("Go to pinned location", Action::GoToPinnedPage));
            items.push(Item::new(
                "Remove pinned location",
                Action::RemovePinnedPage,
            ));
        }
        if !self.page_link_items().is_empty() {
            items.push(Item::new("Links", Action::Show(Screen::Links)));
        }
        if !self.back.is_empty() {
            items.push(Item::new("History", Action::Show(Screen::LocationHistory)));
            items.push(Item::new("Previous location", Action::ReturnToLocation));
        }
        if !self.hits.is_empty() || !self.pdf_hits.is_empty() {
            items.push(Item::new("Matches", Action::Show(Screen::Matches)));
        }
        let language = self.controls.interface_language;
        for item in &mut items {
            item.title = language.page_action_title(&item.title).to_owned();
        }
        items
    }

    fn random_page_unavailable_detail(&self) -> Option<&'static str> {
        if let Some(fixed) = &self.fixed {
            return (fixed.reading.count() < 2).then_some("This document has no other page");
        }
        let active = self.active.as_ref()?;
        let flow = active
            .reading
            .custom_flow_map()
            .filter(crate::library::hidden_flows::PageFlows::has_hidden)
            .map(|flows| flows.flow(active.reading.page));
        let count = if let Some(flow) = flow {
            active.reading.whole_book_flow_count(flow)
        } else {
            active
                .reading
                .whole_book_screen_pages()
                .map(|(_, count)| count)
        };
        if let Some(count) = count {
            return (count < 2).then_some(if flow.is_some() {
                "This flow has no other page"
            } else {
                "This document has no other page"
            });
        }
        Some(if active.reading.can_index_document_screen_pages() {
            "Counts pages before jumping"
        } else {
            "Unavailable for this reading layout"
        })
    }

    pub(super) fn draw_reading_tools(&self, canvas: &mut Canvas) {
        let bars = self.reading_bars();
        for (edge_top, regions) in [(true, &bars.top), (false, &bars.bottom)] {
            for rect in regions {
                canvas.fill(*rect, 255);
                let y = if edge_top { rect.bottom() - 2 } else { rect.y };
                canvas.fill(Rect::new(rect.x, y, rect.w, 2), HAIRLINE);
            }
        }
        if let Some(rect) = bars.page_card {
            canvas.card(rect);
        }
        if let Some(meter) = bars.font_meter.as_ref() {
            meter.draw(canvas);
        }
        for rule in bars.rules {
            canvas.fill(rule, HAIRLINE);
        }

        let size = if self.controls.large_toolbar { 34 } else { 28 };
        if let Some(title_rect) = bars.title {
            let title = self
                .active
                .as_ref()
                .map(|book| book.reading.probe.title.as_str())
                .or_else(|| self.fixed.as_ref().map(|book| book.entry.title.as_str()))
                .unwrap_or("Reader");
            let title = self.notice.as_deref().unwrap_or(title);
            let heading = if self.notice.is_some() {
                CAPTION
            } else {
                TextStyle::new(size + 6).bold()
            }
            .break_long_words();
            let lines = canvas
                .text_pages(title_rect, title, heading)
                .len()
                .clamp(1, 2);
            let heading = heading.lines(lines);
            let line = (if self.notice.is_some() { 28 } else { size + 6 }) * 5 / 4 * lines as i32;
            canvas.text(
                Rect::new(
                    title_rect.x,
                    (title_rect.h - line) / 2,
                    title_rect.w,
                    line + 6,
                ),
                title,
                if bars.rtl { heading.right() } else { heading },
            );
        }
        for (rect, label) in bars.row_labels {
            page_controls::draw_label(canvas, rect, &label, bars.rtl, size);
        }
        for (rect, information) in bars.row_information {
            let style = CAPTION.lines(2).ink(85);
            canvas.text(
                Rect::new(rect.x + 12, rect.y + (rect.h - 62) / 2, rect.w - 24, 62),
                information,
                if bars.rtl { style.right() } else { style },
            );
        }
        for (rect, title) in bars.section_labels {
            let style = TextStyle::new(28).bold().ink(65);
            canvas.text(rect, title, if bars.rtl { style.right() } else { style });
        }
        if let Some((rect, title)) = bars.group_header {
            let style = CAPTION.bold();
            canvas.text(rect, &title, if bars.rtl { style.right() } else { style });
        }
        // KOReader draws the default value with a heavier border; Reader frames it.
        for rect in bars.default_marks {
            canvas.panel(rect.inset(4), 20, 2, 255);
        }
        for button in bars.buttons {
            button.draw(canvas, size);
        }
        if let Some(rect) = bars.menu_focus {
            mark_control(canvas, rect);
        }
    }

    pub(super) fn page_paint(&self) -> PagePaint {
        let inverted = self.uses_night_pages();
        let viewport = self.reading_viewport();
        let height = viewport.document_height(self.overlapping_book_page());
        let visible = if matches!(self.screen, Screen::BookTools | Screen::FixedTools) {
            self.reading_bars().visible(height)
        } else {
            0..height
        };
        let header_height = if self.top_header_visible() {
            crate::reading_controls::TopHeader::HEIGHT
        } else {
            0
        };
        let (visible, header_height, find_offset) = self.inline_find_clip(visible, header_height);
        PagePaint {
            find_offset,
            reading_guides: if matches!(
                self.screen,
                Screen::Book
                    | Screen::Fixed
                    | Screen::BookTools
                    | Screen::FixedTools
                    | Screen::ScanColumns
                    | Screen::Footnote
                    | Screen::OnlineLookup
            ) || self.definition_over_book()
            {
                self.guide_lines()
            } else {
                None
            },
            visible,
            passive_cover: self.reading_notification_cover(),
            header_height,
            inverted,
            bookmarked: matches!(self.screen, Screen::Book | Screen::Fixed)
                && self.page_is_bookmarked(),
            corner_icon: matches!(self.screen, Screen::Book | Screen::Fixed)
                .then(|| {
                    use crate::app::corner_icon::CornerIcon;
                    if self
                        .very_long_hold_at()
                        .is_some_and(|at| std::time::Instant::now() >= at)
                    {
                        Some(CornerIcon::VeryLongPress)
                    } else if self.bookmark_flipping_origin.is_some() {
                        Some(CornerIcon::BookmarkFlipping)
                    } else if self.page_flipping_active() {
                        Some(CornerIcon::PageFlipping)
                    } else if self.screen_page_worker.is_running() {
                        Some(CornerIcon::Rendering)
                    } else {
                        None
                    }
                })
                .flatten(),
            dogear_margin: self.active.as_ref().map(|active| {
                let settings = &active.reading.config.settings;
                let top = settings.margin_top.unwrap_or(settings.margin);
                let right = settings
                    .margin_right
                    .or(settings.margin_sides)
                    .unwrap_or(settings.margin);
                top.max(right)
            }),
            highlight_appearance: self.controls.highlight_appearance,
            note_marker: self.controls.note_marker,
            selection_color: (self.controls.selection_uses_highlight_color
                && self.effective_highlight_style()
                    != crate::highlight_style::HighlightStyle::Invert)
                .then(|| self.effective_highlight_color())
                .filter(|color| !color.is_default()),
        }
    }

    pub(super) fn tools_screen(&self) -> Screen {
        if self.fixed.is_some() {
            Screen::FixedTools
        } else {
            Screen::BookTools
        }
    }

    pub(super) fn surface_screen(&self) -> Screen {
        if self.fixed.is_some() {
            Screen::Fixed
        } else {
            Screen::Book
        }
    }

    fn last_bottom_panel(&self) -> BarPanel {
        if self.fixed.is_some() {
            match self.last_fixed_panel {
                BarPanel::Scan if !self.supports_scan_panel() => BarPanel::View,
                BarPanel::ViewLayout if !self.supports_view_layout() => BarPanel::View,
                panel => panel,
            }
        } else if self.last_text_panel == BarPanel::TextSpacing && !self.supports_word_spacing() {
            BarPanel::Text
        } else {
            self.last_text_panel
        }
    }

    pub(super) fn restore_reading_menus(&mut self, id: u64) {
        let menu = self
            .library
            .state(id)
            .map(|state| state.menus)
            .unwrap_or_default();
        self.last_top_group = menu
            .top
            .filter(|group| *group != TopGroup::Settings)
            .unwrap_or(TopGroup::Navigation);
        self.last_text_panel = menu
            .bottom
            .filter(|p| p.tab() == BarPanel::Text)
            .unwrap_or(BarPanel::Text);
        self.last_fixed_panel = menu
            .bottom
            .filter(|p| matches!(p.tab(), BarPanel::View | BarPanel::Scan))
            .unwrap_or(BarPanel::View);
    }

    fn remember_menu(&mut self, update: impl FnOnce(&mut crate::book_menus::BookMenus)) {
        let state = if let Some(fixed) = &self.fixed {
            self.library
                .remember(&fixed.entry, fixed.id, &fixed.entry.title)
        } else if let Some(book) = &self.active {
            self.library
                .remember(&book.entry, book.id, &book.reading.probe.title)
        } else {
            return;
        };
        let before = state.menus;
        update(&mut state.menus);
        if state.menus != before {
            self.mark_book_changed();
        }
    }

    fn remember_group(&mut self, group: TopGroup) {
        self.last_top_group = group;
        self.remember_menu(|menu| menu.top = Some(group));
    }

    fn set_bottom_panel(&mut self, panel: Option<BarPanel>) {
        if self.reading_panel != panel {
            self.page_menu_row = 0;
        }
        self.reading_panel = panel;
        if panel.is_some()
            && self.reading_top
            && self.reading_bottom
            && self.reading_bars().panels_overlap()
        {
            if self.top_group.is_some() {
                self.reading_panel = None;
            } else {
                self.reading_top = false;
            }
        }
        if self.reading_panel == Some(BarPanel::TextRendering) {
            self.prepare_embedded_font_inventory();
        }
    }

    fn remember_bottom_panel(&mut self, panel: BarPanel) {
        match panel.tab() {
            BarPanel::Text => self.last_text_panel = panel,
            BarPanel::View | BarPanel::Scan => self.last_fixed_panel = panel,
            _ => return,
        }
        self.remember_menu(|menu| menu.bottom = Some(panel));
    }

    pub(super) fn open_reading_edge(&mut self, from_top: bool, x: f32) -> Change {
        let width = self.reading_viewport().dimensions().0 as f32;
        self.show(self.tools_screen());
        self.reading_top = from_top;
        self.reading_bottom = !from_top || self.controls.auto_shows_bottom(false);
        if from_top {
            let group = if x < width / 3.0 {
                if self.controls.interface_language.is_rtl() {
                    TopGroup::ALL[TopGroup::ALL.len() - 1]
                } else {
                    TopGroup::ALL[0]
                }
            } else if x > width * 2.0 / 3.0 {
                if self.controls.interface_language.is_rtl() {
                    TopGroup::ALL[0]
                } else {
                    TopGroup::ALL[TopGroup::ALL.len() - 1]
                }
            } else {
                self.last_top_group
            };
            if self.top_group != Some(group) {
                self.top_menu_row = 0;
            }
            self.top_group = Some(group);
            self.remember_group(group);
        }
        if self.reading_bottom && !from_top {
            self.set_bottom_panel(Some(self.last_bottom_panel()));
        }
        Change::Partial
    }

    pub(super) fn menu_activation_items(&self) -> Vec<Item> {
        use ActivationOption::*;
        let controls = self.controls;
        let auto_bottom_detail = if controls.auto_show_bottom_menu.is_none()
            && controls.legacy_both_toolbars == Some(false)
        {
            "Upper-center tap opens both"
        } else {
            "Open the bottom controls with the top menu"
        };
        vec![
            Item::new("With a tap", Action::SetMenuActivation(Tap)),
            Item::new("With a swipe", Action::SetMenuActivation(Swipe)),
            Item::new(
                "Auto-show bottom menu",
                Action::SetMenuActivation(AutoBottom),
            )
            .detail(auto_bottom_detail),
        ]
    }

    pub(super) fn change_menu_activation(&mut self, option: ActivationOption) -> Result<()> {
        let mut controls = self.controls;
        match option {
            ActivationOption::Tap => {
                controls.menu_activation = controls.menu_activation.toggle_tap()
            }
            ActivationOption::Swipe => {
                controls.menu_activation = controls.menu_activation.toggle_swipe()
            }
            ActivationOption::AutoBottom => {
                controls.auto_show_bottom_menu = Some(!option.checked(controls));
                controls.legacy_both_toolbars = None;
            }
        }
        self.activate(Action::SetReadingControls(controls))
    }

    pub(super) fn reveal_reading_tools(&mut self, x: f32, y: f32, screen: Screen) -> bool {
        if !self.controls.menu_activation.allows_tap() {
            return false;
        }
        let viewport = self.reading_viewport();
        let (width, height) = viewport.dimensions();
        let (width, height) = (width as f32, height as f32);
        if !(0.0..width).contains(&x) {
            return false;
        }
        let edge = menu_edge_height(width, height, x);
        // The lower menu strip stops where the status footer takes over.
        if (height - edge..height * 12.0 / 13.0).contains(&y) {
            self.open_reading_edge(false, x);
        } else if (width / 3.0..=width * 2.0 / 3.0).contains(&x)
            && (0.0..viewport.page_height() as f32 * 0.55).contains(&y)
        {
            // The upper-center shortcut keeps Reader's navigation shortcuts visible.
            self.show(screen);
            self.reading_bottom = self.controls.auto_shows_bottom(true);
        } else if (0.0..edge).contains(&y) {
            self.open_reading_edge(true, x);
        } else {
            return false;
        }
        true
    }

    fn apply_overlay_action(&mut self, action: Action) -> Change {
        self.apply_overlay_action_with_feedback(action, None)
    }

    fn apply_overlay_action_with_feedback(
        &mut self,
        action: Action,
        feedback: Option<(Source, String)>,
    ) -> Change {
        let (screen, top, bottom, panel, group, branch, row) = (
            self.screen,
            self.reading_top,
            self.reading_bottom,
            self.reading_panel,
            self.top_group,
            self.top_branch,
            self.top_menu_row,
        );
        match self.activate(action) {
            Ok(()) => {
                if self.screen == self.surface_screen() {
                    self.screen = screen;
                    self.reading_top = top;
                    self.reading_bottom = bottom;
                    self.top_group = group;
                    self.top_branch = branch;
                    self.top_menu_row = row;
                    self.set_bottom_panel(panel);
                    let now = Instant::now();
                    self.update_stats_activity(now);
                    self.sync_auto_turn(now);
                }
                if let Some((source, message)) = feedback {
                    self.notify_reading(source, message);
                }
                self.applied_change()
            }
            Err(error) => self.report(error),
        }
    }

    pub(super) fn reading_tools_input(&mut self, input: Input) -> Change {
        let reading_screen = self.surface_screen();
        match input {
            Input::LongTap(x, y) => {
                let mut bars = self.reading_bars();
                if let Some(action) = self
                    .active
                    .as_ref()
                    .and_then(|book| bars.hold_font_step(x, y, book.reading.config.settings))
                {
                    return self.apply_overlay_action(action);
                }
                if let Some(index) = bars
                    .row_help
                    .iter()
                    .position(|(rect, _)| rect.contains(x, y))
                {
                    return self.apply_overlay_action(bars.row_help.swap_remove(index).1);
                }
                if let Some(index) = bars
                    .option_info
                    .iter()
                    .position(|(rect, _)| rect.contains(x, y))
                {
                    return self.open_option_info(bars.option_info.swap_remove(index).1);
                }
                let value_hold = bars
                    .value_holds
                    .iter()
                    .position(|(rect, _)| rect.contains(x, y));
                match bars.button_at(x, y) {
                    Some(Target::Invoke(Action::ReadAlarm)) => self.read_alarm.stop(),
                    // KOReader's Open previous document asks first on hold.
                    Some(Target::Invoke(Action::OpenPreviousDocument)) => self
                        .apply_overlay_action(Action::RecentHistory(
                            super::recent_history::Command::AskOpenLast(true),
                        )),
                    Some(Target::Invoke(Action::PinCurrentPage))
                        if self
                            .open_book_id()
                            .and_then(|id| self.library.state(id))
                            .is_some_and(|state| state.pinned_position.is_some()) =>
                    {
                        self.request_pinned_location_removal()
                    }
                    Some(Target::Apply(Action::AdjustReadingMargin(edge, delta), _))
                        if delta == -1 || delta == 1 =>
                    {
                        self.apply_overlay_action(Action::AdjustReadingMargin(
                            edge,
                            delta.saturating_mul(5),
                        ))
                    }
                    Some(
                        Target::Apply(Action::SetBaseStylesheet(style), _)
                        | Target::Current(Action::SetBaseStylesheet(style)),
                    ) => self.apply_overlay_action(Action::ConfirmBaseStylesheetDefault(style)),
                    Some(
                        Target::Apply(Action::TopStatusHeader(enabled), _)
                        | Target::Current(Action::TopStatusHeader(enabled)),
                    ) => self.apply_overlay_action(Action::ConfirmTopStatusHeaderDefault(enabled)),
                    Some(
                        Target::Apply(Action::SetReadingOrientation(orientation), _)
                        | Target::Current(Action::SetReadingOrientation(orientation)),
                    ) => self.apply_overlay_action(Action::ConfirmReadingOrientationDefault(
                        orientation,
                    )),
                    _ => match value_hold {
                        Some(index) => {
                            self.open_option_default_prompt(bars.value_holds.swap_remove(index).1)
                        }
                        None => Change::None,
                    },
                }
            }
            Input::Tap(x, y) => {
                let mut bars = self.reading_bars();
                match bars.button_at(x, y) {
                    Some(Target::Dismiss) => {
                        self.show(reading_screen);
                        Change::Partial
                    }
                    Some(Target::Submenu(child)) => {
                        self.menu_search.clear_overlays();
                        self.top_branch = child;
                        self.top_menu_row = 0;
                        self.reading_panel = None;
                        Change::Partial
                    }
                    Some(Target::ParentNavigation) => {
                        self.menu_search.clear_overlays();
                        self.top_group = Some(TopGroup::Navigation);
                        self.top_menu_row = 0;
                        self.reading_panel = None;
                        Change::Partial
                    }
                    Some(Target::Toggle(panel)) => {
                        self.menu_search.clear_overlays();
                        self.top_group = None;
                        self.top_branch = None;
                        self.set_bottom_panel(
                            (self.reading_panel.map(BarPanel::tab) != Some(panel)).then_some(panel),
                        );
                        if let Some(panel) = self.reading_panel {
                            self.remember_bottom_panel(panel);
                        }
                        Change::Partial
                    }
                    Some(Target::TopSection(TopGroup::Settings)) => {
                        self.menu_search.clear_overlays();
                        self.menu_return =
                            self.menu_return_for(&Action::Show(Screen::ReadingControls));
                        self.show(Screen::ReadingControls);
                        Change::Partial
                    }
                    Some(Target::TopSection(group)) => {
                        self.menu_search.clear_overlays();
                        self.reading_panel = None;
                        self.top_menu_row = 0;
                        self.top_group = (self.top_group != Some(group)
                            || self.top_branch.is_some())
                        .then_some(group);
                        self.top_branch = None;
                        self.remember_group(group);
                        Change::Partial
                    }
                    Some(Target::ScrollGroup(rows)) => self.scroll_reading_group(rows),
                    Some(Target::BottomSection(panel)) => {
                        self.set_bottom_panel(Some(panel));
                        self.remember_bottom_panel(panel);
                        Change::Partial
                    }
                    Some(Target::Apply(action, feedback)) => {
                        self.apply_overlay_action_with_feedback(action, feedback)
                    }
                    Some(Target::Current(action @ Action::SetReadingOrientation(_))) => {
                        self.apply_overlay_action(action)
                    }
                    Some(Target::Invoke(action)) => {
                        let origin = self.menu_return_for(&action);
                        let previous = matches!(action, Action::ReturnToLocation);
                        match self.activate(action) {
                            Ok(()) => {
                                if origin.is_some()
                                    && !matches!(
                                        self.screen,
                                        Screen::BookTools
                                            | Screen::FixedTools
                                            | Screen::Book
                                            | Screen::Fixed
                                    )
                                {
                                    self.menu_return = origin;
                                }
                                if previous {
                                    self.notify_reading(
                                        Source::Other,
                                        "Returned to previous location",
                                    );
                                }
                                self.applied_change()
                            }
                            Err(error) => self.report(error),
                        }
                    }
                    Some(Target::Current(_)) => Change::None,
                    None if !bars.contains(x, y) => {
                        let bottom_was_open = self.reading_panel.take().is_some();
                        let top_was_open = self.top_group.take().is_some();
                        self.top_branch = None;
                        if !bottom_was_open && !top_was_open {
                            self.show(reading_screen);
                        }
                        Change::Partial
                    }
                    None => Change::None,
                }
            }
            Input::PageBack => self.reading_tool_page_input(reading_screen, input, -1),
            Input::PageForward => self.reading_tool_page_input(reading_screen, input, 1),
            Input::Swipe { dx, dy, start_y }
                if dy > 48.0
                    && dy > dx.abs()
                    && self
                        .reading_bars()
                        .bottom
                        .iter()
                        .any(|rect| start_y >= rect.y as f32 && start_y < rect.bottom() as f32) =>
            {
                self.show(reading_screen);
                Change::Partial
            }
            Input::Swipe { .. } => {
                self.show(reading_screen);
                match self.input(input) {
                    Change::None => Change::Partial,
                    change => change,
                }
            }
            _ => Change::None,
        }
    }

    /// Test helper: scroll the open top group until `label` is on screen, so a test can reach any row.
    #[cfg(test)]
    pub(super) fn reveal_reading_button(&mut self, label: &str) {
        for _ in 0..64 {
            if self
                .reading_bars()
                .buttons
                .iter()
                .any(|button| button.label == label)
            {
                return;
            }
            if let Some(tab) = self.top_group
                && let Some(item) = self
                    .top_config_items(tab)
                    .into_iter()
                    .find(|item| item.title == label)
            {
                let child = branch(tab, &item.action, &self.controls);
                if child != self.top_branch {
                    let destination = if self.top_branch.is_some() {
                        None
                    } else {
                        child
                    };
                    if let Some(button) = self.reading_bars().buttons.into_iter().find(|button|matches!(button.target, Target::Submenu(target) if target==destination)){
                        let r = button.rect;
                        self.input(Input::Tap((r.x+r.w/2) as f32,(r.y+r.h/2) as f32));
                        continue;
                    }
                }
            }
            let Some(group) = self.reading_bars().group_scroll else {
                return;
            };
            if group.first_row >= group.last_first_row {
                return;
            }
            self.scroll_reading_group(1);
        }
    }

    #[cfg(test)]
    pub(super) fn reading_button_labels(&self) -> Vec<String> {
        self.reading_bars()
            .buttons
            .into_iter()
            .map(|button| button.label)
            .collect()
    }

    #[cfg(test)]
    pub(super) fn reading_button(&self, label: &str) -> Rect {
        self.reading_bars()
            .buttons
            .into_iter()
            .find(|button| button.label == label)
            .unwrap_or_else(|| panic!("Missing reading control {label}"))
            .rect
    }

    #[cfg(test)]
    pub(super) fn screen_row_labels(&self) -> Vec<String> {
        self.bottom_config_rows(BarPanel::TextScreen)
            .into_iter()
            .map(|row| row.label)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::{fs, path::PathBuf};

    struct Scratch(PathBuf);

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn tap(app: &mut Reader, label: &str) -> Change {
        let rect = app.reading_button(label);
        app.input(Input::Tap(
            (rect.x + rect.w / 2) as f32,
            (rect.y + rect.h / 2) as f32,
        ))
    }

    #[test]
    fn done_dismisses_every_reading_sheet_without_leaving_the_page_or_exiting() {
        use crate::app::selection_viewport_tests::{canvas, press};
        use crate::session::ReadingViewport;

        let fixture = crate::app::tests::Fixture::new();
        let comic = fixture.root.join("Harbor.cbz");
        fs::copy(crate::test_fixture("harbor-signals.cbz"), &comic).unwrap();
        let fonts = vec![
            crate::test_fixture("fonts/NotoSans-Regular.ttf"),
            crate::test_fixture("fonts/NotoSans-Bold.ttf"),
        ];
        let mut app = Reader::open(&fixture.root, &fixture.state, fonts).unwrap();
        for path in [&fixture.book, &comic] {
            app.open_path(path).unwrap();
            let surface = app.surface_screen();
            let location = app.current_history_location();
            let mut portrait = canvas(&app, ReadingViewport::PORTRAIT);
            for from_top in [true, false] {
                app.open_reading_edge(from_top, 632.);
                let done = app.reading_button("Done");
                assert!(done.w >= MIN_TARGET && done.h >= MIN_TARGET);
                assert!(
                    !app.reading_button_labels()
                        .iter()
                        .any(|label| label == "Exit")
                );
                press(&app, &mut portrait, done, !from_top);
                assert_eq!(tap(&mut app, "Done"), Change::Partial);
                assert_eq!(app.screen, surface);
                assert_eq!(app.current_history_location(), location);
                assert!(!app.reading_top && !app.reading_bottom);
            }
            app.show(app.tools_screen());
            let bars = app.reading_bars();
            let controls = bars
                .buttons
                .iter()
                .filter(|button| button.rect.y >= bars.bottom[0].y)
                .collect::<Vec<_>>();
            assert!(
                controls
                    .windows(2)
                    .all(|pair| (0..=6).contains(&(pair[1].rect.x - pair[0].rect.right())))
            );
            assert!(
                controls
                    .iter()
                    .all(|button| button.rect.h >= MIN_TARGET && button.rect.w >= MIN_TARGET)
            );
            if path == &comic {
                assert!(
                    controls
                        .iter()
                        .all(|button| button.label != "Highlights" && button.label != "Find")
                );
            }
            assert_eq!(tap(&mut app, "Done"), Change::Partial);
            assert_eq!(app.current_history_location(), location);
        }
    }

    #[test]
    fn font_size_presets_share_one_help_target_and_reach_the_exact_size_picker() {
        let fixture = crate::app::tests::Fixture::new();
        let fonts = vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")];
        let mut app = Reader::open(&fixture.root, &fixture.state, fonts).unwrap();
        app.open_path(&fixture.book).unwrap();
        app.open_reading_edge(false, 632.);
        let sizes = app.reading_row_help_rect("Font size");
        let more = app.reading_button_in_row("Font size", "More");
        let bars = app.reading_bars();
        let meter = bars.font_meter.as_ref().unwrap();
        assert!(sizes.right() <= more.x);
        assert_eq!(sizes.bottom(), meter.track.y);
        assert_eq!(more.bottom(), meter.track.y);
        let last = meter.segment(crate::logical_font::PRESETS.len() - 1);
        assert_eq!(last.right(), meter.track.right());
        assert!(
            !bars
                .row_labels
                .iter()
                .any(|(_, label)| label.starts_with("Size · "))
        );
        assert_eq!(
            bars.option_info
                .iter()
                .filter(|(_, info)| info.english == "Font size")
                .count(),
            1
        );
        assert!(
            bars.value_holds
                .iter()
                .any(|(rect, prompt)| rect.x == last.x
                    && rect.y == last.y
                    && prompt.option == "Font size")
        );
        tap(&mut app, "More");
        assert!(matches!(
            app.screen,
            Screen::NumberingValue(crate::app::NumberField::LogicalFont(_))
        ));
    }

    #[test]
    fn rtl_interface_mirrors_reading_bars_without_changing_action_order() {
        let fixture = crate::app::tests::Fixture::new();
        let fonts = vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")];
        let mut app = Reader::open(&fixture.root, &fixture.state, fonts).unwrap();
        app.open_path(&fixture.book).unwrap();
        app.show(Screen::BookTools);
        app.reading_top = true;
        app.reading_bottom = true;
        app.top_group = Some(TopGroup::Navigation);
        app.reading_panel = Some(BarPanel::Text);

        let ltr = app.reading_bars();
        app.controls.interface_language =
            super::super::interface_language::InterfaceLanguage::Arabic;
        let mut rtl = app.reading_bars();
        let mirror_x = |rect: Rect| ltr.width - rect.right();

        assert_eq!(rtl.width, ltr.width);
        assert_eq!(rtl.buttons.len(), ltr.buttons.len());
        for (left_to_right, right_to_left) in ltr.buttons.iter().zip(&rtl.buttons) {
            assert_eq!(
                right_to_left.rect.x,
                mirror_x(left_to_right.rect),
                "button {} stays bound to its mirrored action",
                right_to_left.label
            );
            assert_eq!(right_to_left.rect.y, left_to_right.rect.y);
            assert_eq!(right_to_left.rect.w, left_to_right.rect.w);
            assert_eq!(right_to_left.rect.h, left_to_right.rect.h);
        }
        assert_eq!(rtl.row_labels.len(), ltr.row_labels.len());
        for ((ltr_rect, ltr_label), (rtl_rect, _)) in ltr.row_labels.iter().zip(&rtl.row_labels) {
            assert_eq!(rtl_rect.x, mirror_x(*ltr_rect), "row {ltr_label}");
            assert_eq!(rtl_rect.y, ltr_rect.y);
            assert_eq!(rtl_rect.w, ltr_rect.w);
        }
        assert_eq!(rtl.row_information.len(), ltr.row_information.len());
        for ((ltr_rect, _), (rtl_rect, _)) in ltr.row_information.iter().zip(&rtl.row_information) {
            assert_eq!(rtl_rect.x, mirror_x(*ltr_rect));
            assert_eq!(rtl_rect.y, ltr_rect.y);
            assert_eq!(rtl_rect.w, ltr_rect.w);
        }
        assert_eq!(
            rtl.group_header.as_ref().map(|(rect, _)| rect.x),
            ltr.group_header.as_ref().map(|(rect, _)| mirror_x(*rect))
        );
        assert_eq!(
            rtl.menu_focus.map(|rect| rect.x),
            ltr.menu_focus.map(mirror_x)
        );

        let navigation = rtl
            .buttons
            .iter()
            .find(|button| matches!(&button.target, Target::TopSection(TopGroup::Navigation)))
            .unwrap()
            .rect;
        assert!(matches!(
            rtl.button_at(
                (navigation.x + navigation.w / 2) as f32,
                (navigation.y + navigation.h / 2) as f32
            ),
            Some(Target::TopSection(TopGroup::Navigation))
        ));
    }

    #[test]
    fn navigation_shortcuts_have_one_home_and_settings_opens_the_sidebar() {
        let fixture = crate::app::tests::Fixture::new();
        let mut app = fixture.app();
        let pdf = fixture.root.join("Harbor chart.pdf");
        fs::write(&pdf, crate::fixed::tests::document()).unwrap();
        for path in [&fixture.book, &pdf] {
            app.open_path(path).unwrap();
            let position = app.current_history_location();
            for bottom in [false, true] {
                app.show(app.tools_screen());
                app.reading_top = true;
                app.reading_bottom = bottom;
                app.top_group = Some(TopGroup::Navigation);
                let bars = app.reading_bars();
                for label in [
                    "Contents",
                    "Bookmarks",
                    if bottom { "Go to" } else { "Go to page" },
                ] {
                    let mut found = bars.buttons.iter().filter(|b| b.label == label);
                    let rect = found
                        .next()
                        .unwrap_or_else(|| panic!("missing {label}"))
                        .rect;
                    assert!(found.next().is_none(), "duplicate {label}");
                    assert_eq!(
                        bars.bottom
                            .iter()
                            .any(|bar| bar.contains(rect.x as f32, rect.y as f32)),
                        bottom
                    );
                }
                assert_eq!(tap(&mut app, "Settings"), Change::Partial);
                assert_eq!(app.screen, Screen::ReadingControls);
                assert_eq!(app.current_history_location(), position);
            }
        }
    }

    #[test]
    fn long_reading_groups_keep_the_page_visible_and_scroll_vertically() {
        let fixture = crate::app::tests::Fixture::new();
        let fonts = vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")];
        let mut app = Reader::open(&fixture.root, &fixture.state, fonts).unwrap();
        app.open_path(&fixture.book).unwrap();
        app.show(Screen::BookTools);
        app.reading_top = true;
        app.reading_bottom = false;
        app.top_group = Some(TopGroup::Appearance);
        app.controls.large_toolbar = true;
        assert_eq!(tap(&mut app, "Text layout"), Change::Partial);
        let page = app.active.as_ref().unwrap().reading.page;
        let bars = app.reading_bars();
        let scroll = bars.group_scroll.expect("long menu scrolls");
        assert!(scroll.last_first_row > 0);
        assert!(bars.group_header.as_ref().unwrap().1.contains("of"));
        assert!(bars.top.last().unwrap().bottom() < app.reading_viewport().dimensions().1 as i32);

        assert_eq!(app.reading_tools_input(Input::PageForward), Change::Partial);
        assert_eq!(app.top_menu_row, 1);
        assert_eq!(app.active.as_ref().unwrap().reading.page, page);
        assert_eq!(app.reading_tools_input(Input::PageBack), Change::Partial);
        assert_eq!(app.top_menu_row, 0);
        assert_eq!(app.active.as_ref().unwrap().reading.page, page);

        let panel = app.reading_bars().group_scroll.unwrap().panel;
        let change = app
            .swipe_display_control(
                Input::Swipe {
                    dx: 0.0,
                    dy: -180.0,
                    start_y: (panel.y + panel.h / 2) as f32,
                },
                (panel.x + panel.w / 2) as f32,
            )
            .expect("vertical swipe scrolls the open menu");
        assert_eq!(change, Change::Partial);
        assert_eq!(app.top_menu_row, 1);
        assert_eq!(app.active.as_ref().unwrap().reading.page, page);
    }

    #[test]
    fn reading_edge_viewport_uses_the_presented_tap_and_swipe_regions() {
        use crate::app::gestures::{Binding, Gesture};
        use crate::app::reading_viewport_stage::draw_test_candidate;
        use crate::app::selection_viewport_tests::{canvas, press};
        use crate::session::ReadingViewport;
        use primitive_app::viewport::{LogicalTurn, ViewportDecision};

        let fixture = crate::app::tests::Fixture::new();
        let pdf = fixture.root.join("Harbor chart.pdf");
        fs::write(&pdf, crate::fixed::tests::document()).unwrap();
        let fonts = vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")];
        let mut app = Reader::open(&fixture.root, &fixture.state, fonts).unwrap();
        let cases = [
            (&fixture.book, Screen::Book, Screen::BookTools, "Text"),
            (&pdf, Screen::Fixed, Screen::FixedTools, "View"),
        ];
        for (index, (path, surface, toolbar, lower_button)) in cases.into_iter().enumerate() {
            app.open_path(path).unwrap();
            app.controls.footer_tap_locked = true;
            // Isolate menu geometry from page turns and document links.
            app.controls.disable_page_taps = true;
            app.controls.tap_links = Some(false);
            let portrait = draw_test_candidate(
                &mut app,
                index as u64 * 3 + 1,
                LogicalTurn::Upright,
                "",
                false,
            );
            app.finish_viewport(portrait, ViewportDecision::Commit);
            // The stock middle-half extension and the upper-center shortcut share the screen.
            for (x, y, opened) in [
                (632.0, 1343.0, false),
                (632.0, 1344.0, true),
                (320.0, 1400.0, true),
                (312.0, 1400.0, false),
                (632.0, 1551.0, false),
                (632.0, 882.0, true),
                (632.0, 884.0, false),
            ] {
                app.input(Input::Tap(x, y));
                assert_eq!(
                    app.screen,
                    if opened { toolbar } else { surface },
                    "{x}, {y}"
                );
                app.show(surface);
            }

            app.gestures.set(Gesture::RightUp, Binding::Ignore).unwrap();
            app.gestures
                .set(Gesture::RightDown, Binding::Ignore)
                .unwrap();
            app.gestures
                .set(Gesture::TapTopRight, Binding::Controls)
                .unwrap();
            for (offset, turn) in [LogicalTurn::Clockwise, LogicalTurn::Counterclockwise]
                .into_iter()
                .enumerate()
            {
                let candidate = draw_test_candidate(
                    &mut app,
                    index as u64 * 3 + 2 + offset as u64,
                    turn,
                    "",
                    false,
                );
                app.finish_viewport(candidate, ViewportDecision::Commit);
                assert_eq!(app.accepted_viewport, Some(candidate));
                let origin = app.current_history_location();
                let mut wide = canvas(&app, ReadingViewport::LANDSCAPE);

                app.input(Input::Tap(840.0, 700.0));
                assert_eq!(app.screen, surface);
                assert_eq!(app.input(Input::Tap(840.0, 1024.0)), Change::Partial);
                assert_eq!(app.screen, toolbar);
                assert!(app.reading_panel.is_some());
                press(&app, &mut wide, app.reading_button(lower_button), false);
                app.show(surface);
                assert_eq!(app.input(Input::Tap(1040.0, 145.0)), Change::Partial);
                assert_eq!(app.screen, toolbar);
                press(&app, &mut wide, app.reading_button("Menu search"), false);
                app.show(surface);

                for (y, dy, from_top) in [(1125.0, -120.0, false), (220.0, 120.0, true)] {
                    let swipe = Input::Swipe {
                        dx: 0.0,
                        dy,
                        start_y: y,
                    };
                    // At x=1200 the old portrait binding consumed these swipes.
                    assert_eq!(app.swipe(swipe, 1200.0), Change::Partial);
                    assert_eq!(app.screen, toolbar);
                    assert_eq!(app.reading_top, from_top);
                    app.show(surface);
                }
                let actual_right = Input::Swipe {
                    dx: 0.0,
                    dy: -120.0,
                    start_y: 650.0,
                };
                assert_eq!(app.swipe(actual_right, 1634.0), Change::None);
                assert_eq!(app.screen, surface);
                assert_eq!(app.input(Input::Tap(1634.0, 75.0)), Change::Partial);
                assert_eq!(app.screen, toolbar);
                assert!(app.reading_top);
                app.show(surface);
                assert_eq!(app.current_history_location(), origin);
            }
        }
    }

    #[test]
    fn compact_and_large_shortcuts_keep_complete_labels_and_the_reading_anchor() {
        let fixture = crate::app::tests::Fixture::new();
        let pdf = fixture.root.join("Harbor chart.pdf");
        fs::write(&pdf, crate::fixed::tests::document()).unwrap();
        let fonts = std::env::var_os("READER_TOOLBAR_REVIEW_FONTS")
            .map(|paths| std::env::split_paths(&paths).collect())
            .unwrap_or_else(|| vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")]);
        let mut app = Reader::open(&fixture.root, &fixture.state, fonts.clone()).unwrap();
        let font_paths: Vec<_> = fonts.iter().map(|p| p.display().to_string()).collect();
        let mut canvas = Canvas::new(WIDTH, HEIGHT, &font_paths).unwrap();
        let mut layouts = Vec::new();
        for (format, file) in [("epub", &fixture.book), ("pdf", &pdf)] {
            app.open_path(file).unwrap();
            let origin = app.current_history_location();
            for large in [false, true] {
                app.controls.large_toolbar = large;
                app.open_reading_edge(false, 500.0);
                assert!(app.reading_bottom && !app.reading_top);
                let bars = app.reading_bars();
                let buttons: Vec<_> = bars
                    .buttons
                    .iter()
                    .filter(|button| button.rect.y >= HEIGHT as i32 - 112)
                    .map(|button| {
                        serde_json::json!({
                            "label":button.label,
                            "x":button.rect.x,
                            "y":button.rect.y,
                            "w":button.rect.w,
                            "h":button.rect.h,
                        })
                    })
                    .collect();
                assert!(buttons.len() >= 6);
                if let Some(directory) = std::env::var_os("READER_TOOLBAR_REVIEW") {
                    for dark in [false, true] {
                        let file = format!(
                            "{format}-{}{}.png",
                            if large { "large" } else { "compact" },
                            if dark { "-dark" } else { "" }
                        );
                        let path = PathBuf::from(&directory).join(&file);
                        let image = primitive_app::frame(&app, &mut canvas, dark);
                        primitive_app::write_png(&path, WIDTH, HEIGHT, &image).unwrap();
                        layouts
                            .push(serde_json::json!({"file":file,"dark":dark,"buttons":buttons}));
                    }
                }
                tap(&mut app, "Bookmarks");
                assert!(matches!(
                    app.screen,
                    Screen::Bookmarks | Screen::FixedBookmarks
                ));
                assert_eq!(app.current_history_location(), origin);
                let back = primitive_ui::back_button(WIDTH as i32);
                app.input(Input::Tap((back.x + 30) as f32, (back.y + 30) as f32));
                app.show(if app.fixed.is_some() {
                    Screen::Fixed
                } else {
                    Screen::Book
                });
            }
        }
        if let Some(directory) = std::env::var_os("READER_TOOLBAR_REVIEW") {
            fs::write(
                PathBuf::from(directory).join("controls.json"),
                serde_json::to_vec_pretty(&layouts).unwrap(),
            )
            .unwrap();
        }
    }

    #[test]
    fn top_header_lower_config_keeps_book_choice_default_and_footer_independent() {
        use crate::app::tests::{Fixture, capture_test_screen};
        use crate::reading_controls::TopHeader;
        use primitive_ui::SheetAction;

        fn choice(app: &Reader, default: bool, requested: bool) -> (f32, f32) {
            let rect = app
                .reading_bars()
                .buttons
                .into_iter()
                .find(|button| match &button.target {
                    Target::Apply(action, _) | Target::Current(action) => match action {
                        Action::TopStatusHeader(enabled) => !default && *enabled == requested,
                        Action::ConfirmTopStatusHeaderDefault(enabled) => {
                            default && *enabled == requested
                        }
                        _ => false,
                    },
                    _ => false,
                })
                .unwrap()
                .rect;
            ((rect.x + rect.w / 2) as f32, (rect.y + rect.h / 2) as f32)
        }

        let fixture = Fixture::new();
        let second = fixture.root.join("Sea Wall.epub");
        let third = fixture.root.join("Two Columns.epub");
        let pdf = fixture.root.join("Harbor chart.pdf");
        fs::write(
            &second,
            include_bytes!("../../tests/fixtures/long-chapter.epub"),
        )
        .unwrap();
        fs::write(
            &third,
            include_bytes!("../../tests/fixtures/many-chapters.epub"),
        )
        .unwrap();
        fs::write(&pdf, crate::fixed::tests::document()).unwrap();
        let fonts = vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")];
        let mut app = Reader::open(&fixture.root, &fixture.state, fonts.clone()).unwrap();
        let system_settings = fixture.root.join("launcher-settings.txt");
        fs::write(&system_settings, "dark_mode=off\n").unwrap();
        app.system_theme = Some(crate::app::SystemTheme::new(system_settings));
        app.open_path(&fixture.book).unwrap();
        app.activate(Action::Jump(crate::epub::Destination {
            path: "EPUB/chapters/dusk.xhtml".into(),
            fragment: Some("door".into()),
        }))
        .unwrap();
        let initial = app.current_history_location();
        let footer_mode = app.controls.status_bar;
        let footer = app.status_caption();
        let font_paths: Vec<_> = fonts
            .iter()
            .map(|font| font.display().to_string())
            .collect();
        let mut canvas = Canvas::new(WIDTH, HEIGHT, &font_paths).unwrap();
        let footer_start = (WIDTH * PAGE_HEIGHT) as usize;
        let old_frame = primitive_app::frame(&app, &mut canvas, false);
        assert!(app.top_header_caption().is_none());
        assert_eq!(
            app.swipe(
                Input::Swipe {
                    dx: 0.0,
                    dy: -120.0,
                    start_y: HEIGHT as f32 - 4.0
                },
                500.0
            ),
            Change::Partial
        );
        assert_eq!(tap(&mut app, "Screen"), Change::Partial);
        assert_eq!(app.reading_panel, Some(BarPanel::TextScreen));
        let (on_x, on_y) = choice(&app, false, true);
        assert_eq!(app.input(Input::Tap(on_x, on_y)), Change::Partial);
        assert_eq!(app.current_history_location(), initial);
        assert_eq!(app.screen, Screen::BookTools);
        assert_eq!(app.reading_panel, Some(BarPanel::TextScreen));
        assert!(app.top_header_caption().is_some());
        assert!(!app.controls.top_header.default_enabled());
        capture_test_screen(
            &app,
            &fonts,
            "READER_TOP_HEADER_BOOK_CONFIG_SCREENSHOT",
            false,
        );

        assert_eq!(app.input(Input::LongTap(on_x, on_y)), Change::Partial);
        assert_eq!(app.top_header_default_prompt, Some(true));
        capture_test_screen(
            &app,
            &fonts,
            "READER_TOP_HEADER_DEFAULT_PROMPT_SCREENSHOT",
            false,
        );
        assert_eq!(app.input(Input::Tap(10.0, 10.0)), Change::Partial);
        assert!(!app.controls.top_header.default_enabled());
        assert!(app.top_header_caption().is_some());
        let (default_x, default_y) = choice(&app, true, true);
        assert_eq!(app.input(Input::Tap(default_x, default_y)), Change::Partial);
        let confirm = Reader::top_header_default_sheet(true).button(SheetAction::Confirm);
        assert_eq!(
            app.input(Input::Tap((confirm.x + 10) as f32, (confirm.y + 10) as f32)),
            Change::Partial
        );
        assert!(app.controls.top_header.default_enabled());
        assert_eq!(app.reading_panel, Some(BarPanel::TextScreen));
        assert_eq!(app.input(Input::Tap(20.0, 400.0)), Change::Partial);
        assert_eq!(app.input(Input::Tap(20.0, 400.0)), Change::Partial);
        assert_eq!(app.screen, Screen::Book);
        assert_eq!(app.current_history_location(), initial);
        capture_test_screen(&app, &fonts, "READER_TOP_HEADER_BOOK_SCREENSHOT", false);
        assert_eq!(app.controls.status_bar, footer_mode);
        assert_eq!(app.status_caption(), footer);
        let frame = primitive_app::frame(&app, &mut canvas, false);
        assert_eq!(
            &frame[footer_start..],
            &old_frame[footer_start..],
            "enabling the header must preserve the whole footer, including Exit"
        );

        let regular_controls = app.controls;
        app.activate(Action::SetReadingControls(
            crate::reading_controls::ReadingControls {
                status_bar: crate::reading_controls::StatusBar::Minimal,
                overlap_footer: true,
                ..regular_controls
            },
        ))
        .unwrap();
        let hidden_frame = primitive_app::frame(&app, &mut canvas, false);
        let exit = crate::session::DONE;
        assert!((exit.y..exit.bottom()).any(|y| {
            let row = y as usize * WIDTH as usize;
            hidden_frame[row + exit.x as usize..row + exit.right() as usize].contains(&0)
        }));
        app.activate(Action::SetReadingControls(regular_controls))
            .unwrap();

        app.open_path(&second).unwrap();
        assert!(app.top_header_caption().is_some());
        app.open_reading_edge(false, 500.0);
        if app.reading_panel != Some(BarPanel::TextScreen) {
            tap(&mut app, "Screen");
        }
        let (off_x, off_y) = choice(&app, false, false);
        assert_eq!(app.input(Input::Tap(off_x, off_y)), Change::Partial);
        assert!(app.top_header_caption().is_none());
        app.save().unwrap();
        let mut app = Reader::open(&fixture.root, &fixture.state, fonts).unwrap();
        app.open_path(&second).unwrap();
        assert!(app.top_header_caption().is_none());
        assert!(app.controls.top_header.default_enabled());
        app.open_path(&fixture.book).unwrap();
        assert!(app.top_header_caption().is_some());
        app.activate(Action::ResetText).unwrap();
        assert_eq!(
            app.active
                .as_ref()
                .unwrap()
                .reading
                .config
                .settings
                .status_header_height,
            TopHeader::HEIGHT
        );
        app.open_path(&third).unwrap();
        assert!(app.top_header_caption().is_some());
        app.open_path(&pdf).unwrap();
        assert!(app.top_header_caption().is_none());
        assert!(
            app.bottom_config_rows(BarPanel::ViewScreen)
                .iter()
                .all(|row| { !row.label.contains("header") && !row.label.contains("new books") })
        );
    }

    #[test]
    fn live_text_spacing_keeps_its_panel_open_and_reopens_with_saved_preferences() {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = Scratch(std::env::temp_dir().join(format!(
            "reader-controls-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed),
        )));
        let documents = root.0.join("documents");
        fs::create_dir_all(&documents).unwrap();
        let book = documents.join("Sea wall survey.xhtml");
        fs::write(
            &book,
            r#"<html xmlns="http://www.w3.org/1999/xhtml"><head><title>Sea wall survey</title></head>
            <body><h1>Sea wall survey</h1>
            <p style="text-align:justify">At low tide, we marked the line where the sandstone met the wall.
            The survey pole followed the curve of the shore. Two narrow channels carried water back to the bay.</p>
            <p style="text-align:justify">The next observation was made beside the western pier.
            A thin layer of salt covered the dry stones, and a pool near the cliff still reflected the sky.</p>
            </body></html>"#,
        ).unwrap();
        let state = root.0.join("reading.json");
        let fonts = vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")];
        let mut app = Reader::open(&documents, &state, fonts.clone()).unwrap();
        app.open_path(&book).unwrap();

        assert_eq!(app.open_reading_edge(false, 500.0), Change::Partial);
        assert!(!app.reading_top && app.reading_bottom);
        assert_eq!(tap(&mut app, "Spacing"), Change::Partial);
        assert_eq!(app.reading_panel, Some(BarPanel::TextSpacing));
        assert_eq!(tap(&mut app, "Small"), Change::Partial);
        assert_eq!(app.screen, Screen::BookTools);
        assert_eq!(app.reading_panel, Some(BarPanel::TextSpacing));
        assert!(!app.reading_top && app.reading_bottom);
        assert_eq!(
            app.active
                .as_ref()
                .unwrap()
                .reading
                .config
                .settings
                .percent_word_spacing,
            Some(crate::WordSpacePercent::SMALL)
        );

        assert_eq!(tap(&mut app, "Some"), Change::Partial);
        assert_eq!(tap(&mut app, "+1%"), Change::Partial);
        assert_eq!(app.reading_panel, Some(BarPanel::TextSpacing));
        crate::app::tests::capture_test_screen(&app, &fonts, "READER_WORD_EXPANSION_SCREEN", false);
        app.open_reading_edge(false, 500.0);
        assert_eq!(app.reading_panel, Some(BarPanel::TextSpacing));
        app.save().unwrap();
        let mut restored = Reader::open(&documents, &state, fonts).unwrap();
        restored.open_path(&book).unwrap();
        assert_eq!(
            restored
                .active
                .as_ref()
                .unwrap()
                .reading
                .config
                .settings
                .word_expansion,
            6
        );
        assert_eq!(
            restored
                .active
                .as_ref()
                .unwrap()
                .reading
                .config
                .settings
                .percent_word_spacing,
            Some(crate::WordSpacePercent::SMALL)
        );
    }
}

#[cfg(test)]
#[path = "cjk_width_tests.rs"]
mod cjk_width_tests;

#[cfg(test)]
#[path = "reflow_margin_tests.rs"]
mod margin_tests;

#[cfg(test)]
#[path = "render_dpi_tests.rs"]
mod render_dpi_tests;

#[cfg(test)]
#[path = "kerning_modes_tests.rs"]
mod kerning_modes_tests;

#[cfg(test)]
#[path = "menu_activation_tests.rs"]
mod menu_activation_tests;
