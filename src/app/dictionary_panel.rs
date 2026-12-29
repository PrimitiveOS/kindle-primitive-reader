//! Result, text position and nested lookup history live for the lifetime of one popup.
use super::selection_popup::{action_ink, icon_action, label_size, row_rule, text_action};
use super::*;
use std::cell::{OnceCell, RefCell};
use std::ops::Range;

mod preset_lookup;
mod result_menus;
use preset_lookup::PresetPicker;
use primitive_ui::BLACK;
#[cfg(test)]
use result_menus::definition_result_row;
use result_menus::{Menu, Menus};
pub(super) mod buttons;
pub(super) mod font_size;
use buttons::{Button, Grid};

// KOReader's dictionary popup uses `Screen:scaleBySize(dict_font_size)`; the
// default 20 is ceil(20 * 1264 / 600) = 43 px on the Oasis, with a 1.3 line.
const FONT_SIZE: i32 = 43;
const LINE: i32 = 56;
const MAX_DEPTH: usize = 8;
// KOReader's dictionary CSS insets quotes and definitions by 1em and gives
// ordered/unordered lists 1.7em inline padding, both of the 43 px text.
const EXAMPLE_INSET: i32 = 43;
const MARKER_GUTTER: i32 = 73;

/// One job belongs to one popup. Dropping the popup cancels its storage work
/// and disconnects its result channel before another selected word can receive it.
pub(super) struct SpellingLookup {
    receiver: std::sync::mpsc::Receiver<io::Result<Vec<dictionary::LookupEntry>>>,
    cancelled: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pub(super) deadline: Instant,
}

impl Drop for SpellingLookup {
    fn drop(&mut self) {
        self.cancelled
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

impl SpellingLookup {
    pub(super) fn start(
        work: impl FnOnce(&std::sync::atomic::AtomicBool) -> io::Result<Vec<dictionary::LookupEntry>>
        + Send
        + 'static,
    ) -> io::Result<Self> {
        let (sender, receiver) = std::sync::mpsc::sync_channel(1);
        let cancelled = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = cancelled.clone();
        std::thread::Builder::new()
            .name("dictionary-spelling".into())
            .spawn(move || {
                let _ = sender.send(work(&flag));
            })?;
        Ok(Self {
            receiver,
            cancelled,
            deadline: Instant::now() + Duration::from_millis(150),
        })
    }
}

#[derive(Default)]
pub(super) struct Navigation {
    // Dictionary history uses a row ordinal; other sources keep their list page.
    origin: Option<(Screen, usize)>,
    origin_editor: Option<Editor>,
    review_word: Option<String>,
    trail: Vec<Previous>,
    view: View,
    online_return: Option<usize>,
    preset_picker: Option<PresetPicker>,
    font_size_draft: Option<i32>,
    button_draft: Option<buttons::Draft>,
    /// KOReader's MovableContainer: where the popup was dragged by its
    /// title, kept for nested lookups until the popup closes.
    popup_origin: Option<(i32, i32)>,
}

impl Navigation {
    pub(super) fn keyboard_active(&self) -> bool {
        self.view.editing || self.view.query_editing.is_some()
    }
}

struct Previous {
    word: String,
    definitions: Vec<dictionary::LookupEntry>,
    index: usize,
    expanded: bool,
    suggestions_pending: bool,
    view: View,
}
#[derive(Default)]
struct View {
    action_page: usize,
    line: usize,
    start_at_end: bool,
    image_preview: Option<usize>,
    image_hitboxes: RefCell<Vec<(usize, Rect)>>,
    layout: OnceCell<Vec<TextLine>>,
    find: Option<Find>,
    editing: bool,
    query_editing: Option<QueryEdit>,
    save_highlight: bool,
    no_sources_for_book: bool,
    preset: Option<Vec<PathBuf>>,
    results: Menus,
}
impl View {
    fn reset_result(&mut self) {
        self.line = 0;
        self.start_at_end = false;
        self.image_preview = None;
        self.image_hitboxes.get_mut().clear();
        self.layout.take();
        self.find = None;
    }

    fn last_line_start(&self, height: i32) -> usize {
        let Some(lines) = self.layout.get() else {
            return 0;
        };
        let mut used: i32 = 0;
        let mut count = 0;
        for line in lines.iter().rev() {
            if count > 0 && used.saturating_add(line.height) > height {
                break;
            }
            used = used.saturating_add(line.height);
            count += 1;
        }
        lines.len().saturating_sub(count)
    }

    fn visible_lines_from(&self, start: usize, height: i32) -> usize {
        let Some(lines) = self.layout.get() else {
            return 1;
        };
        let mut used: i32 = 0;
        let mut count = 0;
        for line in lines.iter().skip(start) {
            if count > 0 && used.saturating_add(line.height) > height {
                break;
            }
            used = used.saturating_add(line.height);
            count += 1;
        }
        count.max(1)
    }

    fn first_line(&self, height: i32) -> usize {
        let last = self.last_line_start(height);
        if self.start_at_end {
            last
        } else {
            self.line.min(last)
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum QueryEdit {
    Word,
    FuzzyRetry,
}

impl QueryEdit {
    fn action(self) -> &'static str {
        match self {
            Self::Word => "Look up",
            Self::FuzzyRetry => "Fuzzy search",
        }
    }
}

enum LookupMode<'a> {
    Configured,
    FuzzyOnce,
    Reference(&'a Path),
    Preset {
        members: Vec<PathBuf>,
        replace_miss: bool,
    },
}

struct Find {
    query: String,
    hits: Vec<Range<usize>>,
    index: usize,
}
struct TextLine {
    range: Range<usize>,
    content_height: i32,
    height: i32,
    top_spacing: i32,
    bottom_spacing: i32,
    padding_top: i32,
    padding_right: i32,
    padding_bottom: i32,
    padding_left: i32,
    font_size: i32,
    css_font_scale: u16,
    bold: bool,
    image: Option<usize>,
    alignment: Option<dictionary::article::Alignment>,
    text_decoration: dictionary::article::TextDecoration,
    inline_decorations: Vec<(Range<usize>, dictionary::article::TextDecoration)>,
    background: Option<u8>,
    inline_backgrounds: Vec<(Range<usize>, u8)>,
    inline_borders: Vec<InlineBorderFragment>,
    color: Option<u8>,
    inline_colors: Vec<(Range<usize>, u8)>,
    inline_weights: Vec<(Range<usize>, bool)>,
    italic: bool,
    inline_italics: Vec<(Range<usize>, bool)>,
    inline_font_scales: Vec<(Range<usize>, u16)>,
    baseline_shift: i32,
    inline_baseline_shifts: Vec<(Range<usize>, i32)>,
    baseline_top: i32,
    baseline_bottom: i32,
    inline_border_top: i32,
    inline_border_bottom: i32,
    block_borders: Vec<[Option<PaintedBorderEdge>; 4]>,
    soft_wrap: bool,
    indent: i32,
    first_indent: i32,
    end_inset: i32,
    rtl: Option<bool>,
    marker: Option<dictionary::article::Marker>,
    marker_image: Option<usize>,
    marker_inside: bool,
    placed: OnceCell<PlacedLine>,
    words: OnceCell<Vec<(Range<usize>, i32, i32)>>,
    links: OnceCell<Vec<(usize, i32, i32)>>,
}

#[derive(Clone, Copy)]
struct PaintedBorderEdge {
    width: i32,
    style: dictionary::article::BorderStyle,
    gray: u8,
}

struct InlineBorderFragment {
    range: Range<usize>,
    edges: [Option<PaintedBorderEdge>; 4],
    padding: [i32; 4],
    start_advance: i32,
    end_advance: i32,
    logical_start: bool,
    logical_end: bool,
}

struct InlineBorderMetrics {
    range: Range<usize>,
    edges: [Option<PaintedBorderEdge>; 4],
    padding: [i32; 4],
    advance: InlineBorderAdvance,
}

#[derive(Clone)]
struct InlineBorderAdvance {
    range: Range<usize>,
    start_width: i32,
    end_width: i32,
}

#[derive(Debug)]
struct PlacedRun {
    range: Range<usize>,
    x: i32,
    width: i32,
    rtl: bool,
}

struct PlacedLine {
    runs: Vec<PlacedRun>,
    justified: bool,
    rtl: Option<bool>,
    font: i32,
    bold: bool,
    inline_weights: Vec<(Range<usize>, bool)>,
    italic: bool,
    inline_italics: Vec<(Range<usize>, bool)>,
    inline_font_scales: Vec<(Range<usize>, u16)>,
    base_font_scale: u16,
    alignment: Option<dictionary::article::Alignment>,
    left_edge_advance: i32,
    right_edge_advance: i32,
}

#[derive(Clone, Copy)]
struct DefinitionTypography(i32);

impl DefinitionTypography {
    fn scale(self, base: i32) -> i32 {
        (base * self.0 + font_size::DEFAULT / 2) / font_size::DEFAULT
    }

    fn line(self) -> i32 {
        self.scale(LINE)
    }

    fn font(self) -> i32 {
        self.scale(FONT_SIZE)
    }

    fn css_scaled(self, scale: u16) -> Self {
        Self((self.0 * i32::from(scale) + 5_000) / 10_000)
    }

    fn line_height(
        self,
        font_scale: u16,
        line_height: Option<dictionary::article::LineHeight>,
    ) -> i32 {
        let sized = self.css_scaled(font_scale);
        match line_height {
            None | Some(dictionary::article::LineHeight::Normal) => sized.line(),
            Some(dictionary::article::LineHeight::Factor(scale)) => {
                (sized.font() * scale as i32 + 5_000) / 10_000
            }
            Some(dictionary::article::LineHeight::Length(scale)) => {
                (self.scale(FONT_SIZE) * scale as i32 + 5_000) / 10_000
            }
        }
        .clamp(1, 1_000)
    }
}

fn text_indent_pixels(
    indent: dictionary::article::TextIndent,
    available_width: i32,
    typography: DefinitionTypography,
) -> i32 {
    let (numerator, denominator) = match indent {
        dictionary::article::TextIndent::Pixels(value) => (value, 100),
        dictionary::article::TextIndent::Em(value) => {
            (typography.font().saturating_mul(value), 100)
        }
        dictionary::article::TextIndent::Percent(value) => {
            (available_width.saturating_mul(value), 10_000)
        }
    };
    let rounded = if numerator < 0 {
        (numerator - denominator / 2) / denominator
    } else {
        (numerator + denominator / 2) / denominator
    };
    rounded.clamp(-available_width / 2, available_width / 2)
}

fn block_spacing_pixels(
    spacing: dictionary::article::BlockSpacing,
    available_width: i32,
    typography: DefinitionTypography,
) -> i32 {
    let rounded_div = |value: i32, divisor: i32| {
        let half = divisor / 2;
        value.saturating_add(if value < 0 { -half } else { half }) / divisor
    };
    let pixels = match spacing {
        dictionary::article::BlockSpacing::Pixels(value) => rounded_div(value, 100),
        dictionary::article::BlockSpacing::Em(value) => {
            rounded_div(typography.font().saturating_mul(value), 100)
        }
        dictionary::article::BlockSpacing::Percent(value) => {
            rounded_div(available_width.saturating_mul(value), 10_000)
        }
    };
    let maximum = typography.line().saturating_mul(4).max(0);
    pixels.clamp(-maximum, maximum)
}

fn painted_border_edges(
    edges: [Option<dictionary::article::BorderEdge>; 4],
    available_width: i32,
    typography: DefinitionTypography,
) -> [Option<PaintedBorderEdge>; 4] {
    edges.map(|edge| {
        edge.and_then(|edge| {
            let width = block_spacing_pixels(edge.width, available_width, typography)
                .max(0)
                .min((available_width / 4).max(1));
            (width > 0).then_some(PaintedBorderEdge {
                width,
                style: edge.style,
                gray: edge.gray.unwrap_or(0),
            })
        })
    })
}

// CSS adjoining vertical margins collapse by sign: positive margins use the
// larger value, negative margins use the more negative value, and mixed signs
// add. Reader keeps block margins on the last/first text rows so pagination
// can account for them.
fn collapse_adjacent_block_margins(rows: &mut [TextLine], next_top: i32) -> i32 {
    let Some(previous) = rows.last_mut() else {
        return next_top;
    };
    let previous_bottom = previous.bottom_spacing;
    let collapsed = if previous_bottom >= 0 && next_top >= 0 {
        previous_bottom.max(next_top)
    } else if previous_bottom <= 0 && next_top <= 0 {
        previous_bottom.min(next_top)
    } else {
        previous_bottom.saturating_add(next_top)
    };
    previous.bottom_spacing = 0;
    previous.height = previous
        .content_height
        .saturating_add(previous.top_spacing)
        .saturating_add(previous.padding_top)
        .saturating_add(previous.padding_bottom)
        .max(1);
    collapsed
}

const DEFINITION_TOP: i32 = 126;
const STANDARD_FOOTER: i32 = 165;

fn definition_metadata_bounds(popup: Rect) -> Rect {
    Rect::new(popup.x + 32, popup.y + 76, popup.w - 84, 44)
}

#[cfg(test)]
fn body(popup: Rect) -> Rect {
    Rect::new(
        popup.x + 32,
        popup.y + DEFINITION_TOP,
        popup.w - 84,
        popup.h - DEFINITION_TOP - STANDARD_FOOTER,
    )
}
pub(super) fn action_row(popup: Rect) -> [Rect; 5] {
    let save = definition_vocabulary(popup);
    std::array::from_fn(|index| {
        Rect::new(save.x + index as i32 * (save.w + 8), save.y, save.w, save.h)
    })
}
// Keep the original article viewport and action grid. A short strip uses
// horizontal icons; narrow custom cells can show a label below the icon.
fn action_button(
    canvas: &mut Canvas,
    rect: Rect,
    label: &str,
    icon: primitive_ui::Icon,
    selected: bool,
    enabled: bool,
) {
    let ink = if enabled {
        action_ink(canvas, rect, selected)
    } else {
        145
    };
    let room = rect.w - 16;
    let side = if rect.h >= 100 { 38 } else { 32 };
    let gap = 8;
    let stacked = rect.h >= 100 && canvas.measure(label, 28) + side + gap > room;
    let show_icon = stacked || canvas.measure(label, 24) + side + gap <= room;
    let reserve = if show_icon && !stacked { side + gap } else { 0 };
    let size = label_size(
        canvas,
        label,
        if rect.h >= 100 { 32 } else { 28 },
        false,
        room - reserve,
    );
    let width = (canvas.measure(label, size) + 3).min(room - reserve);
    let line = size * 5 / 4;
    let mid = rect.y + rect.h / 2;
    let left = rect.x + (rect.w - width - reserve) / 2;
    let top = if stacked {
        mid - (side + line + 4) / 2
    } else {
        mid - side / 2
    };
    if show_icon {
        let x = if stacked {
            rect.x + (rect.w - side) / 2
        } else {
            left
        };
        canvas.icon(Rect::new(x, top, side, side), icon, ink);
    }
    let text_y = if stacked {
        top + side + 4
    } else {
        mid - line / 2
    };
    canvas.text(
        Rect::new(left + reserve, text_y, width, rect.bottom() - text_y),
        label,
        primitive_ui::TextStyle::new(size).center().ink(ink),
    );
}

fn popup_button_label(button: Button) -> &'static str {
    match button {
        Button::Previous => "Previous",
        Button::Next => "Next",
        _ => button.label(),
    }
}

fn draw_action_button(
    canvas: &mut Canvas,
    button: Button,
    rect: Rect,
    label: &str,
    selected: bool,
    enabled: bool,
) {
    let icon = match button {
        Button::SaveWord => bar_icons::BOOKMARK,
        Button::Find => bar_icons::SEARCH,
        Button::SearchBook => bar_icons::BOOK,
        Button::Wikipedia => primitive_ui::Icon {
            stroke: &[
                "M12 3 A9 9 0 1 0 12 21 A9 9 0 1 0 12 3 Z",
                "M4 8 H20 M4 16 H20 M12 3 C6 8 6 16 12 21 C18 16 18 8 12 3",
            ],
            fill: &[],
        },
        Button::FollowLink => bar_icons::LINK,
        Button::ReviewForgot | Button::ReviewGotIt => {
            text_action(canvas, rect, label);
            return;
        }
        Button::Highlight => bar_icons::HIGHLIGHT,
        Button::Translate => bar_icons::LANGUAGE,
        Button::Previous => bar_icons::PREVIOUS_PAGE,
        Button::Next => bar_icons::NEXT_PAGE,
        Button::Close => bar_icons::CLOSE,
        Button::Expand => bar_icons::FIT_FULL,
    };
    action_button(canvas, rect, label, icon, selected, enabled);
}

fn draw_preview_button(canvas: &mut Canvas, button: Button, rect: Rect) {
    draw_action_button(
        canvas,
        button,
        rect,
        popup_button_label(button),
        false,
        true,
    );
}

fn layout(
    canvas: &mut Canvas,
    text: &str,
    width: i32,
    typography: DefinitionTypography,
) -> Vec<TextLine> {
    layout_with_line_height(canvas, text, width, typography, typography.line())
}

fn layout_with_line_height(
    canvas: &mut Canvas,
    text: &str,
    width: i32,
    typography: DefinitionTypography,
    line_height: i32,
) -> Vec<TextLine> {
    layout_with_line_height_weight(canvas, text, width, typography, line_height, false)
}

fn layout_with_line_height_weight(
    canvas: &mut Canvas,
    text: &str,
    width: i32,
    typography: DefinitionTypography,
    line_height: i32,
    bold: bool,
) -> Vec<TextLine> {
    layout_with_line_height_inline_weights(canvas, text, width, typography, line_height, bold, &[])
}

#[cfg(test)]
fn measure_weighted_range(
    canvas: &mut Canvas,
    text: &str,
    range: Range<usize>,
    font: i32,
    base_bold: bool,
    weights: &[(Range<usize>, bool)],
) -> i32 {
    measure_styled_range(canvas, text, range, font, base_bold, false, weights, &[])
}

fn measure_styled_range(
    canvas: &mut Canvas,
    text: &str,
    range: Range<usize>,
    font: i32,
    base_bold: bool,
    base_italic: bool,
    weights: &[(Range<usize>, bool)],
    italics: &[(Range<usize>, bool)],
) -> i32 {
    measure_styled_range_with_font_scales(
        canvas,
        text,
        range,
        font,
        base_bold,
        base_italic,
        weights,
        italics,
        &[],
        10_000,
    )
}

fn scaled_inline_font(font: i32, base_scale: u16, span_scale: u16) -> i32 {
    (font
        .saturating_mul(i32::from(span_scale))
        .saturating_add(i32::from(base_scale) / 2)
        / i32::from(base_scale.max(1)))
    .clamp(1, 2_000)
}

fn baseline_shift_pixels(
    font: i32,
    base_font_scale: u16,
    line_height: i32,
    line_max_font: i32,
    shift: dictionary::article::BaselineShift,
) -> i32 {
    let rounded_div = |value: i64, divisor: i64| {
        value.saturating_add(if value < 0 {
            -(divisor / 2)
        } else {
            divisor / 2
        }) / divisor
    };
    let font_shift = rounded_div(
        i64::from(font).saturating_mul(i64::from(shift.font)),
        10_000,
    );
    let pixel_shift = rounded_div(i64::from(shift.pixels), 100);
    let percent_shift = rounded_div(
        i64::from(line_height).saturating_mul(i64::from(shift.percent)),
        10_000,
    );
    let aligned_shift = shift.alignment.map_or(0, |alignment| {
        let parent_font = scaled_inline_font(font, base_font_scale, shift.parent_font_scale);
        let element_font = scaled_inline_font(font, base_font_scale, shift.element_font_scale);
        let line_max_glyph_height = (line_max_font.saturating_mul(5) + 3) / 4;
        let parent_glyph_height = (parent_font.saturating_mul(5) + 3) / 4;
        let element_glyph_height = (element_font.saturating_mul(5) + 3) / 4;
        let default_offset = line_max_glyph_height.saturating_sub(element_glyph_height);
        let parent_offset = line_max_glyph_height.saturating_sub(parent_glyph_height);
        match alignment {
            // Dictionary text is painted into glyph-height rectangles. These
            // offsets align those rectangles to the line or parent text box
            // after the line has been wrapped at its final font sizes.
            dictionary::article::InlineVerticalAlignment::Top => default_offset,
            dictionary::article::InlineVerticalAlignment::Bottom
            | dictionary::article::InlineVerticalAlignment::TextBottom => 0,
            dictionary::article::InlineVerticalAlignment::TextTop => {
                default_offset.saturating_sub(parent_offset)
            }
            dictionary::article::InlineVerticalAlignment::Middle => rounded_div(
                i64::from(parent_glyph_height.saturating_sub(element_glyph_height)),
                2,
            ) as i32,
        }
    });
    let limit = i64::from(line_height.saturating_mul(4).max(0));
    font_shift
        .saturating_add(pixel_shift)
        .saturating_add(percent_shift)
        .saturating_add(i64::from(aligned_shift))
        .clamp(-limit, limit) as i32
}

fn font_scale_at(index: usize, base_scale: u16, font_scales: &[(Range<usize>, u16)]) -> u16 {
    font_scales
        .iter()
        .find(|(range, _)| range.start <= index && index < range.end)
        .map_or(base_scale, |(_, scale)| *scale)
}

fn measure_styled_range_with_font_scales(
    canvas: &mut Canvas,
    text: &str,
    range: Range<usize>,
    font: i32,
    base_bold: bool,
    base_italic: bool,
    weights: &[(Range<usize>, bool)],
    italics: &[(Range<usize>, bool)],
    font_scales: &[(Range<usize>, u16)],
    base_scale: u16,
) -> i32 {
    if range.is_empty() {
        return 0;
    }
    let mut boundaries = vec![range.start, range.end];
    for (weight_range, _) in weights {
        let start = weight_range.start.max(range.start).min(range.end);
        let end = weight_range.end.max(range.start).min(range.end);
        if start < end {
            boundaries.extend([start, end]);
        }
    }
    for (italic_range, _) in italics {
        let start = italic_range.start.max(range.start).min(range.end);
        let end = italic_range.end.max(range.start).min(range.end);
        if start < end {
            boundaries.extend([start, end]);
        }
    }
    for (font_range, _) in font_scales {
        let start = font_range.start.max(range.start).min(range.end);
        let end = font_range.end.max(range.start).min(range.end);
        if start < end {
            boundaries.extend([start, end]);
        }
    }
    boundaries.sort_unstable();
    boundaries.dedup();
    boundaries
        .windows(2)
        .map(|pair| {
            let start = pair[0];
            let end = pair[1];
            let bold = weights
                .iter()
                .find(|(weight_range, _)| weight_range.start <= start && start < weight_range.end)
                .map_or(base_bold, |(_, bold)| *bold);
            let italic = italics
                .iter()
                .find(|(italic_range, _)| italic_range.start <= start && start < italic_range.end)
                .map_or(base_italic, |(_, italic)| *italic);
            let run_font = scaled_inline_font(
                font,
                base_scale,
                font_scale_at(start, base_scale, font_scales),
            );
            canvas.measure_with_style(&text[start..end], run_font, bold, italic)
        })
        .sum()
}

fn measure_styled_range_with_border_advances(
    canvas: &mut Canvas,
    text: &str,
    range: Range<usize>,
    font: i32,
    base_bold: bool,
    base_italic: bool,
    weights: &[(Range<usize>, bool)],
    italics: &[(Range<usize>, bool)],
    font_scales: &[(Range<usize>, u16)],
    base_scale: u16,
    border_advances: &[InlineBorderAdvance],
) -> i32 {
    let measured = measure_styled_range_with_font_scales(
        canvas,
        text,
        range.clone(),
        font,
        base_bold,
        base_italic,
        weights,
        italics,
        font_scales,
        base_scale,
    );
    measured.saturating_add(
        border_advances
            .iter()
            .map(|advance| {
                let start = (range.start <= advance.range.start && advance.range.start < range.end)
                    .then_some(advance.start_width)
                    .unwrap_or_default();
                let end = (range.start < advance.range.end && advance.range.end <= range.end)
                    .then_some(advance.end_width)
                    .unwrap_or_default();
                start.saturating_add(end)
            })
            .sum(),
    )
}

fn trimmed_end(text: &str, range: Range<usize>) -> usize {
    range.start + text[range.clone()].trim_end().len()
}

fn weighted_line_ranges(
    canvas: &mut Canvas,
    text: &str,
    width: i32,
    line_height: i32,
    font: i32,
    base_bold: bool,
    base_italic: bool,
    weights: &[(Range<usize>, bool)],
    italics: &[(Range<usize>, bool)],
    font_scales: &[(Range<usize>, u16)],
    base_scale: u16,
    border_advances: &[InlineBorderAdvance],
) -> Vec<Range<usize>> {
    let mut style = primitive_ui::TextStyle::new(font).break_long_words();
    if base_bold {
        style = style.bold();
    }
    if base_italic {
        style = style.italic();
    }
    let initial = canvas.text_pages(Rect::new(0, 0, width, line_height), text, style);
    let mut result = Vec::new();
    let mut start = 0;
    while start < text.len() {
        let page_index = initial.partition_point(|range| range.end <= start);
        let Some(original) = initial.get(page_index) else {
            break;
        };
        if start < original.start {
            start = original.start;
        }
        let remaining = &text[start..original.end];
        let mut candidate_end = canvas
            .text_pages(Rect::new(0, 0, width, line_height), remaining, style)
            .first()
            .map_or(original.end, |range| start + range.end)
            .clamp(start, original.end);

        // A smaller inline run can make words from the next base-font row fit
        // beside it. Grow the candidate across those rows while the styled
        // glyph advances still fit, stopping at explicit line breaks.
        if candidate_end == original.end
            && !text[start..candidate_end]
                .chars()
                .any(is_dictionary_line_break)
        {
            let mut next_index = page_index + 1;
            while let Some(next) = initial.get(next_index) {
                if next.start != candidate_end
                    || text[candidate_end..next.end]
                        .chars()
                        .any(is_dictionary_line_break)
                {
                    break;
                }
                let measured = measure_styled_range_with_border_advances(
                    canvas,
                    text,
                    start..trimmed_end(text, start..next.end),
                    font,
                    base_bold,
                    base_italic,
                    weights,
                    italics,
                    font_scales,
                    base_scale,
                    border_advances,
                );
                if measured > width {
                    break;
                }
                candidate_end = next.end;
                next_index += 1;
            }
        }

        if candidate_end <= start {
            let next = text[start..]
                .char_indices()
                .next()
                .map_or(text.len(), |(offset, character)| {
                    start + offset + character.len_utf8()
                });
            result.push(start..next);
            start = next;
            continue;
        }
        let fit_width = measure_styled_range_with_border_advances(
            canvas,
            text,
            start..trimmed_end(text, start..candidate_end),
            font,
            base_bold,
            base_italic,
            weights,
            italics,
            font_scales,
            base_scale,
            border_advances,
        );
        if fit_width <= width {
            result.push(start..candidate_end);
            start = candidate_end;
            continue;
        }

        let mut boundaries = text[start..candidate_end]
            .char_indices()
            .map(|(offset, character)| start + offset + character.len_utf8())
            .collect::<Vec<_>>();
        boundaries.insert(0, start);
        let (mut low, mut high) = (1, boundaries.len());
        while low < high {
            let middle = (low + high) / 2;
            let end = boundaries[middle];
            let measured = measure_styled_range_with_border_advances(
                canvas,
                text,
                start..trimmed_end(text, start..end),
                font,
                base_bold,
                base_italic,
                weights,
                italics,
                font_scales,
                base_scale,
                border_advances,
            );
            if measured <= width {
                low = middle + 1;
            } else {
                high = middle;
            }
        }
        let fit = boundaries[low.saturating_sub(1)].max(start);
        let whitespace_break = text[start..fit]
            .char_indices()
            .filter(|(_, character)| character.is_whitespace())
            .map(|(offset, character)| start + offset + character.len_utf8())
            .last()
            .filter(|end| *end > start);
        let split = whitespace_break.unwrap_or(fit);
        let split = if split > start {
            split
        } else {
            boundaries.get(1).copied().unwrap_or(original.end)
        };
        result.push(start..split);
        start = split;
    }
    result
}

fn is_dictionary_line_break(character: char) -> bool {
    matches!(
        character,
        '\n' | '\r' | '\u{0085}' | '\u{2028}' | '\u{2029}'
    )
}

fn layout_with_line_height_inline_weights(
    canvas: &mut Canvas,
    text: &str,
    width: i32,
    typography: DefinitionTypography,
    line_height: i32,
    bold: bool,
    weights: &[(Range<usize>, bool)],
) -> Vec<TextLine> {
    layout_with_line_height_inline_styles(
        canvas,
        text,
        width,
        typography,
        line_height,
        bold,
        false,
        weights,
        &[],
    )
}

fn layout_with_line_height_inline_styles(
    canvas: &mut Canvas,
    text: &str,
    width: i32,
    typography: DefinitionTypography,
    line_height: i32,
    bold: bool,
    italic: bool,
    weights: &[(Range<usize>, bool)],
    italics: &[(Range<usize>, bool)],
) -> Vec<TextLine> {
    layout_with_line_height_inline_font_scales(
        canvas,
        text,
        width,
        typography,
        line_height,
        bold,
        italic,
        weights,
        italics,
        &[],
        10_000,
        false,
    )
}

fn layout_with_line_height_inline_font_scales(
    canvas: &mut Canvas,
    text: &str,
    width: i32,
    typography: DefinitionTypography,
    line_height: i32,
    bold: bool,
    italic: bool,
    weights: &[(Range<usize>, bool)],
    italics: &[(Range<usize>, bool)],
    font_scales: &[(Range<usize>, u16)],
    base_font_scale: u16,
    expand_normal_line_height: bool,
) -> Vec<TextLine> {
    layout_with_line_height_inline_font_scales_and_borders(
        canvas,
        text,
        width,
        typography,
        line_height,
        bold,
        italic,
        weights,
        italics,
        font_scales,
        base_font_scale,
        expand_normal_line_height,
        &[],
    )
}

fn layout_with_line_height_inline_font_scales_and_borders(
    canvas: &mut Canvas,
    text: &str,
    width: i32,
    typography: DefinitionTypography,
    line_height: i32,
    bold: bool,
    italic: bool,
    weights: &[(Range<usize>, bool)],
    italics: &[(Range<usize>, bool)],
    font_scales: &[(Range<usize>, u16)],
    base_font_scale: u16,
    expand_normal_line_height: bool,
    border_advances: &[InlineBorderAdvance],
) -> Vec<TextLine> {
    let mut style = primitive_ui::TextStyle::new(typography.font()).break_long_words();
    if bold {
        style = style.bold();
    }
    if italic {
        style = style.italic();
    }
    let ranges = if weights.is_empty()
        && italics.is_empty()
        && font_scales.is_empty()
        && border_advances.is_empty()
    {
        canvas.text_pages(Rect::new(0, 0, width, line_height), text, style)
    } else {
        weighted_line_ranges(
            canvas,
            text,
            width,
            line_height,
            typography.font(),
            bold,
            italic,
            weights,
            italics,
            font_scales,
            base_font_scale,
            border_advances,
        )
    };
    ranges
        .into_iter()
        .map(|range| {
            let inline_weights = weights
                .iter()
                .filter_map(|(weight_range, span_bold)| {
                    let start = weight_range.start.max(range.start);
                    let end = weight_range.end.min(range.end);
                    (start < end).then(|| (start - range.start..end - range.start, *span_bold))
                })
                .collect();
            let inline_italics = italics
                .iter()
                .filter_map(|(italic_range, span_italic)| {
                    let start = italic_range.start.max(range.start);
                    let end = italic_range.end.min(range.end);
                    (start < end).then(|| (start - range.start..end - range.start, *span_italic))
                })
                .collect();
            let inline_font_scales = font_scales
                .iter()
                .filter_map(|(font_range, scale)| {
                    let start = font_range.start.max(range.start);
                    let end = font_range.end.min(range.end);
                    (start < end).then(|| (start - range.start..end - range.start, *scale))
                })
                .collect();
            let max_inline_scale = font_scales
                .iter()
                .filter(|(font_range, _)| {
                    font_range.start < range.end && font_range.end > range.start
                })
                .map(|(_, scale)| *scale)
                .max()
                .unwrap_or(base_font_scale)
                .max(base_font_scale);
            let max_font = scaled_inline_font(typography.font(), base_font_scale, max_inline_scale);
            let row_height = if expand_normal_line_height {
                line_height.max((max_font.saturating_mul(5) + 3) / 4)
            } else {
                line_height
            };
            TextLine {
                soft_wrap: range.end < text.len()
                    && !text[range.clone()]
                        .ends_with(['\n', '\r', '\u{0085}', '\u{2028}', '\u{2029}']),
                range,
                content_height: row_height,
                height: row_height,
                top_spacing: 0,
                bottom_spacing: 0,
                padding_top: 0,
                padding_right: 0,
                padding_bottom: 0,
                padding_left: 0,
                font_size: typography.font(),
                css_font_scale: 10_000,
                bold,
                italic,
                image: None,
                alignment: None,
                text_decoration: dictionary::article::TextDecoration::default(),
                inline_decorations: Vec::new(),
                background: None,
                inline_backgrounds: Vec::new(),
                inline_borders: Vec::new(),
                color: None,
                inline_colors: Vec::new(),
                inline_weights,
                inline_italics,
                inline_font_scales,
                baseline_shift: 0,
                inline_baseline_shifts: Vec::new(),
                baseline_top: 0,
                baseline_bottom: 0,
                inline_border_top: 0,
                inline_border_bottom: 0,
                block_borders: Vec::new(),
                indent: 0,
                first_indent: 0,
                end_inset: 0,
                rtl: None,
                marker: None,
                marker_image: None,
                marker_inside: false,
                placed: OnceCell::new(),
                words: OnceCell::new(),
                links: OnceCell::new(),
            }
        })
        .collect()
}

fn article_layout(
    canvas: &mut Canvas,
    result: &dictionary::LookupEntry,
    width: i32,
    typography: DefinitionTypography,
) -> Vec<TextLine> {
    let Some(article) = result.article.as_ref().filter(|article| {
        !article.paragraphs.is_empty()
            || !article.images.is_empty()
            || !article.marker_images.is_empty()
            || !article.text_decorations.is_empty()
            || !article.text_backgrounds.is_empty()
            || !article.text_colors.is_empty()
            || !article.text_weights.is_empty()
            || !article.text_italics.is_empty()
            || !article.text_font_scales.is_empty()
            || !article.text_baseline_shifts.is_empty()
            || !article.block_paddings.is_empty()
            || !article.block_borders.is_empty()
            || !article.inline_borders.is_empty()
    }) else {
        return layout(canvas, &result.text, width, typography);
    };
    let mut prior = 0;
    let mut paragraphs = article.paragraphs.iter().peekable();
    let block_padding_ranges = article
        .block_paddings
        .iter()
        .filter_map(|padding| {
            let first = article.paragraphs.iter().position(|paragraph| {
                paragraph.range.start < padding.range.end
                    && paragraph.range.end > padding.range.start
            })?;
            let last = article.paragraphs.iter().rposition(|paragraph| {
                paragraph.range.start < padding.range.end
                    && paragraph.range.end > padding.range.start
            })?;
            Some((padding, first, last))
        })
        .collect::<Vec<_>>();
    let mut block_border_ranges = article
        .block_borders
        .iter()
        .filter_map(|border| {
            let first = article.paragraphs.iter().position(|paragraph| {
                paragraph.range.start < border.range.end && paragraph.range.end > border.range.start
            })?;
            let last = article.paragraphs.iter().rposition(|paragraph| {
                paragraph.range.start < border.range.end && paragraph.range.end > border.range.start
            })?;
            Some((border, first, last))
        })
        .collect::<Vec<_>>();
    block_border_ranges.sort_by_key(|(border, _, _)| std::cmp::Reverse(border.range.len()));
    let mut article_paragraph_index = 0;
    let mut last_block_scope = None;
    let mut previous_block_margin_boundary = false;
    let mut rows = Vec::new();
    for paragraph in result.text.split_inclusive('\n') {
        let rows_before_paragraph = rows.len();
        let start = prior;
        prior += paragraph.len();
        let paragraph = paragraph.trim_end_matches('\n');
        while let Some(style) = paragraphs.peek().copied() {
            let next_visible_paragraph = paragraphs
                .clone()
                .skip(1)
                .take_while(|next| next.range.start == start)
                .find(|next| next.range.end > start);
            let empty_prefix_before_text = style.range.start == start
                && style.range.is_empty()
                && !style.list_item
                && style.marker.is_none()
                && style.marker_image.is_none()
                && next_visible_paragraph.is_some_and(|next| {
                    next.range.start == start && next.block_scope == style.block_scope
                });
            if empty_prefix_before_text {
                paragraphs.next();
            } else {
                break;
            }
        }
        let style = paragraphs.next_if(|style| style.range.start == start);
        let current_article_paragraph = style.map(|_| {
            let index = article_paragraph_index;
            article_paragraph_index += 1;
            index
        });
        let first_in_block = style.is_some_and(|style| last_block_scope != Some(style.block_scope));
        let last_in_block = style.is_some_and(|style| {
            paragraphs
                .peek()
                .is_none_or(|next| next.block_scope != style.block_scope)
        });
        let line_typography =
            style.map_or(typography, |style| typography.css_scaled(style.font_scale));
        let line_height = style.map_or(typography.line(), |style| {
            typography.line_height(style.font_scale, style.line_height)
        });
        let bold = style.is_some_and(|style| style.bold);
        let italic = style.is_some_and(|style| style.italic);
        let marker_inside = style.is_some_and(|style| {
            (style.marker.is_some() || style.marker_image.is_some())
                && style.marker_position == dictionary::article::ListMarkerPosition::Inside
        });
        let (mut indent, mut end_inset) = style.map_or((0, 0), |style| {
            let nested =
                (i32::from(style.indent) * line_typography.scale(EXAMPLE_INSET)).min(width / 6);
            let has_inside_marker = (style.marker.is_some() || style.marker_image.is_some())
                && style.marker_position == dictionary::article::ListMarkerPosition::Inside;
            let gutter = if style.list_item && !has_inside_marker {
                line_typography.scale(MARKER_GUTTER)
            } else {
                0
            };
            ((nested + gutter).min(width / 3), nested)
        });
        let rtl = style.map(|style| paragraph_rtl(paragraph, style));
        let mut margin_left = style
            .and_then(|style| style.margin_left)
            .map(|margin| block_spacing_pixels(margin, width, line_typography))
            .unwrap_or_default();
        let mut margin_right = style
            .and_then(|style| style.margin_right)
            .map(|margin| block_spacing_pixels(margin, width, line_typography))
            .unwrap_or_default();
        let positive_left = margin_left.max(0);
        let positive_right = margin_right.max(0);
        let positive_total = positive_left.saturating_add(positive_right);
        let margin_total = margin_left.saturating_add(margin_right);
        let available = width
            .saturating_sub(indent)
            .saturating_sub(end_inset)
            .saturating_sub(1)
            .max(0);
        if margin_total > available {
            let negative_total = margin_left.min(0).saturating_add(margin_right.min(0));
            let positive_budget = available
                .saturating_sub(negative_total)
                .max(0)
                .min(positive_total);
            let scaled_left = positive_left.saturating_mul(positive_budget) / positive_total.max(1);
            margin_left = margin_left.min(0).saturating_add(scaled_left);
            margin_right = margin_right
                .min(0)
                .saturating_add(positive_budget.saturating_sub(scaled_left));
        }
        if rtl == Some(true) {
            indent = indent.saturating_add(margin_right);
            end_inset = end_inset.saturating_add(margin_left);
        } else {
            indent = indent.saturating_add(margin_left);
            end_inset = end_inset.saturating_add(margin_right);
        }
        let mut padding_left = 0i32;
        let mut padding_right = 0i32;
        let mut padding_top = 0i32;
        let mut padding_bottom = 0i32;
        let mut paragraph_borders = Vec::new();
        if let Some(current) = current_article_paragraph {
            for (border, first, last) in &block_border_ranges {
                if current < *first || current > *last {
                    continue;
                }
                let edges = border.edges.map(|edge| {
                    edge.map(|edge| PaintedBorderEdge {
                        width: block_spacing_pixels(edge.width, width, line_typography)
                            .max(0)
                            .min((width / 4).max(1)),
                        style: edge.style,
                        gray: edge.gray.unwrap_or(0),
                    })
                });
                paragraph_borders.push((*first, *last, edges));
            }
        }
        if let Some(current) = current_article_paragraph {
            for (padding, first, last) in &block_padding_ranges {
                if current < *first || current > *last {
                    continue;
                }
                padding_left = padding_left.saturating_add(
                    padding
                        .left
                        .map(|value| block_spacing_pixels(value, width, line_typography).max(0))
                        .unwrap_or_default(),
                );
                padding_right = padding_right.saturating_add(
                    padding
                        .right
                        .map(|value| block_spacing_pixels(value, width, line_typography).max(0))
                        .unwrap_or_default(),
                );
                if current == *first {
                    padding_top = padding_top.saturating_add(
                        padding
                            .top
                            .map(|value| block_spacing_pixels(value, width, line_typography).max(0))
                            .unwrap_or_default(),
                    );
                }
                if current == *last {
                    padding_bottom = padding_bottom.saturating_add(
                        padding
                            .bottom
                            .map(|value| block_spacing_pixels(value, width, line_typography).max(0))
                            .unwrap_or_default(),
                    );
                }
            }
            for (first, last, edges) in &paragraph_borders {
                padding_left = padding_left.saturating_add(edges[3].map_or(0, |edge| edge.width));
                padding_right = padding_right.saturating_add(edges[1].map_or(0, |edge| edge.width));
                if current == *first {
                    padding_top = padding_top.saturating_add(edges[0].map_or(0, |edge| edge.width));
                }
                if current == *last {
                    padding_bottom =
                        padding_bottom.saturating_add(edges[2].map_or(0, |edge| edge.width));
                }
            }
        }
        let vertical_padding_limit = line_typography.line().saturating_mul(4).max(0);
        padding_top = padding_top.min(vertical_padding_limit);
        padding_bottom = padding_bottom.min(vertical_padding_limit);
        let padding_total = padding_left.saturating_add(padding_right);
        let padding_budget = width
            .saturating_sub(indent)
            .saturating_sub(end_inset)
            .saturating_sub(1)
            .max(0);
        if padding_total > padding_budget {
            padding_left = padding_left.saturating_mul(padding_budget) / padding_total.max(1);
            padding_right = padding_budget.saturating_sub(padding_left);
        }
        if rtl == Some(true) {
            indent = indent.saturating_add(padding_right);
            end_inset = end_inset.saturating_add(padding_left);
        } else {
            indent = indent.saturating_add(padding_left);
            end_inset = end_inset.saturating_add(padding_right);
        }
        let available_width = (width - indent - end_inset).max(1);
        let mut margin_top = style
            .filter(|_| first_in_block)
            .and_then(|style| style.margin_top)
            .map(|margin| block_spacing_pixels(margin, width, line_typography))
            .unwrap_or_default();
        let margin_bottom = style
            .filter(|_| last_in_block)
            .and_then(|style| style.margin_bottom)
            .map(|margin| block_spacing_pixels(margin, width, line_typography))
            .unwrap_or_default();
        if first_in_block && previous_block_margin_boundary && padding_top == 0 {
            margin_top = collapse_adjacent_block_margins(&mut rows, margin_top);
        }
        let text_indent = style
            .and_then(|style| style.text_indent)
            .map(|value| text_indent_pixels(value, available_width, line_typography))
            .unwrap_or_default();
        let first_indent = text_indent
            + if marker_inside {
                line_typography.scale(MARKER_GUTTER)
            } else {
                0
            };
        let paragraph_end = start + paragraph.len();
        let paragraph_inline_borders = article
            .inline_borders
            .iter()
            .filter(|border| border.range.start < paragraph_end && start < border.range.end)
            .map(|border| {
                let edges = painted_border_edges(border.edges, width, line_typography);
                let margins = border.margins.map(|value| {
                    value
                        .map(|value| block_spacing_pixels(value, width, line_typography))
                        .unwrap_or_default()
                });
                let padding = border.padding.map(|value| {
                    value
                        .map(|value| {
                            block_spacing_pixels(value, width, line_typography)
                                .max(0)
                                .min(line_typography.line().saturating_mul(4).max(0))
                        })
                        .unwrap_or_default()
                });
                let rtl = match border.direction {
                    Some(parley::BaseDirection::Ltr) => false,
                    Some(parley::BaseDirection::Rtl) => true,
                    Some(parley::BaseDirection::Auto) | None => rtl == Some(true),
                };
                let start_edge = if rtl { 1 } else { 3 };
                let end_edge = if rtl { 3 } else { 1 };
                let range = border.range.start.max(start) - start
                    ..border.range.end.min(paragraph_end) - start;
                let advance = InlineBorderAdvance {
                    range: range.clone(),
                    start_width: if border.range.start >= start {
                        edges[start_edge]
                            .map_or(0, |edge| edge.width)
                            .saturating_add(padding[start_edge])
                            .saturating_add(margins[start_edge])
                    } else {
                        0
                    },
                    end_width: if border.range.end <= paragraph_end {
                        edges[end_edge]
                            .map_or(0, |edge| edge.width)
                            .saturating_add(padding[end_edge])
                            .saturating_add(margins[end_edge])
                    } else {
                        0
                    },
                };
                InlineBorderMetrics {
                    range: border.range.clone(),
                    edges,
                    padding,
                    advance,
                }
            })
            .collect::<Vec<_>>();
        let paragraph_border_advances = paragraph_inline_borders
            .iter()
            .map(|metric| metric.advance.clone())
            .collect::<Vec<_>>();
        let first_weight = article
            .text_weights
            .partition_point(|span| span.range.end <= start);
        let paragraph_weights = article
            .text_weights
            .iter()
            .skip(first_weight)
            .take_while(|span| span.range.start < paragraph_end)
            .map(|span| {
                (
                    span.range.start.max(start) - start..span.range.end.min(paragraph_end) - start,
                    span.bold,
                )
            })
            .filter(|(range, _)| range.start < range.end)
            .collect::<Vec<_>>();
        let first_italic = article
            .text_italics
            .partition_point(|span| span.range.end <= start);
        let paragraph_italics = article
            .text_italics
            .iter()
            .skip(first_italic)
            .take_while(|span| span.range.start < paragraph_end)
            .map(|span| {
                (
                    span.range.start.max(start) - start..span.range.end.min(paragraph_end) - start,
                    span.italic,
                )
            })
            .filter(|(range, _)| range.start < range.end)
            .collect::<Vec<_>>();
        let first_font_scale = article
            .text_font_scales
            .partition_point(|span| span.range.end <= start);
        let paragraph_font_scales = article
            .text_font_scales
            .iter()
            .skip(first_font_scale)
            .take_while(|span| span.range.start < paragraph_end)
            .map(|span| {
                (
                    span.range.start.max(start) - start..span.range.end.min(paragraph_end) - start,
                    span.scale,
                )
            })
            .filter(|(range, _)| range.start < range.end)
            .collect::<Vec<_>>();
        let first_baseline_shift = article
            .text_baseline_shifts
            .partition_point(|span| span.range.end <= start);
        let paragraph_baseline_shifts = article
            .text_baseline_shifts
            .iter()
            .skip(first_baseline_shift)
            .take_while(|span| span.range.start < paragraph_end)
            .map(|span| {
                (
                    span.range.start.max(start) - start..span.range.end.min(paragraph_end) - start,
                    span.shift,
                )
            })
            .filter(|(range, _)| range.start < range.end)
            .collect::<Vec<_>>();
        let baseline_shift = style.map_or(dictionary::article::BaselineShift::default(), |style| {
            style.baseline_shift
        });
        let expand_inline_font_height = style.is_none_or(|style| {
            style
                .line_height
                .is_none_or(|height| matches!(height, dictionary::article::LineHeight::Normal))
        });
        let base_font_scale = style.map_or(10_000, |style| style.font_scale);
        let mut paragraph_lines =
            if paragraph.is_empty() && style.is_some_and(|style| style.preserve_whitespace) {
                vec![empty_preformatted_line(0..0, line_typography, line_height)]
            } else if first_indent == 0 || paragraph.is_empty() {
                layout_with_line_height_inline_font_scales_and_borders(
                    canvas,
                    paragraph,
                    available_width,
                    line_typography,
                    line_height,
                    bold,
                    italic,
                    &paragraph_weights,
                    &paragraph_italics,
                    &paragraph_font_scales,
                    base_font_scale,
                    expand_inline_font_height,
                    &paragraph_border_advances,
                )
            } else {
                let first_width = (available_width - first_indent).max(1);
                let mut first_rows = layout_with_line_height_inline_font_scales_and_borders(
                    canvas,
                    paragraph,
                    first_width,
                    line_typography,
                    line_height,
                    bold,
                    italic,
                    &paragraph_weights,
                    &paragraph_italics,
                    &paragraph_font_scales,
                    base_font_scale,
                    expand_inline_font_height,
                    &paragraph_border_advances,
                )
                .into_iter();
                let mut lines = Vec::new();
                if let Some(mut first) = first_rows.next() {
                    let consumed = first.range.end;
                    first.first_indent = first_indent;
                    lines.push(first);
                    if consumed < paragraph.len() {
                        let remaining_weights = paragraph_weights
                            .iter()
                            .filter_map(|(range, bold)| {
                                (range.end > consumed).then_some((
                                    range.start.saturating_sub(consumed)
                                        ..range.end.saturating_sub(consumed),
                                    *bold,
                                ))
                            })
                            .collect::<Vec<_>>();
                        let remaining_italics = paragraph_italics
                            .iter()
                            .filter_map(|(range, italic)| {
                                (range.end > consumed).then_some((
                                    range.start.saturating_sub(consumed)
                                        ..range.end.saturating_sub(consumed),
                                    *italic,
                                ))
                            })
                            .collect::<Vec<_>>();
                        let remaining_font_scales = paragraph_font_scales
                            .iter()
                            .filter_map(|(range, scale)| {
                                (range.end > consumed).then_some((
                                    range.start.saturating_sub(consumed)
                                        ..range.end.saturating_sub(consumed),
                                    *scale,
                                ))
                            })
                            .collect::<Vec<_>>();
                        let remaining_border_advances = paragraph_border_advances
                            .iter()
                            .filter_map(|advance| {
                                (advance.range.end > consumed).then(|| InlineBorderAdvance {
                                    range: advance.range.start.saturating_sub(consumed)
                                        ..advance.range.end.saturating_sub(consumed),
                                    start_width: if advance.range.start >= consumed {
                                        advance.start_width
                                    } else {
                                        0
                                    },
                                    end_width: advance.end_width,
                                })
                            })
                            .collect::<Vec<_>>();
                        lines.extend(
                            layout_with_line_height_inline_font_scales_and_borders(
                                canvas,
                                &paragraph[consumed..],
                                available_width,
                                line_typography,
                                line_height,
                                bold,
                                italic,
                                &remaining_weights,
                                &remaining_italics,
                                &remaining_font_scales,
                                base_font_scale,
                                expand_inline_font_height,
                                &remaining_border_advances,
                            )
                            .into_iter()
                            .map(|mut line| {
                                line.range.start += consumed;
                                line.range.end += consumed;
                                line
                            }),
                        );
                    }
                }
                lines
            };
        for line in &mut paragraph_lines {
            let line_start = line.range.start;
            let line_end = line.range.end;
            let line_max_scale = paragraph_font_scales
                .iter()
                .filter(|(range, _)| range.start < line_end && line_start < range.end)
                .map(|(_, scale)| *scale)
                .fold(base_font_scale, u16::max);
            let line_max_font =
                scaled_inline_font(typography.font(), base_font_scale, line_max_scale);
            let line_baseline_shifts = paragraph_baseline_shifts
                .iter()
                .filter_map(|(range, shift)| {
                    let start = range.start.max(line_start);
                    let end = range.end.min(line_end);
                    (start < end).then(|| {
                        (
                            start - line_start..end - line_start,
                            baseline_shift_pixels(
                                typography.font(),
                                base_font_scale,
                                line.content_height,
                                line_max_font,
                                *shift,
                            ),
                        )
                    })
                })
                .collect();
            line.set_baseline_shifts(
                baseline_shift_pixels(
                    typography.font(),
                    base_font_scale,
                    line.content_height,
                    line_max_font,
                    baseline_shift,
                ),
                line_baseline_shifts,
            );
        }
        let paragraph_line_count = paragraph_lines.len();
        for (index, mut line) in paragraph_lines.drain(..).enumerate() {
            line.range.start += start;
            line.range.end += start;
            for border in paragraph_inline_borders.iter().filter(|border| {
                border.range.start < line.range.end && line.range.start < border.range.end
            }) {
                let border_start = border.range.start.max(line.range.start) - line.range.start;
                let border_end = border.range.end.min(line.range.end) - line.range.start;
                if border_start >= border_end {
                    continue;
                }
                line.inline_borders.push(InlineBorderFragment {
                    range: border_start..border_end,
                    edges: border.edges,
                    padding: border.padding,
                    start_advance: if border.range.start >= line.range.start
                        && border.range.start < line.range.end
                    {
                        border.advance.start_width
                    } else {
                        0
                    },
                    end_advance: if border.range.end > line.range.start
                        && border.range.end <= line.range.end
                    {
                        border.advance.end_width
                    } else {
                        0
                    },
                    logical_start: border.range.start >= line.range.start
                        && border.range.start < line.range.end,
                    logical_end: border.range.end > line.range.start
                        && border.range.end <= line.range.end,
                });
            }
            let (inline_top, inline_bottom) = paragraph_inline_borders
                .iter()
                .filter(|inner| {
                    inner.range.start < line.range.end && line.range.start < inner.range.end
                })
                .map(|inner| {
                    paragraph_inline_borders
                        .iter()
                        .filter(|outer| {
                            outer.range.start <= inner.range.start
                                && inner.range.end <= outer.range.end
                        })
                        .fold((0_i32, 0_i32), |(top, bottom), outer| {
                            (
                                top.saturating_add(
                                    outer.edges[0]
                                        .map_or(0, |edge| edge.width)
                                        .saturating_add(outer.padding[0]),
                                ),
                                bottom.saturating_add(
                                    outer.edges[2]
                                        .map_or(0, |edge| edge.width)
                                        .saturating_add(outer.padding[2]),
                                ),
                            )
                        })
                })
                .fold(
                    (0_i32, 0_i32),
                    |(top, bottom), (inner_top, inner_bottom)| {
                        (top.max(inner_top), bottom.max(inner_bottom))
                    },
                );
            line.inline_border_top = inline_top;
            line.inline_border_bottom = inline_bottom;
            let top_spacing = if index == 0 { margin_top } else { 0 };
            let bottom_spacing = if index + 1 == paragraph_line_count {
                margin_bottom
            } else {
                0
            };
            line.set_block_spacing(
                top_spacing,
                bottom_spacing,
                if index == 0 { padding_top } else { 0 },
                if index + 1 == paragraph_line_count {
                    padding_bottom
                } else {
                    0
                },
            );
            for (first, last, edges) in &paragraph_borders {
                let mut visible = *edges;
                if current_article_paragraph != Some(*first) || index != 0 {
                    visible[0] = None;
                }
                if current_article_paragraph != Some(*last) || index + 1 != paragraph_line_count {
                    visible[2] = None;
                }
                if visible.iter().any(Option::is_some) {
                    line.block_borders.push(visible);
                }
            }
            line.css_font_scale = style.map_or(10_000, |style| style.font_scale);
            line.bold = bold;
            line.italic = italic;
            line.indent = indent;
            line.end_inset = end_inset;
            line.padding_left = padding_left;
            line.padding_right = padding_right;
            line.rtl = rtl;
            line.text_decoration = style
                .map_or(dictionary::article::TextDecoration::default(), |style| {
                    style.text_decoration
                });
            line.background = style.and_then(|style| style.background);
            let first_background = article
                .text_backgrounds
                .partition_point(|span| span.range.end <= line.range.start);
            for span in article
                .text_backgrounds
                .iter()
                .skip(first_background)
                .take_while(|span| span.range.start < line.range.end)
            {
                let start = span.range.start.max(line.range.start) - line.range.start;
                let end = span.range.end.min(line.range.end) - line.range.start;
                if start < end {
                    line.inline_backgrounds.push((start..end, span.gray));
                }
            }
            line.color = style.and_then(|style| style.color);
            let first_decoration = article
                .text_decorations
                .partition_point(|span| span.range.end <= line.range.start);
            for span in article
                .text_decorations
                .iter()
                .skip(first_decoration)
                .take_while(|span| span.range.start < line.range.end)
            {
                let start = span.range.start.max(line.range.start) - line.range.start;
                let end = span.range.end.min(line.range.end) - line.range.start;
                if start < end {
                    line.inline_decorations.push((start..end, span.decoration));
                }
            }
            let first_color = article
                .text_colors
                .partition_point(|span| span.range.end <= line.range.start);
            for span in article
                .text_colors
                .iter()
                .skip(first_color)
                .take_while(|span| span.range.start < line.range.end)
            {
                let start = span.range.start.max(line.range.start) - line.range.start;
                let end = span.range.end.min(line.range.end) - line.range.start;
                if start < end {
                    line.inline_colors.push((start..end, span.ink));
                }
            }
            let paragraph_alignment = style.and_then(|style| style.alignment);
            let alignment =
                if index + 1 == paragraph_line_count {
                    match style.and_then(|style| style.alignment_last) {
                        Some(dictionary::article::TextAlignLast::Alignment(alignment)) => {
                            Some(alignment)
                        }
                        Some(dictionary::article::TextAlignLast::AlignmentIfNotFirst(
                            alignment,
                        )) if index > 0 => Some(alignment),
                        Some(dictionary::article::TextAlignLast::AlignmentIfNotFirst(_)) => {
                            paragraph_alignment
                        }
                        Some(dictionary::article::TextAlignLast::Inherit)
                        | Some(dictionary::article::TextAlignLast::Auto)
                        | None => paragraph_alignment.map(|alignment| {
                            if alignment == dictionary::article::Alignment::Justify {
                                dictionary::article::Alignment::Start
                            } else {
                                alignment
                            }
                        }),
                    }
                } else {
                    paragraph_alignment
                };
            line.alignment = alignment.map(|alignment| match (alignment, rtl == Some(true)) {
                (dictionary::article::Alignment::Start, false)
                | (dictionary::article::Alignment::End, true) => {
                    dictionary::article::Alignment::Left
                }
                (dictionary::article::Alignment::Start, true)
                | (dictionary::article::Alignment::End, false) => {
                    dictionary::article::Alignment::Right
                }
                (alignment, _) => alignment,
            });
            if index == 0 {
                line.marker = style.and_then(|style| style.marker);
                line.marker_image = style.and_then(|style| style.marker_image);
                line.marker_inside = marker_inside;
            }
            rows.push(line);
        }
        last_block_scope = style.map(|style| style.block_scope);
        previous_block_margin_boundary = style.is_some()
            && last_in_block
            && rows.len() > rows_before_paragraph
            && padding_bottom == 0;
    }
    let mut image_rows = article
        .images
        .iter()
        .enumerate()
        .filter(|(_, image)| image.bitmap.is_some())
        .peekable();
    let mut combined = Vec::with_capacity(rows.len() + article.images.len());
    for line in rows {
        while image_rows
            .peek()
            .is_some_and(|(_, image)| image.offset <= line.range.start)
        {
            let (index, image) = image_rows.next().unwrap();
            combined.push(image_text_line(
                image.offset,
                index,
                typography,
                image.background,
            ));
        }
        let end = line.range.end;
        combined.push(line);
        while image_rows
            .peek()
            .is_some_and(|(_, image)| image.offset <= end)
        {
            let (index, image) = image_rows.next().unwrap();
            combined.push(image_text_line(
                image.offset,
                index,
                typography,
                image.background,
            ));
        }
    }
    for (index, image) in image_rows {
        combined.push(image_text_line(
            image.offset,
            index,
            typography,
            image.background,
        ));
    }
    combined
}

fn image_text_line(
    offset: usize,
    image: usize,
    typography: DefinitionTypography,
    background: Option<u8>,
) -> TextLine {
    TextLine {
        range: offset..offset,
        content_height: typography.line(),
        height: typography.line(),
        top_spacing: 0,
        bottom_spacing: 0,
        padding_top: 0,
        padding_right: 0,
        padding_bottom: 0,
        padding_left: 0,
        font_size: typography.font(),
        css_font_scale: 10_000,
        bold: false,
        image: Some(image),
        alignment: None,
        text_decoration: dictionary::article::TextDecoration::default(),
        inline_decorations: Vec::new(),
        background,
        inline_backgrounds: Vec::new(),
        inline_borders: Vec::new(),
        color: None,
        inline_colors: Vec::new(),
        inline_weights: Vec::new(),
        italic: false,
        inline_italics: Vec::new(),
        inline_font_scales: Vec::new(),
        baseline_shift: 0,
        inline_baseline_shifts: Vec::new(),
        baseline_top: 0,
        baseline_bottom: 0,
        inline_border_top: 0,
        inline_border_bottom: 0,
        block_borders: Vec::new(),
        soft_wrap: false,
        indent: 0,
        first_indent: 0,
        end_inset: 0,
        rtl: None,
        marker: None,
        marker_image: None,
        marker_inside: false,
        placed: OnceCell::new(),
        words: OnceCell::new(),
        links: OnceCell::new(),
    }
}

fn empty_preformatted_line(
    range: Range<usize>,
    typography: DefinitionTypography,
    line_height: i32,
) -> TextLine {
    TextLine {
        range,
        content_height: line_height,
        height: line_height,
        top_spacing: 0,
        bottom_spacing: 0,
        padding_top: 0,
        padding_right: 0,
        padding_bottom: 0,
        padding_left: 0,
        font_size: typography.font(),
        css_font_scale: 10_000,
        bold: false,
        image: None,
        alignment: None,
        text_decoration: dictionary::article::TextDecoration::default(),
        inline_decorations: Vec::new(),
        background: None,
        inline_backgrounds: Vec::new(),
        inline_borders: Vec::new(),
        color: None,
        inline_colors: Vec::new(),
        inline_weights: Vec::new(),
        italic: false,
        inline_italics: Vec::new(),
        inline_font_scales: Vec::new(),
        baseline_shift: 0,
        inline_baseline_shifts: Vec::new(),
        baseline_top: 0,
        baseline_bottom: 0,
        inline_border_top: 0,
        inline_border_bottom: 0,
        block_borders: Vec::new(),
        soft_wrap: false,
        indent: 0,
        first_indent: 0,
        end_inset: 0,
        rtl: None,
        marker: None,
        marker_image: None,
        marker_inside: false,
        placed: OnceCell::new(),
        words: OnceCell::new(),
        links: OnceCell::new(),
    }
}

fn paragraph_rtl(text: &str, style: &dictionary::article::Paragraph) -> bool {
    use unicode_bidi::BidiClass::{AL, L, R};

    match style.direction {
        Some(parley::BaseDirection::Ltr) => return false,
        Some(parley::BaseDirection::Rtl) => return true,
        _ => {}
    }
    if let Some(direction) = text
        .chars()
        .map(unicode_bidi::bidi_class)
        .find(|class| matches!(class, L | R | AL))
    {
        return direction != L;
    }
    // When there is no strong character, use the declared language's script
    // to position a line of numbers or symbols. Explicit dir="auto" still
    // uses Unicode's default direction for neutral text.
    style.direction.is_none()
        && style
            .language
            .is_some_and(|language| match language.script() {
                Some(script) => {
                    matches!(script, "Arab" | "Hebr" | "Thaa" | "Syrc" | "Nkoo" | "Adlm")
                }
                None => matches!(
                    language.language(),
                    "ar" | "ara"
                        | "fa"
                        | "fas"
                        | "he"
                        | "heb"
                        | "ur"
                        | "urd"
                        | "ps"
                        | "pus"
                        | "yi"
                        | "yid"
                        | "dv"
                        | "div"
                        | "sd"
                        | "snd"
                        | "ug"
                        | "uig"
                ),
            })
}

impl TextLine {
    fn set_baseline_shifts(&mut self, baseline_shift: i32, inline: Vec<(Range<usize>, i32)>) {
        self.baseline_shift = baseline_shift;
        self.inline_baseline_shifts = inline;
        let mut boundaries = vec![0, self.range.len()];
        for (range, _) in &self.inline_baseline_shifts {
            boundaries.extend([range.start, range.end]);
        }
        boundaries.sort_unstable();
        boundaries.dedup();
        let mut top = 0;
        let mut bottom = 0;
        for start in boundaries
            .windows(2)
            .filter_map(|pair| pair.first().copied())
        {
            let shift = self
                .inline_baseline_shifts
                .iter()
                .find(|(range, _)| range.start <= start && start < range.end)
                .map_or(baseline_shift, |(_, shift)| *shift);
            top = top.max(shift.max(0));
            bottom = bottom.max(shift.saturating_neg().max(0));
        }
        self.baseline_top = top;
        self.baseline_bottom = bottom;
        let extra = top.saturating_add(bottom);
        self.content_height = self.content_height.saturating_add(extra);
        self.height = self.height.saturating_add(extra);
    }

    fn set_block_spacing(&mut self, top: i32, bottom: i32, padding_top: i32, padding_bottom: i32) {
        self.top_spacing = top;
        self.bottom_spacing = bottom;
        self.padding_top = padding_top;
        self.padding_bottom = padding_bottom;
        self.height = self
            .content_height
            .saturating_add(self.inline_border_top)
            .saturating_add(self.inline_border_bottom)
            .saturating_add(top)
            .saturating_add(bottom)
            .saturating_add(padding_top)
            .saturating_add(padding_bottom)
            .max(1);
    }

    fn bounds(&self, row: Rect) -> Rect {
        let rtl = self.rtl == Some(true);
        let x = row.x + if rtl { self.end_inset } else { self.indent };
        let x = x + if rtl { 0 } else { self.first_indent };
        Rect::new(
            x,
            row.y + self.top_spacing + self.padding_top + self.inline_border_top,
            row.w - self.indent - self.end_inset - self.first_indent,
            self.content_height.max(1),
        )
    }

    fn background_bounds(&self, row: Rect) -> Rect {
        let rtl = self.rtl == Some(true);
        let x = row.x
            + if rtl {
                self.end_inset.saturating_sub(self.padding_left)
            } else {
                self.indent.saturating_sub(self.padding_left)
            };
        let width = row
            .w
            .saturating_sub(self.indent)
            .saturating_sub(self.end_inset)
            .saturating_add(self.padding_left)
            .saturating_add(self.padding_right);
        Rect::new(
            x,
            row.y + self.top_spacing,
            width,
            self.padding_top
                .saturating_add(self.content_height)
                .saturating_add(self.padding_bottom)
                .saturating_add(self.inline_border_top)
                .saturating_add(self.inline_border_bottom)
                .max(1),
        )
    }

    fn draw_block_borders(&self, canvas: &mut Canvas, row: Rect) {
        let bounds = self.background_bounds(row);
        if bounds.w <= 0 || bounds.h <= 0 {
            return;
        }
        // The article layout stores containing borders first. Inset each
        // successive border so nested CSS boxes remain visible on e-ink.
        let mut inset = [0i32; 4];
        for edges in &self.block_borders {
            let box_rect = Rect::new(
                bounds.x.saturating_add(inset[3]),
                bounds.y.saturating_add(inset[0]),
                bounds.w.saturating_sub(inset[1]).saturating_sub(inset[3]),
                bounds.h.saturating_sub(inset[0]).saturating_sub(inset[2]),
            );
            if box_rect.w <= 0 || box_rect.h <= 0 {
                break;
            }
            for (side, edge) in edges.iter().enumerate() {
                let Some(edge) = edge else { continue };
                let thickness = edge.width.max(1);
                let side_rect = match side {
                    0 => Rect::new(
                        box_rect.x,
                        box_rect.y,
                        box_rect.w,
                        thickness.min(box_rect.h),
                    ),
                    1 => Rect::new(
                        box_rect.right().saturating_sub(thickness.min(box_rect.w)),
                        box_rect.y,
                        thickness.min(box_rect.w),
                        box_rect.h,
                    ),
                    2 => Rect::new(
                        box_rect.x,
                        box_rect.bottom().saturating_sub(thickness.min(box_rect.h)),
                        box_rect.w,
                        thickness.min(box_rect.h),
                    ),
                    _ => Rect::new(
                        box_rect.x,
                        box_rect.y,
                        thickness.min(box_rect.w),
                        box_rect.h,
                    ),
                };
                draw_border_pattern(canvas, side_rect, *edge);
                inset[side] = inset[side].saturating_add(thickness);
            }
        }
    }

    fn draw_inline_borders(
        &self,
        canvas: &mut Canvas,
        row: Rect,
        content: &str,
        placement: &PlacedLine,
    ) {
        for fragment in &self.inline_borders {
            let boxes = placement.range_boxes_with_direction(
                canvas,
                content,
                self.range.start,
                std::slice::from_ref(&fragment.range),
            );
            let mut left = row.w;
            let mut right = 0;
            for (_, box_left, box_right, _) in &boxes {
                left = left.min((*box_left).max(0).min(row.w));
                right = right.max((*box_right).max(0).min(row.w));
            }
            if boxes.is_empty() || left >= right {
                continue;
            }
            let start_offset = self.range.start + fragment.range.start;
            let end_offset = self.range.start + fragment.range.end;
            let start_rtl = fragment
                .logical_start
                .then(|| {
                    boxes
                        .iter()
                        .find(|(range, _, _, _)| range.start == start_offset)
                        .map(|(_, _, _, rtl)| *rtl)
                })
                .flatten();
            let end_rtl = fragment
                .logical_end
                .then(|| {
                    boxes
                        .iter()
                        .find(|(range, _, _, _)| range.end == end_offset)
                        .map(|(_, _, _, rtl)| *rtl)
                })
                .flatten();
            let border_top = fragment.edges[0].map_or(0, |edge| edge.width);
            let border_bottom = fragment.edges[2].map_or(0, |edge| edge.width);
            let top_extent = border_top.saturating_add(fragment.padding[0]);
            let bottom_extent = border_bottom.saturating_add(fragment.padding[2]);
            let left_extent = if start_rtl == Some(false) || end_rtl == Some(true) {
                fragment.padding[3].saturating_add(fragment.edges[3].map_or(0, |edge| edge.width))
            } else {
                0
            };
            let right_extent = if start_rtl == Some(true) || end_rtl == Some(false) {
                fragment.padding[1].saturating_add(fragment.edges[1].map_or(0, |edge| edge.width))
            } else {
                0
            };
            let bounds = Rect::new(
                row.x.saturating_add(left).saturating_sub(left_extent),
                row.y.saturating_sub(top_extent),
                right
                    .saturating_sub(left)
                    .saturating_add(left_extent)
                    .saturating_add(right_extent),
                row.h
                    .saturating_add(top_extent)
                    .saturating_add(bottom_extent),
            );
            for (side, edge) in fragment.edges.iter().copied().enumerate() {
                let Some(edge) = edge else { continue };
                let thickness = edge.width.max(1);
                let side = match side {
                    0 => Some(Rect::new(
                        bounds.x,
                        bounds.y,
                        bounds.w,
                        thickness.min(bounds.h),
                    )),
                    1 if start_rtl == Some(true) || end_rtl == Some(false) => Some(Rect::new(
                        bounds.right().saturating_sub(thickness.min(bounds.w)),
                        bounds.y,
                        thickness.min(bounds.w),
                        bounds.h,
                    )),
                    2 => Some(Rect::new(
                        bounds.x,
                        bounds.bottom().saturating_sub(thickness.min(bounds.h)),
                        bounds.w,
                        thickness.min(bounds.h),
                    )),
                    3 if start_rtl == Some(false) || end_rtl == Some(true) => Some(Rect::new(
                        bounds.x,
                        bounds.y,
                        thickness.min(bounds.w),
                        bounds.h,
                    )),
                    _ => None,
                };
                if let Some(side) = side {
                    draw_border_pattern(canvas, side, edge);
                }
            }
        }
    }

    fn draw_marker(
        &self,
        canvas: &mut Canvas,
        rect: Rect,
        typography: DefinitionTypography,
        marker_image: Option<&image::GrayImage>,
    ) {
        let spacing = typography.scale(14);
        let marker_gutter = if self.marker_inside {
            typography.scale(MARKER_GUTTER)
        } else {
            self.indent.min(typography.scale(MARKER_GUTTER))
        };
        let width = marker_gutter - spacing;
        let image_x = if self.rtl == Some(true) {
            rect.right() + spacing
        } else {
            rect.x - spacing - width
        };
        if let Some(marker_image) = marker_image {
            draw_dictionary_image(
                canvas,
                Rect::new(image_x, rect.y, width, typography.line()),
                marker_image,
            );
            return;
        }
        let Some(marker) = self.marker else {
            return;
        };
        let text = marker_label(marker);
        // The marker is set in its item's font, on the text's baseline; a
        // label too wide for the gutter shrinks and keeps that baseline.
        let full = self.font_size.max(1);
        let font = marker_font_size(canvas, &text, width, full);
        let (x, style) = if self.rtl == Some(true) {
            (rect.right() + spacing, primitive_ui::TextStyle::new(font))
        } else {
            (
                rect.x - spacing - width,
                primitive_ui::TextStyle::new(font).right(),
            )
        };
        canvas.text(
            Rect::new(x, rect.y + (full - font) * 4 / 5, width, typography.line()),
            &text,
            style,
        );
    }
}

fn draw_border_pattern(canvas: &mut Canvas, rect: Rect, edge: PaintedBorderEdge) {
    if rect.w <= 0 || rect.h <= 0 {
        return;
    }
    let horizontal = rect.w >= rect.h;
    let (length, thickness) = if horizontal {
        (rect.w, rect.h)
    } else {
        (rect.h, rect.w)
    };
    match edge.style {
        dictionary::article::BorderStyle::Solid => canvas.fill(rect, edge.gray),
        dictionary::article::BorderStyle::Double if thickness >= 2 => {
            let stripe = (thickness / 3).max(1);
            if horizontal {
                canvas.fill(Rect::new(rect.x, rect.y, rect.w, stripe), edge.gray);
                canvas.fill(
                    Rect::new(rect.x, rect.bottom() - stripe, rect.w, stripe),
                    edge.gray,
                );
            } else {
                canvas.fill(Rect::new(rect.x, rect.y, stripe, rect.h), edge.gray);
                canvas.fill(
                    Rect::new(rect.right() - stripe, rect.y, stripe, rect.h),
                    edge.gray,
                );
            }
        }
        dictionary::article::BorderStyle::Double => canvas.fill(rect, edge.gray),
        style @ (dictionary::article::BorderStyle::Groove
        | dictionary::article::BorderStyle::Ridge
        | dictionary::article::BorderStyle::Inset
        | dictionary::article::BorderStyle::Outset)
            if thickness >= 2 =>
        {
            let raised = matches!(
                style,
                dictionary::article::BorderStyle::Ridge | dictionary::article::BorderStyle::Outset
            );
            let light = edge.gray.saturating_add(72);
            let dark = edge.gray.saturating_sub(72);
            let leading = if raised { light } else { dark };
            let trailing = if raised { dark } else { light };
            let first = (thickness / 2).max(1);
            if horizontal {
                canvas.fill(Rect::new(rect.x, rect.y, rect.w, first), leading);
                canvas.fill(
                    Rect::new(rect.x, rect.y + first, rect.w, rect.h - first),
                    trailing,
                );
            } else {
                canvas.fill(Rect::new(rect.x, rect.y, first, rect.h), leading);
                canvas.fill(
                    Rect::new(rect.x + first, rect.y, rect.w - first, rect.h),
                    trailing,
                );
            }
        }
        dictionary::article::BorderStyle::Groove
        | dictionary::article::BorderStyle::Ridge
        | dictionary::article::BorderStyle::Inset
        | dictionary::article::BorderStyle::Outset => canvas.fill(rect, edge.gray),
        style @ (dictionary::article::BorderStyle::Dotted
        | dictionary::article::BorderStyle::Dashed) => {
            let dash = if style == dictionary::article::BorderStyle::Dotted {
                1
            } else {
                thickness.saturating_mul(3).max(3)
            };
            let gap = thickness.saturating_mul(2).max(2);
            let mut offset = 0;
            while offset < length {
                let segment = dash.min(length - offset);
                let part = if horizontal {
                    Rect::new(rect.x + offset, rect.y, segment, rect.h)
                } else {
                    Rect::new(rect.x, rect.y + offset, rect.w, segment)
                };
                canvas.fill(part, edge.gray);
                offset = offset.saturating_add(dash).saturating_add(gap);
            }
        }
    }
}

fn marker_label(marker: dictionary::article::Marker) -> String {
    use dictionary::article::Marker;

    match marker {
        Marker::Number(number) => format!("{number}."),
        Marker::DecimalLeadingZero(number) => format!("{number:02}."),
        Marker::LowerAlpha(number) => format!("{}.", alphabetic_marker(number, false)),
        Marker::UpperAlpha(number) => format!("{}.", alphabetic_marker(number, true)),
        Marker::LowerRoman(number) => format!("{}.", roman_marker(number, false)),
        Marker::UpperRoman(number) => format!("{}.", roman_marker(number, true)),
        Marker::LowerGreek(number) => greek_marker(number),
        Marker::Armenian(number) => armenian_marker(number),
        Marker::Georgian(number) => georgian_marker(number),
        Marker::Bullet => "•".to_owned(),
        Marker::Circle => "◦".to_owned(),
        Marker::Square => "▪".to_owned(),
    }
}

fn greek_marker(value: u16) -> String {
    const ALPHABET: [char; 24] = [
        'α', 'β', 'γ', 'δ', 'ε', 'ζ', 'η', 'θ', 'ι', 'κ', 'λ', 'μ', 'ν', 'ξ', 'ο', 'π', 'ρ', 'σ',
        'τ', 'υ', 'φ', 'χ', 'ψ', 'ω',
    ];
    match value
        .checked_sub(1)
        .and_then(|index| ALPHABET.get(index as usize))
    {
        Some(letter) => format!("{letter}."),
        None => format!("{value}."),
    }
}

fn armenian_marker(value: u16) -> String {
    const SYMBOLS: &[(u16, char)] = &[
        (9000, 'Ք'),
        (8000, 'Փ'),
        (7000, 'Ւ'),
        (6000, 'Ց'),
        (5000, 'Ր'),
        (4000, 'Տ'),
        (3000, 'Վ'),
        (2000, 'Ս'),
        (1000, 'Ռ'),
        (900, 'Ջ'),
        (800, 'Պ'),
        (700, 'Չ'),
        (600, 'Ո'),
        (500, 'Շ'),
        (400, 'Ն'),
        (300, 'Յ'),
        (200, 'Մ'),
        (100, 'Ճ'),
        (90, 'Ղ'),
        (80, 'Ձ'),
        (70, 'Հ'),
        (60, 'Կ'),
        (50, 'Ծ'),
        (40, 'Խ'),
        (30, 'Լ'),
        (20, 'Ի'),
        (10, 'Ժ'),
        (9, 'Թ'),
        (8, 'Ը'),
        (7, 'Է'),
        (6, 'Զ'),
        (5, 'Ե'),
        (4, 'Դ'),
        (3, 'Գ'),
        (2, 'Բ'),
        (1, 'Ա'),
    ];
    additive_marker(value, 9999, SYMBOLS)
}

fn georgian_marker(value: u16) -> String {
    const SYMBOLS: &[(u16, char)] = &[
        (10000, 'ჵ'),
        (9000, 'ჰ'),
        (8000, 'ჯ'),
        (7000, 'ჴ'),
        (6000, 'ხ'),
        (5000, 'ჭ'),
        (4000, 'წ'),
        (3000, 'ძ'),
        (2000, 'ც'),
        (1000, 'ჩ'),
        (900, 'შ'),
        (800, 'ყ'),
        (700, 'ღ'),
        (600, 'ქ'),
        (500, 'ფ'),
        (400, 'ჳ'),
        (300, 'ტ'),
        (200, 'ს'),
        (100, 'რ'),
        (90, 'ჟ'),
        (80, 'პ'),
        (70, 'ო'),
        (60, 'ჲ'),
        (50, 'ნ'),
        (40, 'მ'),
        (30, 'ლ'),
        (20, 'კ'),
        (10, 'ი'),
        (9, 'თ'),
        (8, 'ჱ'),
        (7, 'ზ'),
        (6, 'ვ'),
        (5, 'ე'),
        (4, 'დ'),
        (3, 'გ'),
        (2, 'ბ'),
        (1, 'ა'),
    ];
    additive_marker(value, 19999, SYMBOLS)
}

fn additive_marker(value: u16, maximum: u16, symbols: &[(u16, char)]) -> String {
    if value == 0 || value > maximum {
        return format!("{value}.");
    }
    let mut remaining = value;
    let mut label = String::new();
    for &(weight, symbol) in symbols {
        while remaining >= weight {
            label.push(symbol);
            remaining -= weight;
        }
    }
    label.push('.');
    label
}

fn alphabetic_marker(value: u16, uppercase: bool) -> String {
    if value == 0 {
        return "0".to_owned();
    }
    let mut value = u32::from(value);
    let mut label = Vec::with_capacity(3);
    while value > 0 {
        value -= 1;
        let letter = (value % 26) as u8 + if uppercase { b'A' } else { b'a' };
        label.push(letter);
        value /= 26;
    }
    label.reverse();
    String::from_utf8(label).unwrap_or_else(|_| "0".to_owned())
}

fn roman_marker(value: u16, uppercase: bool) -> String {
    const VALUES: &[(u16, &str)] = &[
        (1000, "m"),
        (900, "cm"),
        (500, "d"),
        (400, "cd"),
        (100, "c"),
        (90, "xc"),
        (50, "l"),
        (40, "xl"),
        (10, "x"),
        (9, "ix"),
        (5, "v"),
        (4, "iv"),
        (1, "i"),
    ];
    if !(1..=3999).contains(&value) {
        return value.to_string();
    }
    let mut remainder = value;
    let mut label = String::new();
    for (amount, digits) in VALUES {
        while remainder >= *amount {
            label.push_str(digits);
            remainder -= *amount;
        }
    }
    if uppercase {
        label.make_ascii_uppercase();
    }
    label
}

fn marker_font_size(canvas: &mut Canvas, marker: &str, width: i32, font: i32) -> i32 {
    let measured = canvas.measure(marker, font);
    if measured <= width || measured <= 0 || width <= 0 {
        return font;
    }
    (font * width / measured).max(1)
}

fn draw_dictionary_image(canvas: &mut Canvas, bounds: Rect, source: &image::GrayImage) {
    if bounds.w <= 0 || bounds.h <= 0 || source.width() == 0 || source.height() == 0 {
        return;
    }
    let scale = (f64::from(bounds.w) / f64::from(source.width()))
        .min(f64::from(bounds.h) / f64::from(source.height()));
    let width = (f64::from(source.width()) * scale).round().max(1.0) as u32;
    let height = (f64::from(source.height()) * scale).round().max(1.0) as u32;
    let fitted =
        image::imageops::resize(source, width, height, image::imageops::FilterType::Triangle);
    let rect = Rect::new(
        bounds.x + (bounds.w - width as i32) / 2,
        bounds.y + (bounds.h - height as i32) / 2,
        width as i32,
        height as i32,
    );
    let pixels = fitted.into_raw();
    canvas.picture(
        rect,
        primitive_ui::GrayImage {
            width,
            height,
            pixels,
        },
    );
}

fn dictionary_image_bounds(bounds: Rect, image: &dictionary::article::Image) -> Rect {
    let dimension = |value: Option<dictionary::article::ImageDimension>, available: i32| {
        match value {
            Some(dictionary::article::ImageDimension::Pixels(pixels)) => i32::from(pixels),
            Some(dictionary::article::ImageDimension::Percent(percent)) => {
                (available * i32::from(percent.min(1000)) / 100).max(0)
            }
            Some(dictionary::article::ImageDimension::Auto) | None => available,
        }
        .clamp(0, available.max(0))
    };
    let width = dimension(image.width, bounds.w);
    let height = dimension(image.height, bounds.h);
    Rect::new(
        bounds.x + (bounds.w - width) / 2,
        bounds.y + (bounds.h - height) / 2,
        width,
        height,
    )
}

fn stretchable_space(ch: char) -> bool {
    matches!(ch, ' ' | '\u{2000}'..='\u{2006}' | '\u{2008}'..='\u{200a}' | '\u{205f}' | '\u{3000}')
}

impl PlacedLine {
    fn new(
        canvas: &mut Canvas,
        line: &str,
        width: i32,
        justify: bool,
        rtl: Option<bool>,
        font: i32,
    ) -> Self {
        Self::with_weight(canvas, line, width, justify, rtl, font, false)
    }

    fn with_weight(
        canvas: &mut Canvas,
        line: &str,
        width: i32,
        justify: bool,
        rtl: Option<bool>,
        font: i32,
        bold: bool,
    ) -> Self {
        Self::with_inline_weights(canvas, line, width, justify, rtl, font, bold, &[])
    }

    fn with_inline_weights(
        canvas: &mut Canvas,
        line: &str,
        width: i32,
        justify: bool,
        rtl: Option<bool>,
        font: i32,
        bold: bool,
        inline_weights: &[(Range<usize>, bool)],
    ) -> Self {
        Self::with_inline_styles(
            canvas,
            line,
            width,
            justify,
            rtl,
            font,
            bold,
            inline_weights,
            false,
            &[],
            &[],
            10_000,
            &[],
        )
    }

    fn with_inline_styles(
        canvas: &mut Canvas,
        line: &str,
        width: i32,
        justify: bool,
        rtl: Option<bool>,
        font: i32,
        bold: bool,
        inline_weights: &[(Range<usize>, bool)],
        italic: bool,
        inline_italics: &[(Range<usize>, bool)],
        inline_font_scales: &[(Range<usize>, u16)],
        base_font_scale: u16,
        inline_boxes: &[InlineBorderFragment],
    ) -> Self {
        let level = rtl.map(|rtl| {
            if rtl {
                unicode_bidi::Level::rtl()
            } else {
                unicode_bidi::Level::ltr()
            }
        });
        let bidi = unicode_bidi::BidiInfo::new(line, level);
        let Some(paragraph) = bidi.paragraphs.first() else {
            return Self {
                runs: Vec::new(),
                justified: false,
                rtl,
                font,
                bold,
                inline_weights: inline_weights.to_vec(),
                italic,
                inline_italics: inline_italics.to_vec(),
                inline_font_scales: inline_font_scales.to_vec(),
                base_font_scale,
                alignment: None,
                left_edge_advance: 0,
                right_edge_advance: 0,
            };
        };
        let (levels, ranges) = bidi.visual_runs(paragraph, paragraph.range.clone());
        if justify
            && let Some(runs) = Self::spread(
                canvas,
                line,
                width,
                &levels,
                &ranges,
                font,
                bold,
                inline_weights,
                italic,
                inline_italics,
                inline_font_scales,
                base_font_scale,
                inline_boxes,
            )
        {
            return Self {
                runs,
                justified: true,
                rtl,
                font,
                bold,
                inline_weights: inline_weights.to_vec(),
                italic,
                inline_italics: inline_italics.to_vec(),
                inline_font_scales: inline_font_scales.to_vec(),
                base_font_scale,
                alignment: None,
                left_edge_advance: 0,
                right_edge_advance: 0,
            };
        }
        let mut segments = Vec::new();
        for run in ranges {
            let run_rtl = levels[run.start].is_rtl();
            let mut boundaries = vec![run.start, run.end];
            for box_fragment in inline_boxes {
                for boundary in [box_fragment.range.start, box_fragment.range.end] {
                    if run.start < boundary && boundary < run.end {
                        boundaries.push(boundary);
                    }
                }
            }
            boundaries.sort_unstable();
            boundaries.dedup();
            let mut run_segments = boundaries
                .windows(2)
                .map(|pair| pair[0]..pair[1])
                .collect::<Vec<_>>();
            if run_rtl {
                run_segments.reverse();
            }
            for range in run_segments {
                let (mut before, mut after) = (0_i32, 0_i32);
                for box_fragment in inline_boxes {
                    if box_fragment.logical_start && box_fragment.range.start == range.start {
                        if run_rtl {
                            after = after.saturating_add(box_fragment.start_advance);
                        } else {
                            before = before.saturating_add(box_fragment.start_advance);
                        }
                    }
                    if box_fragment.logical_end && box_fragment.range.end == range.end {
                        if run_rtl {
                            before = before.saturating_add(box_fragment.end_advance);
                        } else {
                            after = after.saturating_add(box_fragment.end_advance);
                        }
                    }
                }
                let run_width = measure_styled_range_with_font_scales(
                    canvas,
                    line,
                    range.clone(),
                    font,
                    bold,
                    italic,
                    inline_weights,
                    inline_italics,
                    inline_font_scales,
                    base_font_scale,
                );
                segments.push((range, run_rtl, run_width, before, after));
            }
        }
        let total_width = segments
            .iter()
            .fold(0i32, |sum, (_, _, run_width, before, after)| {
                sum.saturating_add(*before)
                    .saturating_add(*run_width)
                    .saturating_add(*after)
            });
        let mut x = if rtl == Some(true) {
            width.saturating_sub(total_width).max(0)
        } else {
            0
        };
        let left_edge_advance = segments.first().map_or(0, |(_, _, _, before, _)| *before);
        let right_edge_advance = segments.last().map_or(0, |(_, _, _, _, after)| *after);
        let runs = segments
            .into_iter()
            .map(|(range, run_rtl, run_width, before, after)| {
                x = x.saturating_add(before);
                let run = PlacedRun {
                    rtl: run_rtl,
                    range,
                    x,
                    width: run_width,
                };
                x = x.saturating_add(run_width).saturating_add(after);
                run
            })
            .collect();
        Self {
            runs,
            justified: false,
            rtl,
            font,
            bold,
            inline_weights: inline_weights.to_vec(),
            italic,
            inline_italics: inline_italics.to_vec(),
            inline_font_scales: inline_font_scales.to_vec(),
            base_font_scale,
            alignment: None,
            left_edge_advance,
            right_edge_advance,
        }
    }

    fn align(&mut self, width: i32, alignment: dictionary::article::Alignment) {
        self.alignment = Some(alignment);
        if self.justified || self.runs.is_empty() {
            return;
        }
        let left = self
            .runs
            .iter()
            .map(|run| run.x)
            .min()
            .unwrap_or(0)
            .saturating_sub(self.left_edge_advance);
        let right = self
            .runs
            .iter()
            .map(|run| run.x + run.width)
            .max()
            .unwrap_or(left)
            .saturating_add(self.right_edge_advance);
        let used = right - left;
        let target = match alignment {
            dictionary::article::Alignment::Left | dictionary::article::Alignment::Justify => 0,
            dictionary::article::Alignment::Right => (width - used).max(0),
            dictionary::article::Alignment::Center => ((width - used) / 2).max(0),
            dictionary::article::Alignment::Start | dictionary::article::Alignment::End => {
                unreachable!("logical alignment is resolved before placing a line")
            }
        };
        let shift = target - left;
        for run in &mut self.runs {
            run.x += shift;
        }
    }

    fn spread(
        canvas: &mut Canvas,
        line: &str,
        width: i32,
        levels: &[unicode_bidi::Level],
        ranges: &[Range<usize>],
        font: i32,
        bold: bool,
        inline_weights: &[(Range<usize>, bool)],
        italic: bool,
        inline_italics: &[(Range<usize>, bool)],
        inline_font_scales: &[(Range<usize>, u16)],
        base_font_scale: u16,
        inline_boxes: &[InlineBorderFragment],
    ) -> Option<Vec<PlacedRun>> {
        let mut pieces = Vec::new();
        for run in ranges {
            let first = pieces.len();
            let rtl = levels[run.start].is_rtl();
            let mut boundaries = vec![run.start, run.end];
            for (offset, character) in line[run.clone()].char_indices() {
                if stretchable_space(character) {
                    let start = run.start + offset;
                    boundaries.extend([start, start + character.len_utf8()]);
                }
            }
            for box_fragment in inline_boxes {
                for boundary in [box_fragment.range.start, box_fragment.range.end] {
                    if run.start < boundary && boundary < run.end {
                        boundaries.push(boundary);
                    }
                }
            }
            boundaries.sort_unstable();
            boundaries.dedup();
            let mut run_pieces = boundaries
                .windows(2)
                .map(|pair| {
                    let range = pair[0]..pair[1];
                    let is_space = line[range.clone()].chars().all(stretchable_space);
                    (range, rtl, is_space)
                })
                .collect::<Vec<_>>();
            if rtl {
                run_pieces.reverse();
            }
            pieces.extend(run_pieces);
        }
        // Stretch separated words. Leave both paragraph boundaries, indentation,
        // and non-breaking spaces intact. RTL gaps follow the visual run order.
        let gaps = pieces.iter().filter(|(_, _, space)| *space).count() as i32;
        if gaps == 0 || pieces.first()?.2 || pieces.last()?.2 {
            return None;
        }
        let mut measured = Vec::with_capacity(pieces.len());
        let mut used = 0i32;
        for (range, rtl, space) in pieces {
            let text_advance = if space {
                0
            } else {
                measure_styled_range_with_font_scales(
                    canvas,
                    line,
                    range.clone(),
                    font,
                    bold,
                    italic,
                    inline_weights,
                    inline_italics,
                    inline_font_scales,
                    base_font_scale,
                )
            };
            let (mut before, mut after) = (0_i32, 0_i32);
            for box_fragment in inline_boxes {
                if box_fragment.logical_start && box_fragment.range.start == range.start {
                    if rtl {
                        after = after.saturating_add(box_fragment.start_advance);
                    } else {
                        before = before.saturating_add(box_fragment.start_advance);
                    }
                }
                if box_fragment.logical_end && box_fragment.range.end == range.end {
                    if rtl {
                        before = before.saturating_add(box_fragment.end_advance);
                    } else {
                        after = after.saturating_add(box_fragment.end_advance);
                    }
                }
            }
            used = used
                .saturating_add(before)
                .saturating_add(text_advance)
                .saturating_add(after);
            measured.push((range, rtl, space, text_advance, before, after));
        }
        if used + gaps >= width {
            return None;
        }
        let free = width - used;
        let mut seen = 0;
        let mut x: i32 = 0;
        let mut runs = Vec::new();
        for (range, rtl, space, advance, before, after) in measured {
            x = x.saturating_add(before);
            if space {
                x = x.saturating_add((seen + 1) * free / gaps - seen * free / gaps);
                seen += 1;
            } else {
                runs.push(PlacedRun {
                    range,
                    rtl,
                    x,
                    width: advance,
                });
                x = x.saturating_add(advance);
            }
            x = x.saturating_add(after);
        }
        Some(runs)
    }

    // The same visual runs place glyphs, find emphasis and nested lookup hit targets.
    fn range_boxes(
        &self,
        canvas: &mut Canvas,
        line: &str,
        row_start: usize,
        spans: &[Range<usize>],
    ) -> Vec<(Range<usize>, i32, i32)> {
        self.range_boxes_core(canvas, line, row_start, spans, false)
            .into_iter()
            .map(|(range, left, right, _)| (range, left, right))
            .collect()
    }

    fn range_boxes_with_direction(
        &self,
        canvas: &mut Canvas,
        line: &str,
        row_start: usize,
        spans: &[Range<usize>],
    ) -> Vec<(Range<usize>, i32, i32, bool)> {
        self.range_boxes_core(canvas, line, row_start, spans, true)
    }

    fn range_boxes_core(
        &self,
        canvas: &mut Canvas,
        line: &str,
        row_start: usize,
        spans: &[Range<usize>],
        clip_ranges_to_run: bool,
    ) -> Vec<(Range<usize>, i32, i32, bool)> {
        let mut boxes = Vec::new();
        for PlacedRun {
            range,
            x,
            width,
            rtl,
        } in &self.runs
        {
            let edge = |index, canvas: &mut Canvas| {
                if index == range.start {
                    0
                } else if index == range.end {
                    *width
                } else {
                    measure_styled_range_with_font_scales(
                        canvas,
                        line,
                        range.start..index,
                        self.font,
                        self.bold,
                        self.italic,
                        &self.inline_weights,
                        &self.inline_italics,
                        &self.inline_font_scales,
                        self.base_font_scale,
                    )
                }
            };
            for span in spans
                .iter()
                .filter(|s| s.end > range.start && s.start < range.end)
            {
                let a = edge(span.start.max(range.start), canvas);
                let b = edge(span.end.min(range.end), canvas);
                let (left, right) = if *rtl { (width - b, width - a) } else { (a, b) };
                let start = span.start.max(range.start);
                let end = span.end.min(range.end);
                let displayed_range = if clip_ranges_to_run {
                    start..end
                } else {
                    span.clone()
                };
                boxes.push((
                    row_start + displayed_range.start..row_start + displayed_range.end,
                    x + left,
                    x + right,
                    *rtl,
                ));
            }
        }
        boxes
    }

    fn draw(
        &self,
        canvas: &mut Canvas,
        rect: Rect,
        line: &str,
        ink: u8,
        colors: &[(Range<usize>, u8)],
        baseline_shift: i32,
        inline_baseline_shifts: &[(Range<usize>, i32)],
        baseline_top: i32,
        baseline_bottom: i32,
    ) {
        let style = primitive_ui::TextStyle::new(self.font)
            .break_long_words()
            .ink(ink);
        let style = if self.italic { style.italic() } else { style };
        let max_scale = self
            .inline_font_scales
            .iter()
            .map(|(_, scale)| *scale)
            .max()
            .unwrap_or(self.base_font_scale)
            .max(self.base_font_scale);
        let max_font = scaled_inline_font(self.font, self.base_font_scale, max_scale);
        let max_glyph_height = (max_font.saturating_mul(5) + 3) / 4;
        // CSS line-height may be shorter than the renderer's glyph line box.
        // Keep the full glyph run visible while row placement still follows
        // the requested CSS line-height.
        let text_rect = Rect::new(
            rect.x,
            rect.y,
            rect.w,
            rect.h.max(
                max_glyph_height
                    .saturating_add(baseline_top)
                    .saturating_add(baseline_bottom),
            ),
        );
        if !colors.is_empty()
            || !self.inline_weights.is_empty()
            || !self.inline_italics.is_empty()
            || !self.inline_font_scales.is_empty()
            || baseline_shift != 0
            || !inline_baseline_shifts.is_empty()
        {
            for run in &self.runs {
                let mut boundaries = vec![run.range.start, run.range.end];
                for (range, _) in colors {
                    let start = range.start.max(run.range.start).min(run.range.end);
                    let end = range.end.max(run.range.start).min(run.range.end);
                    if start < end {
                        boundaries.extend([start, end]);
                    }
                }
                for (range, _) in &self.inline_weights {
                    let start = range.start.max(run.range.start).min(run.range.end);
                    let end = range.end.max(run.range.start).min(run.range.end);
                    if start < end {
                        boundaries.extend([start, end]);
                    }
                }
                for (range, _) in &self.inline_italics {
                    let start = range.start.max(run.range.start).min(run.range.end);
                    let end = range.end.max(run.range.start).min(run.range.end);
                    if start < end {
                        boundaries.extend([start, end]);
                    }
                }
                for (range, _) in &self.inline_font_scales {
                    let start = range.start.max(run.range.start).min(run.range.end);
                    let end = range.end.max(run.range.start).min(run.range.end);
                    if start < end {
                        boundaries.extend([start, end]);
                    }
                }
                for (range, _) in inline_baseline_shifts {
                    let start = range.start.max(run.range.start).min(run.range.end);
                    let end = range.end.max(run.range.start).min(run.range.end);
                    if start < end {
                        boundaries.extend([start, end]);
                    }
                }
                boundaries.sort_unstable();
                boundaries.dedup();
                let mut parts = boundaries.windows(2).collect::<Vec<_>>();
                if run.rtl {
                    parts.reverse();
                }
                for pair in parts {
                    let Some((&start, &end)) = pair.first().zip(pair.get(1)) else {
                        continue;
                    };
                    if start >= end {
                        continue;
                    }
                    let content = &line[start..end];
                    let prefix = measure_styled_range_with_font_scales(
                        canvas,
                        line,
                        run.range.start..start,
                        self.font,
                        self.bold,
                        self.italic,
                        &self.inline_weights,
                        &self.inline_italics,
                        &self.inline_font_scales,
                        self.base_font_scale,
                    );
                    let weight = self
                        .inline_weights
                        .iter()
                        .find(|(range, _)| range.start <= start && start < range.end)
                        .map_or(self.bold, |(_, bold)| *bold);
                    let italic = self
                        .inline_italics
                        .iter()
                        .find(|(range, _)| range.start <= start && start < range.end)
                        .map_or(self.italic, |(_, italic)| *italic);
                    let span_scale =
                        font_scale_at(start, self.base_font_scale, &self.inline_font_scales);
                    let segment_font =
                        scaled_inline_font(self.font, self.base_font_scale, span_scale);
                    let segment_glyph_height = (segment_font.saturating_mul(5) + 3) / 4;
                    let baseline_offset = max_glyph_height.saturating_sub(segment_glyph_height);
                    let span_baseline_shift = inline_baseline_shifts
                        .iter()
                        .find(|(range, _)| range.start <= start && start < range.end)
                        .map_or(baseline_shift, |(_, shift)| *shift);
                    let vertical_offset = baseline_top
                        .saturating_add(baseline_offset)
                        .saturating_sub(span_baseline_shift);
                    let width = measure_styled_range_with_font_scales(
                        canvas,
                        line,
                        start..end,
                        self.font,
                        self.bold,
                        self.italic,
                        &self.inline_weights,
                        &self.inline_italics,
                        &self.inline_font_scales,
                        self.base_font_scale,
                    )
                    .max(1);
                    let x = if run.rtl {
                        run.x + run.width - prefix - width
                    } else {
                        run.x + prefix
                    };
                    let color = colors
                        .iter()
                        .find(|(range, _)| range.start <= start && start < range.end)
                        .map_or(ink, |(_, color)| *color);
                    let mut segment_style = primitive_ui::TextStyle::new(segment_font)
                        .break_long_words()
                        .ink(color);
                    if weight {
                        segment_style = segment_style.bold();
                    }
                    if italic {
                        segment_style = segment_style.italic();
                    }
                    let segment = if run.rtl {
                        segment_style = segment_style.right();
                        format!("\u{200f}{content}")
                    } else {
                        content.to_owned()
                    };
                    canvas.text(
                        Rect::new(
                            text_rect.x + x,
                            text_rect.y + vertical_offset,
                            width.saturating_add(2),
                            text_rect.h.saturating_sub(vertical_offset.max(0)),
                        ),
                        &segment,
                        segment_style,
                    );
                }
            }
        } else if self.justified {
            let style = if self.bold { style.bold() } else { style };
            let style = if self.italic { style.italic() } else { style };
            for run in &self.runs {
                let bounds = Rect::new(
                    text_rect.x + run.x,
                    text_rect.y,
                    text_rect.w - run.x,
                    text_rect.h,
                );
                canvas.text(bounds, &line[run.range.clone()], style);
            }
        } else if let Some(rtl) = self.rtl {
            let style = if self.bold { style.bold() } else { style };
            let style = if self.italic { style.italic() } else { style };
            // Canvas auto-detects direction. A nonprinting mark pins the
            // paragraph base direction across wrapped rows without changing
            // the dictionary text or the hit-test byte positions.
            let mark = if rtl { '\u{200f}' } else { '\u{200e}' };
            let style = match self.alignment {
                Some(dictionary::article::Alignment::Left) => style,
                Some(dictionary::article::Alignment::Right) => style.right(),
                Some(dictionary::article::Alignment::Center) => style.center(),
                Some(dictionary::article::Alignment::Justify) | None if rtl => style.right(),
                Some(dictionary::article::Alignment::Justify) | None => style,
                Some(
                    dictionary::article::Alignment::Start | dictionary::article::Alignment::End,
                ) => {
                    unreachable!("logical alignment is resolved before drawing a line")
                }
            };
            canvas.text(text_rect, &format!("{mark}{line}"), style);
        } else {
            let style = if self.bold { style.bold() } else { style };
            let style = if self.italic { style.italic() } else { style };
            let style = match self.alignment {
                Some(dictionary::article::Alignment::Right) => style.right(),
                Some(dictionary::article::Alignment::Center) => style.center(),
                Some(
                    dictionary::article::Alignment::Start | dictionary::article::Alignment::End,
                ) => {
                    unreachable!("logical alignment is resolved before drawing a line")
                }
                _ => style,
            };
            canvas.text(text_rect, line, style);
        }
    }

    fn draw_decorations(
        &self,
        canvas: &mut Canvas,
        rect: Rect,
        decoration: dictionary::article::TextDecoration,
    ) {
        if self.runs.is_empty() {
            return;
        }
        let glyph_height = rect.h.max((self.font * 5 + 3) / 4);
        let spans = if self.justified {
            let left = self.runs.iter().map(|run| run.x).min().unwrap_or(0);
            let right = self
                .runs
                .iter()
                .map(|run| run.x + run.width)
                .max()
                .unwrap_or(left);
            vec![(left, right - left)]
        } else {
            self.runs.iter().map(|run| (run.x, run.width)).collect()
        };
        for (left, width) in spans {
            self.draw_decoration_segment(canvas, rect, left, width, glyph_height, decoration);
        }
    }

    fn draw_inline_decorations(
        &self,
        canvas: &mut Canvas,
        rect: Rect,
        line: &str,
        decorations: &[(Range<usize>, dictionary::article::TextDecoration)],
    ) {
        let glyph_height = rect.h.max((self.font * 5 + 3) / 4);
        for (range, decoration) in decorations {
            for (_, left, right) in self.range_boxes(canvas, line, 0, std::slice::from_ref(range)) {
                self.draw_decoration_segment(
                    canvas,
                    rect,
                    left,
                    right - left,
                    glyph_height,
                    *decoration,
                );
            }
        }
    }

    fn draw_decoration_segment(
        &self,
        canvas: &mut Canvas,
        rect: Rect,
        left: i32,
        width: i32,
        glyph_height: i32,
        decoration: dictionary::article::TextDecoration,
    ) {
        if width <= 0 {
            return;
        }
        let x = rect.x + left;
        if decoration.overline {
            canvas.fill(Rect::new(x, rect.y + 2, width, 2), BLACK);
        }
        if decoration.line_through {
            canvas.fill(Rect::new(x, rect.y + glyph_height / 2, width, 2), BLACK);
        }
        if decoration.underline {
            canvas.fill(
                Rect::new(x, rect.y + glyph_height.saturating_sub(4), width, 2),
                BLACK,
            );
        }
    }
}

pub(super) fn definition_vocabulary(popup: Rect) -> Rect {
    let width = (popup.w - 68 - 4 * 8) / 5;
    Rect::new(popup.x + 30, popup.bottom() - 152, width, 58)
}

fn definition_results_button(popup: Rect) -> Rect {
    Rect::new(popup.right() - 316, popup.y + 8, 188, 74)
}

fn definition_edit_button(popup: Rect, has_results_button: bool) -> Rect {
    let before = if has_results_button {
        definition_results_button(popup).x
    } else {
        popup.right() - 122
    };
    Rect::new(before - 108, popup.y + 8, 100, 74)
}

/// The book icon and dictionary name at the top of the popup.
fn definition_title_area(popup: Rect, edit: Rect) -> Rect {
    Rect::new(popup.x + 20, popup.y + 8, edit.x - 12 - popup.x - 20, 66)
}

const HEADWORD_ONLY: &str = "Headword only";

impl Reader {
    fn vocabulary_available(&self) -> bool {
        !self.definition_word.is_empty()
    }

    fn definition_counter(&self) -> (usize, usize) {
        self.dictionary_navigation
            .view
            .find
            .as_ref()
            .map_or((self.list_page, self.definitions.len()), |find| {
                (find.index, find.hits.len())
            })
    }

    fn dictionary_button_enabled(&self, button: Button) -> bool {
        let (index, count) = self.definition_counter();
        match button {
            Button::SaveWord | Button::Wikipedia => self.vocabulary_available(),
            Button::Translate => self.vocabulary_available() && self.open_book_id().is_some(),
            Button::Find | Button::Expand => !self.definitions.is_empty(),
            Button::SearchBook | Button::Highlight => self.selected_passage().is_ok(),
            Button::Previous => index > 0,
            Button::Next => index + 1 < count,
            Button::Close => true,
            Button::FollowLink => self.definition_link_available(),
            Button::ReviewForgot | Button::ReviewGotIt => self.definition_review_available(),
        }
    }

    fn draw_dictionary_button(&self, canvas: &mut Canvas, button: Button, rect: Rect) {
        let view = &self.dictionary_navigation.view;
        let found = view.find.is_some();
        let (label, selected) = match button {
            Button::SaveWord
                if self
                    .lookup_history
                    .vocabulary
                    .contains(&self.definition_word)
                    || self
                        .lookup_history
                        .review
                        .words
                        .contains_key(&self.definition_word) =>
            {
                ("Remove word", true)
            }
            Button::Highlight if view.save_highlight => ("Unhighlight", true),
            Button::Find if found && self.dictionary_settings.popup_buttons.is_some() => {
                ("End find", true)
            }
            Button::Expand if found && self.dictionary_settings.popup_buttons.is_none() => {
                ("End find", false)
            }
            Button::Expand if self.definition_expanded => ("Collapse", false),
            _ => (popup_button_label(button), false),
        };
        // This label comes from the fixed Button enum/state, not a dictionary.
        let label = self
            .controls
            .interface_language
            .dictionary_popup_text(label);
        let enabled = self.dictionary_button_enabled(button);
        // Preserve the place of both navigation arrows at the first and last
        // result. Disabled controls are visible but never take a press.
        if enabled
            || self.dictionary_settings.popup_buttons.is_some()
            || matches!(button, Button::Previous | Button::Next)
        {
            if button == Button::Expand
                && (found && self.dictionary_settings.popup_buttons.is_none()
                    || self.definition_expanded)
            {
                let icon = if found && self.dictionary_settings.popup_buttons.is_none() {
                    bar_icons::CLOSE
                } else {
                    bar_icons::ZOOM_OUT
                };
                action_button(canvas, rect, label, icon, selected, enabled);
            } else {
                draw_action_button(canvas, button, rect, label, selected, enabled);
            }
        }
    }

    fn use_dictionary_button(&mut self, button: Button) -> Change {
        if !self.dictionary_button_enabled(button) {
            return Change::None;
        }
        let found = self.dictionary_navigation.view.find.is_some();
        match button {
            Button::Previous | Button::Next => {
                let step = if button == Button::Previous { -1 } else { 1 };
                if found {
                    self.find_step(step)
                } else {
                    self.result_step(step, false)
                }
            }
            Button::Expand => {
                if found && self.dictionary_settings.popup_buttons.is_none() {
                    self.dictionary_navigation.view.find = None;
                } else {
                    self.definition_expanded = !self.definition_expanded;
                }
                Change::Partial
            }
            Button::Find => {
                if found && self.dictionary_settings.popup_buttons.is_some() {
                    self.dictionary_navigation.view.find = None;
                } else {
                    self.begin_find();
                }
                Change::Partial
            }
            Button::Wikipedia | Button::Translate => {
                let wiki = button == Button::Wikipedia;
                let topic = if wiki {
                    self.definitions
                        .get(self.list_page)
                        .map_or(&self.definition_word, |result| &result.word)
                } else {
                    &self.definition_word
                }
                .clone();
                self.dictionary_navigation.online_return = Some(self.list_page);
                match self.prepare_online_text(wiki, &topic) {
                    Ok(()) => Change::Partial,
                    Err(error) => self.report(error),
                }
            }
            Button::SaveWord => self.save_vocabulary_from_definition(),
            Button::SearchBook => match self.find_selection(SelectionSearchOrigin::Dictionary) {
                Ok(()) => Change::Partial,
                Err(error) => self.report(error),
            },
            Button::Highlight => {
                self.dictionary_navigation.view.save_highlight =
                    !self.dictionary_navigation.view.save_highlight;
                Change::Partial
            }
            Button::Close => {
                self.return_from_definition(false);
                Change::Partial
            }
            Button::ReviewForgot | Button::ReviewGotIt => {
                let word = self.definition_word.clone();
                let got = button == Button::ReviewGotIt;
                self.return_from_definition(true);
                match self.review_vocabulary_word(&word, got) {
                    Ok(()) => Change::Partial,
                    Err(error) => self.report(error),
                }
            }
            Button::FollowLink => {
                let link = self.selected_reflow_link();
                self.return_from_definition(true);
                self.selection = None;
                match link.and_then(|link| self.open_selected_reflow_link(link)) {
                    Ok(()) => Change::Partial,
                    Err(error) => self.report(error),
                }
            }
        }
    }

    fn save_vocabulary_from_definition(&mut self) -> Change {
        let word = self.definition_word.clone();
        if self.lookup_history.review.words.contains_key(&word) {
            self.vocabulary_view.word = Some(word);
            return match self.vocabulary_command(super::vocabulary::Command::ConfirmRemove) {
                Ok(()) => Change::Partial,
                Err(error) => self.report(error),
            };
        }
        let entry = self.vocabulary_entry(&word);
        match self.update_lookup_history(|history| {
            let added = history.save_word(&word);
            if added {
                history
                    .review
                    .remember(&word, entry, super::vocabulary::now());
            }
            added
        }) {
            Ok(_) => Change::Partial,
            Err(error) => self.report(error),
        }
    }

    pub(super) fn poll_spelling_lookup(&mut self, now: Instant) -> Option<Change> {
        use std::sync::mpsc::TryRecvError;
        let job = self.spelling_lookup.as_mut()?;
        if now < job.deadline {
            return None;
        }
        match job.receiver.try_recv() {
            Err(TryRecvError::Empty) => {
                job.deadline = now + Duration::from_millis(150);
                return None;
            }
            Ok(Ok(definitions)) => {
                self.definitions = definitions;
                self.dictionary_navigation.view.reset_result();
            }
            Ok(Err(error)) => self.notice = Some(error.to_string()),
            Err(TryRecvError::Disconnected) => {
                self.notice = Some("Dictionary search ended early".into())
            }
        }
        self.spelling_lookup = None;
        Some(Change::Partial)
    }

    pub(super) fn look_up(&mut self, word: &str) -> Result<()> {
        self.look_up_entry(word, LookupMode::Configured)
    }

    fn look_up_entry(&mut self, word: &str, mode: LookupMode<'_>) -> Result<()> {
        let nested = self.screen == Screen::Definition;
        let retry = matches!(mode, LookupMode::FuzzyOnce);
        let replace = retry
            || matches!(
                mode,
                LookupMode::Preset {
                    replace_miss: true,
                    ..
                }
            );
        let preset = match &mode {
            LookupMode::Preset { members, .. } => Some(members.clone()),
            _ if nested => self.dictionary_navigation.view.preset.clone(),
            _ => None,
        };
        let word = word.trim();
        if !lookup_history::valid(word) {
            return Err("Enter a word or a short phrase".into());
        }
        if nested && !replace && self.dictionary_navigation.trail.len() >= MAX_DEPTH {
            return Err("Go back one lookup to open another definition".into());
        }
        let (definitions, searched) = with_storage(|| match mode {
            LookupMode::Reference(source) => self
                .dictionaries
                .lookup_reference(source, word)
                .map(|entries| (entries, false)),
            _ => self
                .lookup_with_dictionary_preset(word, preset.as_deref())
                .map(|report| (report.entries, report.searched)),
        })?;
        if matches!(mode, LookupMode::Reference(_)) && definitions.is_empty() {
            return Err("Reference not found in this dictionary".into());
        }
        let mut review = None;
        if !replace || self.definition_word != word {
            let entry = self.vocabulary_entry(word);
            let reviewing = if matches!(self.screen, Screen::VocabularyWord | Screen::Vocabulary) {
                self.vocabulary_view.word.as_deref() == Some(word)
            } else {
                nested && self.dictionary_navigation.review_word.as_deref() == Some(word)
            };
            let repeated = self.lookup_history.review.automatic
                && !reviewing
                && self.lookup_history.review.words.contains_key(word);
            let record = !self.dictionary_settings.disable_dictionary_history;
            let remember = self.lookup_history.review.automatic && !reviewing && !repeated;
            if record || remember {
                self.update_lookup_history(|history| {
                    if record {
                        history.lookup(word, &entry.book, crate::mark_time::now());
                    }
                    if remember {
                        if !history.vocabulary.iter().any(|saved| saved == word) {
                            history.vocabulary.insert(0, word.to_owned());
                        }
                        history
                            .review
                            .remember(word, entry.clone(), super::vocabulary::now());
                    }
                })?;
            }
            if repeated {
                review = Some((word.to_owned(), entry));
            }
        }
        if replace {
            self.dictionary_navigation.view = View {
                save_highlight: self.dictionary_navigation.view.save_highlight,
                ..View::default()
            };
        } else if nested {
            self.dictionary_navigation.trail.push(Previous {
                word: std::mem::take(&mut self.definition_word),
                definitions: std::mem::take(&mut self.definitions),
                index: self.list_page,
                expanded: self.definition_expanded,
                suggestions_pending: self.spelling_lookup.is_some(),
                view: std::mem::take(&mut self.dictionary_navigation.view),
            });
        } else {
            let previous = if self.screen == Screen::DictionaryHistory {
                self.reading_list_ordinal()
            } else {
                self.list_page
            };
            self.dictionary_navigation = Navigation {
                origin: Some((self.screen, previous)),
                origin_editor: (self.screen == Screen::DictionaryEntry)
                    .then(|| self.editor.clone()),
                review_word: matches!(self.screen, Screen::VocabularyWord | Screen::Vocabulary)
                    .then(|| self.vocabulary_view.word.clone())
                    .flatten(),
                ..Default::default()
            };
            self.definition_expanded = self.dictionary_settings.large_window;
        }
        self.definition_word = word.into();
        let try_similar = searched && definitions.is_empty() && dictionary::spelling_eligible(word);
        self.dictionary_navigation.view.no_sources_for_book =
            !searched && !self.book_dictionary_exclusions().is_empty();
        self.dictionary_navigation.view.preset = preset;
        self.definitions = definitions;
        self.spelling_lookup = None;
        self.show(Screen::Definition);
        if let Some(review) = review {
            self.vocabulary_view.repeated = Some(review);
        }
        if try_similar {
            if retry || self.fuzzy_search_enabled() {
                self.start_spelling_lookup(word, self.dictionary_navigation.view.preset.clone());
            } else {
                self.set_query_editor(word.to_owned(), QueryEdit::FuzzyRetry);
            }
        }
        Ok(())
    }

    pub(super) fn restore_dictionary_online_return(&mut self) {
        if let Some(index) = self.dictionary_navigation.online_return.take() {
            self.list_page = index;
        }
    }
    fn return_from_definition(&mut self, close_all: bool) {
        self.spelling_lookup = None;
        self.notice = None;
        let save_highlight = self.dictionary_navigation.view.save_highlight
            || close_all
                && self
                    .dictionary_navigation
                    .trail
                    .iter()
                    .any(|parent| parent.view.save_highlight);
        let highlight_error = if save_highlight {
            let saved = if self.pdf_selection.is_some() {
                self.save_pdf_highlight_in_place(None)
            } else {
                self.save_highlight_in_place(None)
            };
            if saved.is_ok() {
                for parent in &mut self.dictionary_navigation.trail {
                    parent.view.save_highlight = false;
                }
            }
            saved.err()
        } else {
            None
        };
        if let Some(previous) = (!close_all)
            .then(|| self.dictionary_navigation.trail.pop())
            .flatten()
        {
            self.definition_word = previous.word;
            self.definitions = previous.definitions;
            self.list_page = previous.index;
            self.definition_expanded = previous.expanded;
            self.dictionary_navigation.view = previous.view;
            if previous.suggestions_pending {
                self.start_spelling_lookup(
                    &self.definition_word.clone(),
                    self.dictionary_navigation.view.preset.clone(),
                );
            }
        } else {
            let back = self.dictionary_navigation.origin.take().unwrap_or((
                if self.fixed.is_some() {
                    Screen::Fixed
                } else {
                    Screen::Book
                },
                0,
            ));
            let editor = self.dictionary_navigation.origin_editor.take();
            if back.0 == Screen::VocabularyWord {
                self.vocabulary_view.word = self.dictionary_navigation.review_word.take();
            }
            self.dictionary_navigation = Navigation::default();
            self.show(back.0);
            if back.0 == Screen::DictionaryHistory {
                self.restore_reading_list_ordinal(back.1);
            } else {
                self.list_page = back.1;
            }
            if let Some(editor) = editor {
                self.editor = editor;
            }
        }
        if let Some(error) = highlight_error {
            self.notice = Some(error.to_string());
        }
    }
    fn select_definition(&mut self, index: usize) {
        self.list_page = index;
        self.dictionary_navigation.view.reset_result();
        self.notice = None;
    }
    fn jump_to_definition(&mut self, index: usize) -> Change {
        if index == self.list_page || index >= self.definitions.len() {
            return Change::None;
        }
        self.select_definition(index);
        Change::Partial
    }
    fn result_step(&mut self, step: isize, wrap: bool) -> Change {
        let count = self.definitions.len();
        if count < 2 {
            return Change::None;
        }
        let index = self.list_page as isize + step;
        if !wrap && !(0..count as isize).contains(&index) {
            return Change::None;
        }
        self.jump_to_definition(index.rem_euclid(count as isize) as usize)
    }
    fn scroll_definition(&mut self, step: isize, across_results: bool) -> Change {
        let popup = self.definition_layout().0;
        let height = self.definition_body(popup).h;
        let view = &mut self.dictionary_navigation.view;
        let current = view.first_line(height);
        let visible = view.visible_lines_from(current, height);
        let next = current
            .saturating_add_signed(step.saturating_mul(visible as isize))
            .min(view.last_line_start(height));
        if next != current {
            view.line = next;
            view.start_at_end = false;
            Change::Partial
        } else if across_results {
            let change = self.result_step(step, true);
            if change == Change::Partial && step < 0 {
                self.dictionary_navigation.view.start_at_end = true;
            }
            change
        } else {
            Change::None
        }
    }
    fn dictionary_row_at(&self, popup: Rect, x: f32, y: f32) -> Option<(&TextLine, i32)> {
        let rect = self.definition_body(popup);
        if !rect.contains(x, y) {
            return None;
        }
        let view = &self.dictionary_navigation.view;
        let lines = view.layout.get()?;
        let first = view.first_line(rect.h);
        let mut top = rect.y;
        for line in lines.iter().skip(first) {
            if (y as i32) < top + line.height {
                let line_rect = Rect::new(rect.x, top, rect.w, line.height);
                let text_rect = line.bounds(line_rect);
                if !(text_rect.y..text_rect.bottom()).contains(&(y as i32)) {
                    top += line.height;
                    continue;
                }
                let pos = x as i32 - text_rect.x;
                return Some((line, pos));
            }
            top += line.height;
            if top >= rect.bottom() {
                break;
            }
        }
        None
    }

    fn dictionary_word_at(&self, popup: Rect, x: f32, y: f32) -> Option<String> {
        let range = self.dictionary_word_range_at(popup, x, y)?;
        Some(self.definitions.get(self.list_page)?.text[range].to_owned())
    }

    /// The byte range, in the shown definition, of the word under a point.
    fn dictionary_word_range_at(&self, popup: Rect, x: f32, y: f32) -> Option<Range<usize>> {
        let (line, pos) = self.dictionary_row_at(popup, x, y)?;
        let (bytes, _, _) = line
            .words
            .get()?
            .iter()
            .find(|(_, left, right)| (*left..*right).contains(&pos))?;
        let text = &self.definitions.get(self.list_page)?.text;
        crate::selection::word_range(text, bytes.start)
    }

    /// KOReader's hold-and-drag inside a definition: look up the words from
    /// the held one to the released one. `None` when the hold did not move to
    /// another word, which keeps the single-word hold.
    pub(super) fn definition_phrase_hold(
        &mut self,
        start_x: f32,
        start_y: f32,
        x: f32,
        y: f32,
    ) -> Option<Change> {
        let (popup, _, _) = self.definition_layout();
        let first = self.dictionary_word_range_at(popup, start_x, start_y)?;
        let last = self.dictionary_word_range_at(popup, x, y)?;
        if first == last {
            return None;
        }
        let range = first.start.min(last.start)..first.end.max(last.end);
        let text = &self.definitions.get(self.list_page)?.text;
        let phrase = crate::dictionary::clean_selection(&text[range]);
        Some(match self.look_up(&phrase) {
            Ok(()) => Change::Partial,
            Err(error) => self.report(error),
        })
    }

    fn dictionary_reference_at(
        &self,
        popup: Rect,
        x: f32,
        y: f32,
    ) -> Option<(&Path, &dictionary::article::Link)> {
        let (line, pos) = self.dictionary_row_at(popup, x, y)?;
        let (index, _, _) = line
            .links
            .get()?
            .iter()
            .find(|(_, start, end)| (*start..*end).contains(&pos))?;
        let current = self.definitions.get(self.list_page)?;
        Some((
            &current.source,
            current.article.as_ref()?.links.get(*index)?,
        ))
    }
    fn find_step(&mut self, step: isize) -> Change {
        let rows = self.definition_layout().2;
        let view = &mut self.dictionary_navigation.view;
        let Some(find) = &mut view.find else {
            return Change::None;
        };
        let Some(next) = find
            .index
            .checked_add_signed(step)
            .filter(|&i| i < find.hits.len())
        else {
            return Change::None;
        };
        find.index = next;
        view.start_at_end = false;
        if let Some(lines) = view.layout.get() {
            view.line = lines
                .partition_point(|line| line.range.end <= find.hits[next].start)
                .min(lines.len().saturating_sub(rows));
        }
        Change::Partial
    }
    fn begin_find(&mut self) {
        self.editor = Editor::new(96);
        if let Some(find) = &self.dictionary_navigation.view.find {
            self.editor.text = find.query.chars().collect();
            self.editor.caret = self.editor.text.len();
        }
        self.notice = None;
        self.dictionary_navigation.view.editing = true;
    }
    fn begin_edit_query(&mut self, current_result: bool) {
        let query = if current_result {
            self.definitions
                .get(self.list_page)
                .map_or(&self.definition_word, |result| &result.word)
        } else {
            &self.definition_word
        };
        self.set_query_editor(query.to_owned(), QueryEdit::Word);
    }

    fn set_query_editor(&mut self, query: String, mode: QueryEdit) {
        self.editor = Editor::new(96);
        self.editor.text = query.chars().take(96).collect();
        self.editor.caret = self.editor.text.len();
        self.notice = None;
        self.dictionary_navigation.view.query_editing = Some(mode);
    }

    fn fuzzy_retry_layout(&self) -> (Rect, Rect) {
        let (width, height) = self.reading_viewport().dimensions();
        let keyboard = Layout::new(width, height, 4, 5).keyboard_area();
        let panel_width = (width as i32 - 80).min(1024);
        let panel_height = if self.dictionary_settings.presets.is_empty() {
            288
        } else {
            338
        };
        let top = 24;
        let bottom = (keyboard.y - panel_height - 24).max(top);
        let y = match self.selection_bounds() {
            Some(selection) if selection.y + selection.h / 2 < keyboard.y / 2 => bottom,
            Some(_) => top,
            None => (top + bottom) / 2,
        };
        let panel = Rect::new(
            (width as i32 - panel_width) / 2,
            y,
            panel_width,
            panel_height,
        );
        let cancel = Rect::new(panel.right() - 194, panel.y + 22, 166, 72);
        (panel, cancel)
    }

    fn edit_query_input(&mut self, input: Input, mode: QueryEdit) -> Change {
        let (width, height) = self.reading_viewport().dimensions();
        let back = match mode {
            QueryEdit::Word => self.reading_editor_back(),
            QueryEdit::FuzzyRetry => self.fuzzy_retry_layout().1,
        };
        if matches!(input, Input::PageBack)
            || matches!(input, Input::Tap(x,y) if back.contains(x,y))
        {
            if mode == QueryEdit::FuzzyRetry {
                self.return_from_definition(false);
            } else {
                self.dictionary_navigation.view.query_editing = None;
                self.notice = None;
            }
            return Change::Partial;
        }
        let Input::Tap(x, y) = input else {
            return Change::None;
        };
        if let Some(change) = self.open_dictionary_preset_picker(x, y) {
            return change;
        }
        let Some(key) = keyboard_key(
            &Layout::new(width, height, 4, 5),
            &self.editor,
            self.controls
                .interface_language
                .dictionary_popup_text(mode.action()),
            x,
            y,
        ) else {
            return Change::None;
        };
        if matches!(self.editor.press(key), Press::Go) {
            let query = self.editor.string();
            self.dictionary_navigation.view.query_editing = None;
            let lookup = match mode {
                QueryEdit::Word => LookupMode::Configured,
                QueryEdit::FuzzyRetry => LookupMode::FuzzyOnce,
            };
            match self.look_up_entry(&query, lookup) {
                Ok(()) => Change::Partial,
                Err(error) => {
                    self.dictionary_navigation.view.query_editing = Some(mode);
                    self.report(error)
                }
            }
        } else {
            Change::Partial
        }
    }
    fn finish_find(&mut self, query: &str) -> Change {
        let Some(result) = self.definitions.get(self.list_page) else {
            return Change::None;
        };
        let hits = match crate::search::definition_hits(&result.text, query) {
            Ok(h) => h,
            Err(e) => return self.report(e),
        };
        if hits.is_empty() {
            return self.report("No matches in this definition");
        }
        self.notice = None;
        let view = &mut self.dictionary_navigation.view;
        view.editing = false;
        view.find = Some(Find {
            query: query.into(),
            hits,
            index: 0,
        });
        self.find_step(0)
    }
    fn edit_find_input(&mut self, input: Input) -> Change {
        let (width, height) = self.reading_viewport().dimensions();
        if matches!(input, Input::PageBack)
            || matches!(input,Input::Tap(x,y) if self.reading_editor_back().contains(x,y))
        {
            self.dictionary_navigation.view.editing = false;
            self.notice = None;
            return Change::Partial;
        }
        let Input::Tap(x, y) = input else {
            return Change::None;
        };
        let Some(key) = keyboard_key(
            &Layout::new(width, height, 4, 5),
            &self.editor,
            self.controls
                .interface_language
                .dictionary_popup_text("Find"),
            x,
            y,
        ) else {
            return Change::None;
        };
        if matches!(self.editor.press(key), Press::Go) {
            self.finish_find(&self.editor.string())
        } else {
            Change::Partial
        }
    }

    pub(super) fn definition_input(&mut self, input: Input) -> Change {
        if let Some(mode) = self.dictionary_navigation.view.query_editing {
            return self.edit_query_input(input, mode);
        }
        if self.dictionary_navigation.view.editing {
            return self.edit_find_input(input);
        }
        let (popup, back, _) = self.definition_layout();
        if self.dictionary_navigation.view.image_preview.is_some() {
            if matches!(
                input,
                Input::Tap(..) | Input::LongTap(..) | Input::PageForward | Input::PageBack
            ) {
                self.dictionary_navigation.view.image_preview = None;
                return Change::Partial;
            }
            return Change::None;
        }
        if matches!(input, Input::LongTap(x, y) if back.contains(x, y)) {
            self.return_from_definition(true);
            return Change::Partial;
        }
        let edit = definition_edit_button(popup, self.definitions.len() > 1);
        if !self.definition_word.is_empty() {
            match input {
                Input::LongTap(x, y) if edit.contains(x, y) => {
                    self.begin_edit_query(true);
                    return Change::Partial;
                }
                Input::Tap(x, y) if edit.contains(x, y) => {
                    self.begin_edit_query(false);
                    return Change::Partial;
                }
                _ => {}
            }
        }
        let choose = definition_results_button(popup);
        if let Some(menu) = self.dictionary_navigation.view.results.active {
            if matches!(input, Input::Tap(x, y) if back.contains(x, y) || !popup.contains(x, y) || choose.contains(x, y))
            {
                self.dictionary_navigation.view.results.dismiss();
                return Change::Partial;
            }
            return self.definition_results_input(input, popup, menu);
        }
        if self.definitions.len() > 1
            && matches!(input, Input::LongTap(x, y) if choose.contains(x, y))
        {
            self.open_definition_results(Menu::Sources);
            return Change::Partial;
        }
        // KOReader: a tap on the dictionary title makes it this book's
        // preferred dictionary, or removes it from the preferred list.
        if let Input::Tap(x, y) = input
            && definition_title_area(popup, edit).contains(x, y)
            && let Some(title) = self
                .definitions
                .get(self.list_page)
                .map(|result| result.dictionary.clone())
        {
            match self.toggle_preferred_dictionary(&title) {
                Ok(notice) => self.notice = Some(notice),
                Err(error) => return self.report(error),
            }
            return Change::Partial;
        }
        let grid = self.definition_button_grid(popup);
        let found = self.dictionary_navigation.view.find.is_some();
        if let Input::LongTap(x, y) = input {
            match grid.at(x, y) {
                Some(Button::Close) => {
                    self.return_from_definition(true);
                    return Change::Partial;
                }
                Some(Button::Previous) if !found => return self.jump_to_definition(0),
                Some(Button::Next) if !found => {
                    return self.jump_to_definition(self.definitions.len().saturating_sub(1));
                }
                _ => {}
            }
            if let Some(word) = self.dictionary_word_at(popup, x, y) {
                return match self.look_up(&word) {
                    Ok(()) => Change::Partial,
                    Err(e) => self.report(e),
                };
            }
        }
        // KOReader moves the popup when it is dragged by its title.
        if let Input::Swipe { dx, dy, start_y } = input
            && (popup.y as f32..(popup.y + DEFINITION_TOP) as f32).contains(&start_y)
        {
            let (screen_width, screen_height) = self.reading_viewport().dimensions();
            self.dictionary_navigation.popup_origin = Some((
                (popup.x + dx.round() as i32).clamp(0, (screen_width as i32 - popup.w).max(0)),
                (popup.y + dy.round() as i32).clamp(0, (screen_height as i32 - popup.h).max(0)),
            ));
            return Change::Full;
        }
        if let Input::Swipe { dx, dy, .. } = input {
            if dy.abs() > dx.abs() {
                return self.scroll_definition(if dy < 0.0 { 1 } else { -1 }, false);
            }
            return self.result_step(if dx < 0.0 { 1 } else { -1 }, true);
        }
        match input {
            Input::PageForward if found => self.find_step(1),
            Input::PageBack if found => self.find_step(-1),
            Input::PageForward => self.scroll_definition(1, true),
            Input::PageBack => self.scroll_definition(-1, true),
            Input::Tap(x, y) => {
                if found && back.contains(x, y) {
                    self.dictionary_navigation.view.find = None;
                    return Change::Partial;
                }
                if back.contains(x, y) || !popup.contains(x, y) {
                    self.return_from_definition(false);
                    return Change::Partial;
                }
                if self.definitions.len() > 1 && choose.contains(x, y) {
                    self.open_definition_results(Menu::Flat);
                    return Change::Partial;
                }
                if let Some(page) =
                    grid.page_after_tap(x, y, self.dictionary_navigation.view.action_page)
                {
                    self.dictionary_navigation.view.action_page = page;
                    return Change::Partial;
                }
                if let Some(change) = self.open_dictionary_preset_picker(x, y) {
                    return change;
                }
                if let Some(button) = grid.at(x, y) {
                    return self.use_dictionary_button(button);
                }
                if self.definition_body(popup).contains(x, y) {
                    if let Some(index) = self.definition_image_at(popup, x, y) {
                        self.dictionary_navigation.view.image_preview = Some(index);
                        return Change::Partial;
                    }
                    if let Some((source, reference)) = self.dictionary_reference_at(popup, x, y) {
                        let Some(target) = reference.target.clone() else {
                            return Change::None;
                        };
                        let source = source.to_owned();
                        return match self.look_up_entry(&target, LookupMode::Reference(&source)) {
                            Ok(()) => Change::Partial,
                            Err(error) => self.report(error),
                        };
                    }
                    let step = if x < (popup.x + popup.w / 2) as f32 {
                        -1
                    } else {
                        1
                    };
                    return if found {
                        self.find_step(step)
                    } else {
                        self.scroll_definition(step, true)
                    };
                }
                Change::None
            }
            _ => Change::None,
        }
    }

    pub(super) fn definition_over_book(&self) -> bool {
        self.screen == Screen::Definition
            && (!self.definition_expanded
                || self.dictionary_navigation.view.query_editing == Some(QueryEdit::FuzzyRetry))
    }
    pub(super) fn dictionary_editor_fullscreen(&self) -> bool {
        self.dictionary_navigation.view.query_editing == Some(QueryEdit::Word)
            || self.dictionary_navigation.view.editing
    }

    fn definition_typography(&self) -> DefinitionTypography {
        DefinitionTypography(self.dictionary_settings.definition_font_size)
    }

    fn definition_footer_height(&self) -> i32 {
        self.dictionary_settings
            .popup_buttons
            .as_ref()
            .map_or(STANDARD_FOOTER, buttons::Settings::footer_height)
            + if self.definition_link_available() {
                buttons::LINK_ROW_HEIGHT
            } else {
                0
            }
            + if self.definition_review_available() {
                buttons::LINK_ROW_HEIGHT
            } else {
                0
            }
    }

    /// KOReader's vocabulary review buttons: the word was opened from the
    /// vocabulary list and is due.
    fn definition_review_available(&self) -> bool {
        self.dictionary_navigation.trail.is_empty()
            && matches!(
                self.dictionary_navigation.origin,
                Some((Screen::Vocabulary | Screen::VocabularyWord, _))
            )
            && self.dictionary_navigation.review_word.as_deref()
                == Some(self.definition_word.as_str())
            && self
                .lookup_history
                .review
                .words
                .get(&self.definition_word)
                .is_some_and(|entry| {
                    entry
                        .due_at
                        .is_none_or(|due| due <= super::vocabulary::now())
                })
    }

    /// KOReader adds "Follow Link" when the word looked up from the page is
    /// part of a link (not for nested lookups or other origins).
    fn definition_link_available(&self) -> bool {
        self.dictionary_navigation.trail.is_empty()
            && matches!(self.dictionary_navigation.origin, Some((Screen::Book, _)))
            && self.selected_link_href().is_some()
    }

    pub(super) fn definition_body(&self, popup: Rect) -> Rect {
        Rect::new(
            popup.x + 32,
            popup.y + DEFINITION_TOP,
            popup.w - 84,
            popup.h - DEFINITION_TOP - self.definition_footer_height(),
        )
    }

    fn definition_image_at(&self, popup: Rect, x: f32, y: f32) -> Option<usize> {
        let body = self.definition_body(popup);
        if !body.contains(x, y) {
            return None;
        }
        self.dictionary_navigation
            .view
            .image_hitboxes
            .borrow()
            .iter()
            .find(|(_, rect)| rect.contains(x, y))
            .map(|(index, _)| *index)
    }

    fn definition_button_grid(&self, popup: Rect) -> Grid {
        let grid = self.dictionary_settings.popup_buttons.as_ref().map_or_else(
            || Grid::standard(popup),
            |config| Grid::configured(popup, config, self.dictionary_navigation.view.action_page),
        );
        let grid = if self.definition_link_available() {
            grid.with_link_row(popup)
        } else {
            grid
        };
        if self.definition_review_available() {
            grid.with_bottom_row(popup, &[Button::ReviewForgot, Button::ReviewGotIt])
        } else {
            grid
        }
    }

    pub(super) fn definition_layout(&self) -> (Rect, Rect, usize) {
        let viewport = self.reading_viewport();
        let (screen_width, screen_height) = viewport.dimensions();
        let typography = self.definition_typography();
        let line_height = typography.line();
        let results = &self.dictionary_navigation.view.results;
        let height = if let Some(menu) = results.active {
            let page = results.page(menu).unwrap_or(0);
            let notice_height = if self.notice.is_some() { 36 } else { 0 };
            result_menus::height(&self.definitions, menu, page) + notice_height
        } else {
            let empty_lines = if self.can_retry_with_preset() { 4 } else { 2 };
            let capacity = (45 * font_size::DEFAULT / typography.0) as usize;
            let lines = self
                .definitions
                .get(self.list_page)
                .map_or(empty_lines, |result| {
                    let text_lines = result
                        .text
                        .lines()
                        .take(8)
                        .map(|line| {
                            line.chars()
                                .take(capacity * 8)
                                .count()
                                .max(1)
                                .div_ceil(capacity)
                        })
                        .sum::<usize>();
                    let image_lines = result.article.as_ref().map_or(0, |article| {
                        article
                            .images
                            .iter()
                            .filter(|image| image.bitmap.is_some())
                            .count()
                    });
                    (text_lines + image_lines).clamp(3, 8)
                });
            // The miss message and retry control keep their own readable size.
            let minimum_body = if self.can_retry_with_preset() {
                188
            } else if self.definitions.is_empty() {
                94
            } else {
                0
            };
            let body_height = (line_height * lines as i32).max(minimum_body);
            (DEFINITION_TOP + self.definition_footer_height() + body_height)
                .min(screen_height as i32 - 146)
        };
        // Keep the column width stable across viewport changes. Nested results
        // retain cached line breaks and text positions within that column.
        let popup = if self.definition_expanded {
            definition_column(screen_width, 24, screen_height as i32 - 70)
        } else {
            definition_bounds(height, self.selection_bounds(), viewport)
        };
        let popup = match self.dictionary_navigation.popup_origin {
            Some((x, y)) => Rect::new(
                x.clamp(0, (screen_width as i32 - popup.w).max(0)),
                y.clamp(0, (screen_height as i32 - popup.h).max(0)),
                popup.w,
                popup.h,
            ),
            None => popup,
        };
        let back = Rect::new(popup.right() - 120, popup.y + 8, 104, 74);
        (
            popup,
            back,
            (self.definition_body(popup).h.max(0) / line_height) as usize,
        )
    }

    pub(super) fn draw_definition_popup(&self, canvas: &mut Canvas) {
        let view = &self.dictionary_navigation.view;
        view.image_hitboxes.borrow_mut().clear();
        let language = self.controls.interface_language;
        let bounds = canvas.bounds();
        if view.query_editing == Some(QueryEdit::FuzzyRetry) {
            let (panel, cancel) = self.fuzzy_retry_layout();
            canvas.popup(panel);
            canvas.text(
                Rect::new(panel.x + 30, panel.y + 20, panel.w - 244, 76),
                language.dictionary_popup_text("No results found"),
                BODY.bold(),
            );
            canvas.button(
                cancel,
                language.dictionary_popup_text("Cancel"),
                false,
                false,
            );
            canvas.single_line_field(
                Rect::new(panel.x + 30, panel.y + 112, panel.w - 60, 92),
                &self.editor,
                language.dictionary_popup_text("Word or phrase"),
                false,
            );
            if self.dictionary_settings.presets.is_empty() {
                canvas.text(
                    Rect::new(panel.x + 30, panel.y + 216, panel.w - 60, 54),
                    self.notice.as_deref().unwrap_or_else(|| {
                        language.dictionary_popup_text("Try similar spellings for this lookup")
                    }),
                    CAPTION,
                );
            } else {
                self.draw_lookup_preset_button(canvas);
                if let Some(notice) = &self.notice {
                    canvas.text(
                        Rect::new(panel.x + 30, panel.y + 219, panel.w - 470, 100),
                        notice,
                        CAPTION.lines(2),
                    );
                }
            }
            // The document bitmap is composited after the vector controls.
            // Register the keyboard band as an occluder like the retry sheet.
            if !self.dictionary_preset_picker_open() {
                let band = Layout::new(bounds.w as u32, bounds.h as u32, 4, 5).keyboard_area();
                canvas.popup(Rect::new(band.x - 40, band.y, band.w + 80, band.h));
                canvas.keyboard(
                    self.editor.layer,
                    language.dictionary_popup_text(QueryEdit::FuzzyRetry.action()),
                    None,
                );
            }
            return;
        }
        if view.query_editing == Some(QueryEdit::Word) {
            canvas.fill(bounds, 255);
            self.navigation_layout()
                .header(canvas, language.dictionary_popup_text("Edit lookup word"));
            canvas.single_line_field(
                Rect::new(40, 160, bounds.w - 80, 124),
                &self.editor,
                language.dictionary_popup_text("Word or phrase"),
                false,
            );
            if let Some(message) = &self.notice {
                canvas.text(Rect::new(46, 320, bounds.w - 92, 90), message, CAPTION);
            }
            self.draw_lookup_preset_button(canvas);
            if !self.dictionary_preset_picker_open() {
                canvas.keyboard(
                    self.editor.layer,
                    language.dictionary_popup_text("Look up"),
                    None,
                );
            }
            return;
        }
        if view.editing {
            canvas.fill(bounds, 255);
            self.navigation_layout()
                .header(canvas, language.dictionary_popup_text("Find in definition"));
            canvas.single_line_field(
                Rect::new(40, 160, bounds.w - 80, 124),
                &self.editor,
                language.dictionary_popup_text("Find"),
                false,
            );
            if let Some(message) = &self.notice {
                canvas.text(Rect::new(46, 320, bounds.w - 92, 90), message, CAPTION);
            }
            canvas.keyboard(
                self.editor.layer,
                language.dictionary_popup_text("Find"),
                None,
            );
            return;
        }
        let (popup, back, _rows) = self.definition_layout();
        let edit = definition_edit_button(popup, self.definitions.len() > 1);
        canvas.popup(popup);
        let choose = definition_results_button(popup);
        let title = match view.results.active {
            Some(Menu::Flat) => Some(
                self.controls
                    .interface_language
                    .dictionary_popup_text("Dictionary Results"),
            ),
            Some(Menu::Sources) => Some(
                self.controls
                    .interface_language
                    .dictionary_popup_text("Dictionary Sources"),
            ),
            Some(Menu::Source(index)) => self
                .definitions
                .get(index)
                .map(|result| result.dictionary.as_str()),
            None => self
                .definitions
                .get(self.list_page)
                .map(|result| result.dictionary.as_str()),
        };
        let source = definition_title_area(popup, edit);
        let ink = if view.results.active.is_none() && title.is_some() {
            action_ink(canvas, source, false)
        } else {
            0
        };
        let title = title.unwrap_or(&self.definition_word);
        let size = label_size(canvas, title, 38, true, source.w - 74);
        canvas.icon(
            Rect::new(source.x + 10, source.y + 12, 42, 42),
            bar_icons::BOOK,
            ink,
        );
        let top = (source.h - 5 * size / 4) / 2;
        canvas.text(
            Rect::new(source.x + 64, source.y + top, source.w - 74, source.h - top),
            title,
            primitive_ui::TextStyle::new(size).bold().ink(ink),
        );
        if !self.definition_word.is_empty() {
            icon_action(canvas, edit, bar_icons::EDIT, "", 30, true);
        }
        let nested = view.results.active.is_some() || !self.dictionary_navigation.trail.is_empty();
        icon_action(
            canvas,
            back,
            if nested {
                bar_icons::BACK
            } else {
                bar_icons::CLOSE
            },
            "",
            30,
            true,
        );
        if self.definitions.len() > 1 {
            let ink = action_ink(canvas, choose, view.results.active.is_some());
            let label = language.dictionary_popup_text("Results");
            let size = label_size(canvas, label, 32, true, choose.w - 16);
            canvas.text(
                Rect::new(
                    choose.x + 8,
                    choose.y + (choose.h - 5 * size / 4) / 2,
                    choose.w - 16,
                    54,
                ),
                label,
                primitive_ui::TextStyle::new(size).center().bold().ink(ink),
            );
        }
        row_rule(
            canvas,
            popup,
            if view.results.active.is_some() {
                popup.y + 92
            } else {
                popup.y + 121
            },
        );
        if let Some(menu) = view.results.active {
            self.draw_definition_results(canvas, popup, menu);
            return;
        }
        self.draw_definition_metadata(canvas, popup);
        let rect = self.definition_body(popup);
        let typography = self.definition_typography();
        if let Some(result) = self.definitions.get(self.list_page) {
            let text = &result.text;
            if text.is_empty()
                && !result.article.as_ref().is_some_and(|article| {
                    article.images.iter().any(|image| image.bitmap.is_some())
                })
            {
                canvas.text(
                    rect,
                    self.controls
                        .interface_language
                        .dictionary_popup_text(HEADWORD_ONLY),
                    CAPTION,
                );
            }
            let lines = view
                .layout
                .get_or_init(|| article_layout(canvas, result, rect.w, typography));
            let current = view.find.as_ref().map(|f| &f.hits[f.index]);
            let first = view.first_line(rect.h);
            let visible = view.visible_lines_from(first, rect.h);
            let mut y = rect.y;
            for line in lines.iter().skip(first).take(visible) {
                let next_y = y.saturating_add(line.height);
                if next_y > rect.bottom() {
                    break;
                }
                let line_y = y;
                y = next_y;
                let line_height = line.height;
                let row_rect = Rect::new(rect.x, line_y, rect.w, line_height);
                let line_rect = line.bounds(row_rect);
                if let Some(background) = line.background {
                    canvas.fill(line.background_bounds(row_rect), background);
                }
                line.draw_block_borders(canvas, row_rect);
                if let Some(index) = line.image {
                    if let Some(image) = result
                        .article
                        .as_ref()
                        .and_then(|article| article.images.get(index))
                        && let Some(bitmap) = image.bitmap.as_ref()
                    {
                        view.image_hitboxes.borrow_mut().push((index, line_rect));
                        draw_dictionary_image(
                            canvas,
                            dictionary_image_bounds(line_rect, image),
                            bitmap,
                        );
                    }
                    continue;
                }
                let line_typography = typography.css_scaled(line.css_font_scale);
                let marker_bitmap = line.marker_image.and_then(|index| {
                    result
                        .article
                        .as_ref()?
                        .marker_images
                        .get(index)?
                        .bitmap
                        .as_ref()
                });
                line.draw_marker(canvas, line_rect, line_typography, marker_bitmap);
                let content = text[line.range.clone()].trim_end();
                let placement = line.placed.get_or_init(|| {
                    let alignment = line.alignment;
                    let justify = match alignment {
                        Some(dictionary::article::Alignment::Justify) => true,
                        Some(_) => false,
                        None => self.dictionary_settings.justify_text && line.soft_wrap,
                    };
                    let mut placement = PlacedLine::with_inline_styles(
                        canvas,
                        content,
                        line_rect.w,
                        justify,
                        line.rtl,
                        line.font_size,
                        line.bold,
                        &line.inline_weights,
                        line.italic,
                        &line.inline_italics,
                        &line.inline_font_scales,
                        line.css_font_scale,
                        &line.inline_borders,
                    );
                    if let Some(alignment) = alignment {
                        placement.align(line_rect.w, alignment);
                    }
                    placement
                });
                line.words.get_or_init(|| {
                    let words: Vec<_> = crate::selection::word_ranges(content).collect();
                    placement.range_boxes(canvas, content, line.range.start, &words)
                });
                for (range, background) in &line.inline_backgrounds {
                    let box_fragment = line
                        .inline_borders
                        .iter()
                        .find(|fragment| fragment.range == *range);
                    for (visible_range, left, right, rtl) in placement.range_boxes_with_direction(
                        canvas,
                        content,
                        line.range.start,
                        std::slice::from_ref(range),
                    ) {
                        let left = left.max(0);
                        let right = right.min(line_rect.w);
                        if left < right {
                            let (left_extra, right_extra, top_extra, bottom_extra) = box_fragment
                                .map_or((0, 0, 0, 0), |fragment| {
                                    let logical_start = visible_range.start
                                        == line.range.start + fragment.range.start;
                                    let logical_end =
                                        visible_range.end == line.range.start + fragment.range.end;
                                    let left_extra =
                                        if (logical_start && !rtl) || (logical_end && rtl) {
                                            fragment.padding[3].saturating_add(
                                                fragment.edges[3].map_or(0, |edge| edge.width),
                                            )
                                        } else {
                                            0
                                        };
                                    let right_extra =
                                        if (logical_start && rtl) || (logical_end && !rtl) {
                                            fragment.padding[1].saturating_add(
                                                fragment.edges[1].map_or(0, |edge| edge.width),
                                            )
                                        } else {
                                            0
                                        };
                                    (
                                        left_extra,
                                        right_extra,
                                        fragment.padding[0].saturating_add(
                                            fragment.edges[0].map_or(0, |edge| edge.width),
                                        ),
                                        fragment.padding[2].saturating_add(
                                            fragment.edges[2].map_or(0, |edge| edge.width),
                                        ),
                                    )
                                });
                            canvas.fill(
                                Rect::new(
                                    line_rect.x.saturating_add(left).saturating_sub(left_extra),
                                    line_rect.y.saturating_sub(top_extra),
                                    right
                                        .saturating_sub(left)
                                        .saturating_add(left_extra)
                                        .saturating_add(right_extra),
                                    line_rect
                                        .h
                                        .saturating_add(top_extra)
                                        .saturating_add(bottom_extra),
                                ),
                                *background,
                            );
                        }
                    }
                }
                line.draw_inline_borders(canvas, line_rect, content, placement);
                if let Some(article) = &result.article {
                    let links = line.links.get_or_init(|| {
                        let first = article
                            .links
                            .partition_point(|link| link.range.end <= line.range.start);
                        let mut boxes = Vec::new();
                        for (index, link) in article
                            .links
                            .iter()
                            .enumerate()
                            .skip(first)
                            .take_while(|(_, link)| link.range.start < line.range.end)
                        {
                            let span = link.range.start.saturating_sub(line.range.start)
                                ..link.range.end.min(line.range.end) - line.range.start;
                            boxes.extend(
                                placement
                                    .range_boxes(canvas, content, line.range.start, &[span])
                                    .into_iter()
                                    .map(|(_, left, right)| {
                                        (index, left.max(0), right.min(line_rect.w))
                                    })
                                    .filter(|(_, left, right)| left < right),
                            );
                        }
                        boxes
                    });
                    for &(index, left, right) in links {
                        if article.links[index].target.is_some() {
                            canvas.fill(
                                Rect::new(
                                    line_rect.x + left,
                                    line_rect.bottom() - 3,
                                    right - left,
                                    2,
                                ),
                                0,
                            );
                        }
                    }
                }
                if let Some(hit) = current
                    && line.range.start < hit.end
                    && hit.start < line.range.end
                {
                    let part = hit.start.max(line.range.start) - line.range.start
                        ..hit.end.min(line.range.end) - line.range.start;
                    for (_, left, right) in placement.range_boxes(
                        canvas,
                        content,
                        line.range.start,
                        std::slice::from_ref(&part),
                    ) {
                        canvas.fill(
                            Rect::new(
                                line_rect.x + left,
                                line_rect.y,
                                (right - left).max(2),
                                line_rect.h,
                            ),
                            205,
                        );
                    }
                }
                placement.draw(
                    canvas,
                    line_rect,
                    content,
                    line.color.unwrap_or(0),
                    &line.inline_colors,
                    line.baseline_shift,
                    &line.inline_baseline_shifts,
                    line.baseline_top,
                    line.baseline_bottom,
                );
                placement.draw_decorations(canvas, line_rect, line.text_decoration);
                placement.draw_inline_decorations(
                    canvas,
                    line_rect,
                    content,
                    &line.inline_decorations,
                );
            }
            if lines.len() > visible {
                let height = (rect.h * visible as i32 / lines.len() as i32).max(12);
                let at = first as i32 * (rect.h - height) / (lines.len() - visible) as i32;
                canvas.fill(Rect::new(rect.right() + 10, rect.y, 4, rect.h), 210);
                canvas.fill(Rect::new(rect.right() + 8, rect.y + at, 8, height), 50);
            }
        } else {
            let message = if self.spelling_lookup.is_some() {
                "Searching for similar words"
            } else if view.preset.is_some() {
                "No matches from this preset"
            } else if view.no_sources_for_book {
                "No dictionaries enabled for this book"
            } else {
                "No matches in installed dictionaries"
            };
            canvas.text(
                rect,
                self.controls
                    .interface_language
                    .dictionary_popup_text(message),
                BODY.lines(2),
            );
            self.draw_lookup_preset_button(canvas);
        }
        let grid = self.definition_button_grid(popup);
        let mut last_row = None;
        for &(button, rect) in &grid.items {
            if last_row != Some(rect.y) {
                row_rule(canvas, popup, rect.y - 5);
                last_row = Some(rect.y);
            }
            self.draw_dictionary_button(canvas, button, rect);
        }
        grid.draw_pager(canvas, self.controls.interface_language);
        if let Some(bitmap) = view.image_preview.and_then(|index| {
            self.definitions
                .get(self.list_page)?
                .article
                .as_ref()?
                .images
                .get(index)?
                .bitmap
                .as_ref()
        }) {
            let bounds = canvas.bounds();
            let dialog = bounds;
            canvas.popup(dialog);
            let inset = (dialog.w.min(dialog.h) / 18).clamp(16, 40);
            canvas.text(
                Rect::new(dialog.x + inset, dialog.y + inset, dialog.w - 2 * inset, 64),
                "Image preview",
                BODY.bold(),
            );
            let button_height = 72.min(dialog.h / 5);
            let button_width = 220.min(dialog.w - 2 * inset);
            let done = Rect::new(
                dialog.x + (dialog.w - button_width) / 2,
                dialog.bottom() - inset - button_height,
                button_width,
                button_height,
            );
            let image = Rect::new(
                dialog.x + inset,
                dialog.y + inset + 76,
                dialog.w - 2 * inset,
                done.y - dialog.y - inset - 92,
            );
            draw_dictionary_image(canvas, image, bitmap);
            canvas.button(
                done,
                self.controls
                    .interface_language
                    .dictionary_popup_text("Done"),
                false,
                false,
            );
        }
    }

    fn draw_definition_metadata(&self, canvas: &mut Canvas, popup: Rect) {
        let bounds = definition_metadata_bounds(popup);
        let Some(result) = self.definitions.get(self.list_page) else {
            if let Some(message) = &self.notice {
                canvas.text(bounds, message, CAPTION);
            }
            return;
        };
        let counter = format!("{} / {}", self.list_page + 1, self.definitions.len());
        let counter_width = canvas.measure(&counter, 30) + 16;
        let counter_x = bounds.right() - counter_width;
        let nested = !self.dictionary_navigation.trail.is_empty();
        let hint = "Hold Back to close all";
        let detail = match (&self.notice, &self.dictionary_navigation.view.find) {
            (Some(notice), _) => notice.clone(),
            (None, Some(find)) => {
                let mut text = format!("Match {} / {}", find.index + 1, find.hits.len());
                if nested {
                    text.push_str(" · ");
                    text.push_str(hint);
                }
                text
            }
            (None, None) if nested => hint.into(),
            (None, None) => String::new(),
        };
        let detail_width = if detail.is_empty() {
            0
        } else {
            (canvas.measure(&detail, 28) + 12).min(bounds.w * 3 / 5)
        };
        let detail_x = counter_x - detail_width - 16;
        canvas.text(
            Rect::new(bounds.x, bounds.y, detail_x - bounds.x - 12, bounds.h),
            &result.word,
            primitive_ui::TextStyle::new(30).bold(),
        );
        if detail_width > 0 {
            canvas.text(
                Rect::new(detail_x, bounds.y, detail_width, bounds.h),
                &detail,
                CAPTION.right(),
            );
        }
        canvas.text(
            Rect::new(counter_x, bounds.y, counter_width, bounds.h),
            &counter,
            primitive_ui::TextStyle::new(30)
                .right()
                .ink(primitive_ui::SECONDARY),
        );
    }
}

#[cfg(test)]
mod tests;
